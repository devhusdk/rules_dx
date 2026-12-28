use serde::Deserialize;

use super::common::{FileFinding, ParseError, as_text, code_name, finding, known};
use crate::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "swiftlint";

const SKIPPED_DEFAULT_RULE: &str = "warning: Skipping enabled rule 'statement_position' because it requires SourceKit and SourceKit access is prohibited.";

const FINDINGS_EXIT: i32 = 2;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Violation {
    character: Option<u64>,
    file: String,
    line: Option<u64>,
    reason: String,
    rule_id: String,
    severity: String,
    #[serde(rename = "type")]
    _kind: String,
}

fn severity(value: &str) -> Result<ToolSeverity, ParseError> {
    match value {
        "Error" => Ok(ToolSeverity::Error),
        "Warning" => Ok(ToolSeverity::Warning),
        _ => Err(ParseError::shape(
            TOOL,
            format!("unknown severity: {value}"),
        )),
    }
}

#[inline]
pub fn parse_swiftlint(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    // Why: SwiftLint skips an unknown rule or config key with only a stderr warning and exit 0.
    let warnings: Vec<&str> = as_text(TOOL, stderr)?
        .lines()
        .filter(|line| !line.trim().is_empty() && *line != SKIPPED_DEFAULT_RULE)
        .collect();
    if !warnings.is_empty() {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {}: {}", code_name(code), warnings.join("\n")),
        ));
    }
    let violations: Vec<Violation> =
        serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool: TOOL,
        })?;
    let expected = if violations.is_empty() {
        0
    } else {
        FINDINGS_EXIT
    };
    if code != Some(expected) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "exit {} with {} violations (want {expected})",
                code_name(code),
                violations.len()
            ),
        ));
    }
    violations
        .into_iter()
        .map(|violation| {
            if violation.rule_id.is_empty() || violation.reason.is_empty() {
                return Err(ParseError::shape(TOOL, "violation without rule or reason"));
            }
            Ok(finding(
                TOOL,
                known(TOOL, files, &violation.file)?,
                violation.rule_id,
                violation.reason,
                severity(&violation.severity)?,
                TextPosition {
                    line: violation.line.unwrap_or(1).max(1),
                    column: violation.character.unwrap_or(1).max(1),
                },
                ColumnEncoding::Utf16,
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 2] = ["/s/a.swift", "/s/b.swift"];
    const DIRTY: &str = r#"[
  {
    "character" : 8,
    "file" : "/s/a.swift",
    "line" : 2,
    "reason" : "Comparing two identical operands is likely a mistake",
    "rule_id" : "identical_operands",
    "severity" : "Error",
    "type" : "Identical Operands"
  },
  {
    "character" : null,
    "file" : "/s/b.swift",
    "line" : null,
    "reason" : "Unused parameter 'b' should be removed",
    "rule_id" : "unused_parameter",
    "severity" : "Warning",
    "type" : "Unused Parameter"
  }
]"#;

    #[test]
    fn swiftlint_is_clean_on_an_empty_array_and_exit_zero() {
        let found = parse_swiftlint(b"[\n\n]\n", b"", Some(0i32), &FILES).expect("parsed");
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn swiftlint_reports_each_violation_with_its_rule_position_and_severity() {
        let found = parse_swiftlint(DIRTY.as_bytes(), b"", Some(2i32), &FILES).expect("parsed");
        let read: Vec<_> = found
            .iter()
            .map(|at| {
                (
                    at.file.as_str(),
                    at.finding.rule_id.as_str(),
                    at.finding.severity,
                    at.finding.start.line,
                    at.finding.start.column,
                )
            })
            .collect();
        assert_eq!(
            read,
            [
                (
                    "/s/a.swift",
                    "identical_operands",
                    ToolSeverity::Error,
                    2,
                    8
                ),
                (
                    "/s/b.swift",
                    "unused_parameter",
                    ToolSeverity::Warning,
                    1,
                    1
                ),
            ]
        );
    }

    #[test]
    fn swiftlint_fails_closed_on_an_exit_code_that_contradicts_its_report() {
        for (stdout, code) in [
            (DIRTY, Some(0i32)),
            (DIRTY, Some(1i32)),
            ("[]", Some(2i32)),
            ("[]", Some(1i32)),
            ("[]", None),
        ] {
            let parsed = parse_swiftlint(stdout.as_bytes(), b"", code, &FILES);
            assert!(
                matches!(parsed, Err(ParseError::Shape { .. })),
                "{code:?}: {parsed:?}"
            );
        }
    }

    #[test]
    fn swiftlint_fails_closed_on_a_config_warning() {
        let warning = b"warning: 'no_such_rule' is not a valid rule identifier\n";
        let parsed = parse_swiftlint(b"[]", warning, Some(0i32), &FILES);
        assert!(
            matches!(parsed, Err(ParseError::Shape { ref detail, .. }) if detail.contains("no_such_rule")),
            "{parsed:?}"
        );
    }

    #[test]
    fn swiftlint_accepts_only_the_skip_of_the_default_rule_that_needs_sourcekit() {
        let skipped = |rule: &str| {
            format!(
                "warning: Skipping enabled rule '{rule}' because it requires SourceKit and SourceKit access is prohibited.\r\n"
            )
        };
        let default_rule = skipped("statement_position");
        let found = parse_swiftlint(b"[]", default_rule.as_bytes(), Some(0i32), &FILES);
        assert_eq!(found.expect("parsed"), []);

        let chosen_rule = format!("{default_rule}{}", skipped("indentation_width"));
        let parsed = parse_swiftlint(b"[]", chosen_rule.as_bytes(), Some(0i32), &FILES);
        assert!(
            matches!(parsed, Err(ParseError::Shape { ref detail, .. }) if detail.contains("indentation_width") && !detail.contains("statement_position")),
            "{parsed:?}"
        );
    }

    #[test]
    fn swiftlint_rejects_malformed_reports() {
        for (from, to) in [
            ("\"Warning\"", "\"Note\""),
            ("identical_operands", ""),
            ("\"line\" : 2,", "\"line\" : 2, \"surprise\" : 1,"),
            ("/s/b.swift", "/s/other.swift"),
        ] {
            let text = DIRTY.replace(from, to);
            let parsed = parse_swiftlint(text.as_bytes(), b"", Some(2i32), &FILES);
            assert!(parsed.is_err(), "{from} -> {to}: {parsed:?}");
        }
        for stdout in [&b""[..], b"Linting a.swift\n[]", &[0xff]] {
            let parsed = parse_swiftlint(stdout, b"", Some(0i32), &FILES);
            assert!(matches!(parsed, Err(ParseError::Json { .. })), "{parsed:?}");
        }
    }

    #[test]
    fn swiftlint_maps_foundation_slashes_back_to_the_checked_windows_file() {
        let text = DIRTY
            .replace("/s/a.swift", "C:/s/a.swift")
            .replace("/s/b.swift", "C:/s/a.swift");
        let files = ["C:\\s\\a.swift"];
        let found = parse_swiftlint(text.as_bytes(), b"", Some(2i32), &files).expect("parsed");
        assert!(found.iter().all(|at| at.file == files[0]), "{found:?}");
    }
}
