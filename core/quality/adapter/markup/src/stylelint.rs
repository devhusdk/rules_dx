//! Parser for stylelint output.

use quality_finding::common::{FileFinding, ParseError, code_name, known, point};
use quality_finding::{ColumnEncoding, Finding, ToolSeverity};

/// Parses stylelint.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_stylelint(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "stylelint";
    let value: serde_json::Value =
        serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool: TOOL,
        })?;
    let entries = value.as_array().ok_or_else(|| ParseError::Shape {
        detail: "expected JSON array".to_owned(),
        tool: TOOL,
    })?;
    let mut findings = Vec::new();
    let mut reported: Vec<&str> = Vec::new();
    for entry in entries {
        let source = entry
            .get("source")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| ParseError::Shape {
                detail: "missing source".to_owned(),
                tool: TOOL,
            })?;
        let checked = known(TOOL, files, source)?;
        reported.push(checked);
        if entry.get("ignored").and_then(serde_json::Value::as_bool) == Some(true) {
            return Err(ParseError::Shape {
                detail: format!("{checked} was ignored, so it was not checked"),
                tool: TOOL,
            });
        }
        if let Some(option) = entry
            .get("invalidOptionWarnings")
            .and_then(serde_json::Value::as_array)
            .and_then(|items| items.first())
        {
            let text = option
                .get("text")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            return Err(ParseError::Shape {
                detail: format!("invalid configuration: {text}"),
                tool: TOOL,
            });
        }
        let warnings = entry
            .get("warnings")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| ParseError::Shape {
                detail: "missing warnings".to_owned(),
                tool: TOOL,
            })?;
        for warn in warnings {
            findings.push(warning_finding(warn, checked)?);
        }
    }
    if let Some(missing) = files.iter().find(|file| !reported.contains(file)) {
        return Err(ParseError::Shape {
            detail: format!("no result for {missing}"),
            tool: TOOL,
        });
    }
    if findings.is_empty() && code != Some(0i32) {
        return Err(ParseError::Shape {
            detail: format!("exit {} with no diagnostics", code_name(code)),
            tool: TOOL,
        });
    }
    Ok(findings)
}

fn warning_finding(warn: &serde_json::Value, checked: &str) -> Result<FileFinding, ParseError> {
    const TOOL: &str = "stylelint";
    let line = warn
        .get("line")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| ParseError::Shape {
            detail: "missing line".to_owned(),
            tool: TOOL,
        })?;
    let col = warn
        .get("column")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| ParseError::Shape {
            detail: "missing column".to_owned(),
            tool: TOOL,
        })?;
    let rule = warn
        .get("rule")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    let text = warn
        .get("text")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    if text.is_empty() {
        return Err(ParseError::Shape {
            detail: "missing text".to_owned(),
            tool: TOOL,
        });
    }
    let severity = match warn.get("severity").and_then(serde_json::Value::as_str) {
        Some("error") => ToolSeverity::Error,
        Some("warning") => ToolSeverity::Warning,
        other => {
            return Err(ParseError::Shape {
                detail: format!("unknown severity {other:?}"),
                tool: TOOL,
            });
        }
    };
    if line == 0 || col == 0 {
        return Err(ParseError::Shape {
            detail: "positions must be nonzero".to_owned(),
            tool: TOOL,
        });
    }
    let (start, end) = point(line, col);
    Ok(FileFinding {
        file: checked.to_owned(),
        finding: Finding {
            tool_id: TOOL.to_owned(),
            rule_id: rule,
            message: text,
            severity,
            start,
            end,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Utf16,
            related: Vec::new(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const DIRTY: &str = r#"[{"source": "style.css", "warnings": [{"line": 2, "column": 5, "rule": "color-no-invalid-hex", "text": "Unexpected invalid hex color", "severity": "error"}]}]"#;
    const CLEAN: &str = r#"[{"source": "style.css", "warnings": []}]"#;
    #[test]
    fn stylelint_reports_json_warnings() {
        let findings =
            parse_stylelint(DIRTY.as_bytes(), Some(2i32), &["style.css"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "color-no-invalid-hex");
        let clean = parse_stylelint(CLEAN.as_bytes(), Some(0i32), &["style.css"]).expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_stylelint(b"", Some(2i32), &["style.css"])
                .err()
                .is_some()
        );
        assert!(
            parse_stylelint(DIRTY.as_bytes(), Some(2i32), &["other.css"])
                .err()
                .is_some()
        );
        assert!(parse_stylelint(&[0xff], Some(0i32), &["x"]).err().is_some());
    }

    #[test]
    fn stylelint_never_reports_an_unchecked_file_as_clean() {
        let ignored = r#"[{"source": "style.css", "ignored": true, "warnings": []}]"#;
        assert!(
            parse_stylelint(ignored.as_bytes(), Some(0i32), &["style.css"])
                .err()
                .is_some()
        );
        let invalid = r#"[{"source": "style.css", "invalidOptionWarnings": [{"text": "Invalid option"}], "warnings": []}]"#;
        let error = parse_stylelint(invalid.as_bytes(), Some(2i32), &["style.css"])
            .expect_err("invalid options");
        assert!(error.to_string().contains("Invalid option"), "{error}");
        assert!(
            parse_stylelint(CLEAN.as_bytes(), Some(0i32), &["style.css", "other.css"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn stylelint_columns_are_utf16_after_astral_characters() {
        let source = "a { content: \"\u{1f600}\"; color: #ffg; }\n";
        let report = r#"[{"source":"/s/a.css","warnings":[{"line":1,"column":27,"rule":"color-no-invalid-hex","text":"m","severity":"error"}]}]"#;
        let findings =
            parse_stylelint(report.as_bytes(), Some(2i32), &["/s/a.css"]).expect("parsed");
        let placed =
            quality_adapter::place_finding(&findings[0].finding, "a.css", source).expect("placed");
        assert_eq!(placed.start_byte, Some(28));
        let end = "x\u{1f600}\n";
        let narrow = r#"[{"source":"/s/a.css","warnings":[{"line":1,"column":4,"rule":"r","text":"m","severity":"error"}]}]"#;
        let narrow_findings =
            parse_stylelint(narrow.as_bytes(), Some(2i32), &["/s/a.css"]).expect("parsed");
        let narrow_placed =
            quality_adapter::place_finding(&narrow_findings[0].finding, "a.css", end)
                .expect("placed");
        assert_eq!(narrow_placed.start_byte, Some(5));
    }
}
