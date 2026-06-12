use dotenv_core::{LineEntry, is_escaped};

use super::Check;
use crate::{LintKind, Warning};

/// Bash-style default/alternate value operators allowed inside `${...}`.
const OPERATORS: [&str; 4] = [":-", ":+", ":=", ":?"];

/// Validates the content between the braces of a `${...}` substitution.
///
/// Accepts a plain key (`KEY`) optionally followed by a single bash
/// default/alternate operator and its value (e.g. `KEY:-default`). Rejects
/// content with no key, an unknown operator, or more than one operator.
fn is_valid_brace_content(content: &str) -> bool {
    let key_end = content
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(content.len());
    let key = &content[..key_end];
    if key.is_empty() {
        return false;
    }

    let rest = &content[key_end..];
    if rest.is_empty() {
        return true; // plain `${KEY}`
    }

    // `rest` must start with exactly one operator, and its value must not
    // contain another operator (each operator appears at most once).
    OPERATORS.iter().any(|op| {
        rest.strip_prefix(op)
            .is_some_and(|default| !OPERATORS.iter().any(|o| default.contains(o)))
    })
}

pub(crate) struct SubstitutionKeyChecker<'a> {
    template: &'a str,
}

impl SubstitutionKeyChecker<'_> {
    fn message(&self, key: &str) -> String {
        self.template.replace("{}", key)
    }
}

impl Default for SubstitutionKeyChecker<'_> {
    fn default() -> Self {
        Self {
            template: "The {} key is not assigned properly",
        }
    }
}

impl Check for SubstitutionKeyChecker<'_> {
    fn run(&mut self, line: &LineEntry) -> Option<Warning> {
        let mut value = match line.get_value().map(str::trim) {
            Some(value) if !value.starts_with('\'') => value,
            _ => return None,
        };

        // Checks if keys used in value have both '{' '}' or neither
        while let Some(index) = value.find('$') {
            let prefix = &value[..index];
            let raw_key = &value[index + 1..];

            // Separate initial key from the rest
            let (initial_key, rest) = raw_key
                .find('$')
                .map(|i| raw_key.split_at(i))
                .unwrap_or_else(|| (raw_key, ""));

            let end_brace_index = initial_key.find('}');
            let has_start_brace = initial_key.starts_with('{');
            let has_end_brace = end_brace_index.is_some();
            let is_incorrect_substitution = has_start_brace ^ has_end_brace
                || end_brace_index
                    .map(|i| !is_valid_brace_content(&initial_key[1..i]))
                    .unwrap_or(false);

            if is_incorrect_substitution && !is_escaped(prefix) {
                return Some(Warning::new(
                    line.number,
                    self.name(),
                    self.message(line.get_key()?),
                ));
            }

            value = rest;
        }
        None
    }

    fn name(&self) -> LintKind {
        LintKind::SubstitutionKey
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::check_test;

    #[test]
    fn correct_substitution_key_test() {
        check_test(
            &mut SubstitutionKeyChecker::default(),
            [
                ("ABC=$BAR", None),
                ("FOO=${BAR}", None),
                ("FOO=\"$BAR\"", None),
            ],
        );
    }

    #[test]
    fn incorrect_substitution_key_test() {
        check_test(
            &mut SubstitutionKeyChecker::default(),
            [
                ("ABC=${BAR", Some("The ABC key is not assigned properly")),
                ("FOO=${BAR!}", Some("The FOO key is not assigned properly")),
                ("XYZ=$BAR}", Some("The XYZ key is not assigned properly")),
            ],
        );
    }

    #[test]
    fn multiple_substitution_key_test() {
        check_test(
            &mut SubstitutionKeyChecker::default(),
            [
                ("ABC=${BAR}$XYZ", None),
                ("FOO=$ABC{${BAR}", None),
                ("BIZ=$FOO-$ABC", None),
            ],
        );
    }

    #[test]
    fn incorrect_multiple_substitution_key_test() {
        check_test(
            &mut SubstitutionKeyChecker::default(),
            [
                (
                    "ABC=${BAR$XYZ}",
                    Some("The ABC key is not assigned properly"),
                ),
                (
                    "FOO=${ABC-$BAR}",
                    Some("The FOO key is not assigned properly"),
                ),
                (
                    "XYZ=${FOO${BAR}",
                    Some("The XYZ key is not assigned properly"),
                ),
            ],
        );
    }

    #[test]
    fn escaped_incorrect_substitution_key_test() {
        check_test(
            &mut SubstitutionKeyChecker::default(),
            [
                ("ABC=\\${BAR", None),
                ("FOO=\\$BAR}", None),
                ("FOO=\"\\${BAR\"", None),
                ("FOO=\"\\$BAR}", None),
            ],
        );
    }

    #[test]
    fn default_and_alternate_value_syntax_test() {
        check_test(
            &mut SubstitutionKeyChecker::default(),
            [
                ("ABC=${BAR:-default}", None),
                ("FOO=${BAR:+alt}", None),
                ("BIZ=${BAR:=default}", None),
                ("XYZ=${BAR:?error}", None),
            ],
        );
    }

    #[test]
    fn multiple_default_value_substitutions_test() {
        check_test(
            &mut SubstitutionKeyChecker::default(),
            [("ABC=${NODE_ENV:-development}${CI:+only}", None)],
        );
    }

    #[test]
    fn incorrect_default_value_syntax_test() {
        check_test(
            &mut SubstitutionKeyChecker::default(),
            [
                (
                    "ABC=${CI:+one:-two:?three}",
                    Some("The ABC key is not assigned properly"),
                ),
                (
                    "FOO=${SOME_VALUE--$$++???_END}",
                    Some("The FOO key is not assigned properly"),
                ),
            ],
        );
    }
}
