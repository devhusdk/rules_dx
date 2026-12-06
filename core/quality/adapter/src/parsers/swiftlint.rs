//! Parser for SwiftLint output.

use serde::Deserialize;

use super::common::{FileFinding, ParseError, as_text, code_name, finding, known};
use crate::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "swiftlint";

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

/// Parses `swiftlint lint --strict --reporter json`, which exits 2 exactly when it reports violations.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_swiftlint(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let diagnostics = as_text(TOOL, stderr)?.trim();
    let violations: Vec<Violation> =
        serde_json::from_str(as_text(TOOL, stdout)?.trim()).map_err(|err| ParseError::Json {
            detail: format!("stdout must be one JSON array ({err}): {diagnostics}"),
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
                "exit {} with {} violations (want {expected}): {diagnostics}",
                code_name(code),
                violations.len()
            ),
        ));
    }
    violations
        .into_iter()
        .map(|violation| {
            let severity = match violation.severity.as_str() {
                "Error" => ToolSeverity::Error,
                "Warning" => ToolSeverity::Warning,
                other => {
                    return Err(ParseError::shape(
                        TOOL,
                        format!("unknown severity {other:?}"),
                    ));
                }
            };
            if violation.rule_id.is_empty() || violation.reason.is_empty() {
                return Err(ParseError::shape(TOOL, "violation without rule or reason"));
            }
            Ok(finding(
                TOOL,
                known(TOOL, files, &violation.file)?,
                violation.rule_id,
                violation.reason,
                severity,
                TextPosition {
                    column: violation.character.unwrap_or(1).max(1),
                    line: violation.line.unwrap_or(1).max(1),
                },
                ColumnEncoding::Utf8,
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 2] = ["/s/a.swift", "/s/b.swift"];
    const DIRTY: &str = r#"[
  {"character": 10, "file": "/s/a.swift", "line": 2, "reason": "Lines should not have trailing semicolons", "rule_id": "trailing_semicolon", "severity": "Error", "type": "Trailing Semicolon"},
  {"character": null, "file": "/s/b.swift", "line": null, "reason": "Files should have a single trailing newline", "rule_id": "trailing_newline", "severity": "Warning", "type": "Trailing Newline"}
]"#;

    #[test]
    fn swiftlint_is_clean_on_an_empty_array_and_exit_zero() {
        for clean in ["[]", "[\n\n]\n"] {
            let found = parse_swiftlint(clean.as_bytes(), b"", Some(0i32), &FILES).expect("parsed");
            assert!(found.is_empty(), "{found:?}");
        }
    }

    #[test]
    fn swiftlint_reports_each_violation_with_its_rule_position_and_severity() {
        let found = parse_swiftlint(DIRTY.as_bytes(), b"", Some(2i32), &FILES).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].file, "/s/a.swift");
        assert_eq!(found[0].finding.rule_id, "trailing_semicolon");
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
        assert_eq!(found[0].finding.start.line, 2);
        assert_eq!(found[0].finding.start.column, 10);
        assert_eq!(found[1].finding.severity, ToolSeverity::Warning);
        assert_eq!(found[1].finding.start.line, 1);
        assert_eq!(found[1].finding.start.column, 1);
    }

    #[test]
    fn swiftlint_fails_closed_on_anything_outside_its_contract() {
        let dirty = DIRTY.as_bytes();
        assert!(parse_swiftlint(dirty, b"", Some(0i32), &FILES).is_err());
        assert!(parse_swiftlint(dirty, b"", Some(1i32), &FILES).is_err());
        assert!(parse_swiftlint(b"[]", b"", Some(2i32), &FILES).is_err());
        assert!(parse_swiftlint(b"[]", b"", Some(1i32), &FILES).is_err());
        assert!(parse_swiftlint(b"[]", b"", None, &FILES).is_err());
        assert!(parse_swiftlint(b"", b"Error: no files", Some(1i32), &FILES).is_err());
        assert!(parse_swiftlint(b"Linting a.swift\n[]", b"", Some(0i32), &FILES).is_err());
        assert!(parse_swiftlint(&[0xff], b"", Some(0i32), &FILES).is_err());
        assert!(parse_swiftlint(b"[]", &[0xff], Some(0i32), &FILES).is_err());
        assert!(parse_swiftlint(dirty, b"", Some(2i32), &["/s/other.swift"]).is_err());
    }

    #[test]
    fn swiftlint_rejects_malformed_violations() {
        let other_severity = DIRTY.replace("\"Warning\"", "\"Note\"");
        assert!(parse_swiftlint(other_severity.as_bytes(), b"", Some(2i32), &FILES).is_err());
        let no_rule = DIRTY.replace("trailing_semicolon", "");
        assert!(parse_swiftlint(no_rule.as_bytes(), b"", Some(2i32), &FILES).is_err());
        let extra = DIRTY.replace("\"line\": 2,", "\"line\": 2, \"surprise\": 1,");
        assert!(parse_swiftlint(extra.as_bytes(), b"", Some(2i32), &FILES).is_err());
        let truncated = &DIRTY[..DIRTY.len() / 2];
        assert!(parse_swiftlint(truncated.as_bytes(), b"", Some(2i32), &FILES).is_err());
    }
}
