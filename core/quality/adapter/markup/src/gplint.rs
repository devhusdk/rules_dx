//! Parser for gplint output.

use quality_finding::common::{FileFinding, ParseError, code_name, known};
use quality_finding::{ColumnEncoding, Finding, LINE_END, TextPosition, ToolSeverity};

fn gplint_error(
    error: &serde_json::Value,
    checked: &str,
    saw_error: &mut bool,
) -> Result<FileFinding, ParseError> {
    const TOOL: &str = "gplint";
    let shape = |detail: &str| ParseError::Shape {
        detail: detail.to_owned(),
        tool: TOOL,
    };
    let line = error
        .get("line")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| shape("missing line"))?
        .max(1);
    let column = error
        .get("column")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let rule = error
        .get("rule")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    let message = error
        .get("message")
        .and_then(serde_json::Value::as_str)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| shape("missing message"))?
        .to_owned();
    let severity = match error.get("level").and_then(serde_json::Value::as_u64) {
        Some(2) => {
            *saw_error = true;
            ToolSeverity::Error
        }
        Some(1) => ToolSeverity::Warning,
        other => {
            return Err(ParseError::Shape {
                detail: format!("unknown level {other:?}"),
                tool: TOOL,
            });
        }
    };
    let (start, end) = if column == 0 {
        (
            TextPosition { line, column: 1 },
            Some(TextPosition {
                line,
                column: LINE_END,
            }),
        )
    } else {
        (TextPosition { column, line }, None)
    };
    Ok(FileFinding {
        file: checked.to_owned(),
        finding: Finding {
            tool_id: TOOL.to_owned(),
            rule_id: rule,
            message,
            severity,
            start,
            end,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    })
}

/// Parses gplint.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_gplint(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "gplint";
    if stdout.iter().all(u8::is_ascii_whitespace) {
        return Err(ParseError::Shape {
            detail: format!("no report (exit {})", code_name(code)),
            tool: TOOL,
        });
    }
    let value: serde_json::Value =
        serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool: TOOL,
        })?;
    let entries = value.as_array().ok_or_else(|| ParseError::Shape {
        detail: "expected JSON array".to_owned(),
        tool: TOOL,
    })?;
    let shape = |detail: &str| ParseError::Shape {
        detail: detail.to_owned(),
        tool: TOOL,
    };
    let mut findings = Vec::new();
    let mut reported: Vec<&str> = Vec::new();
    let mut saw_error = false;
    for entry in entries {
        let path = entry
            .get("filePath")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| shape("missing filePath"))?;
        let checked = known(TOOL, files, path)?;
        if reported.contains(&checked) {
            return Err(ParseError::Shape {
                detail: format!("{checked} was reported twice"),
                tool: TOOL,
            });
        }
        reported.push(checked);
        let errors = entry
            .get("errors")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| shape("missing errors"))?;
        for error in errors {
            findings.push(gplint_error(error, checked, &mut saw_error)?);
        }
    }
    if let Some(missing) = files.iter().find(|file| !reported.contains(file)) {
        return Err(ParseError::Shape {
            detail: format!("no result for {missing}"),
            tool: TOOL,
        });
    }
    if code == Some(0i32) && saw_error {
        return Err(ParseError::Shape {
            detail: "errors reported but exit 0".to_owned(),
            tool: TOOL,
        });
    }
    if !saw_error && code != Some(0i32) {
        return Err(ParseError::Shape {
            detail: format!("exit {} with no errors", code_name(code)),
            tool: TOOL,
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DIRTY: &str = r#"[{"filePath":"/s/a.feature","errors":[{"level":2,"message":"Missing Feature name","rule":"no-unnamed-features","line":1,"column":1}]}]"#;
    const CLEAN: &str = r#"[{"filePath":"/s/a.feature","errors":[]}]"#;
    const FILES: &[&str] = &["/s/a.feature"];

    #[test]
    fn gplint_reports_json_errors() {
        let findings = parse_gplint(DIRTY.as_bytes(), Some(1i32), FILES).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "no-unnamed-features");
        let actual = parse_gplint(CLEAN.as_bytes(), Some(0i32), FILES).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn gplint_parse_errors_cover_their_line() {
        let report = r#"[{"filePath":"/s/a.feature","errors":[{"message":"(1:1): expected","rule":"unexpected-error","line":1,"column":0,"level":2}]}]"#;
        let findings = parse_gplint(report.as_bytes(), Some(1i32), FILES).expect("parsed");
        assert_eq!(findings[0].finding.start.column, 1);
        assert_eq!(
            findings[0].finding.end.map(|end| end.column),
            Some(LINE_END)
        );
    }

    #[test]
    fn gplint_never_reports_a_failed_run_as_clean() {
        assert!(parse_gplint(b"", Some(0i32), FILES).err().is_some());
        assert!(parse_gplint(b"", Some(1i32), FILES).err().is_some());
        assert!(parse_gplint(b"{}", Some(0i32), FILES).err().is_some());
        assert!(parse_gplint(b"not json", Some(1i32), FILES).err().is_some());
        assert!(parse_gplint(&[0xff], Some(0i32), FILES).err().is_some());
        assert!(parse_gplint(b"[]", Some(0i32), FILES).err().is_some());
        assert!(
            parse_gplint(
                CLEAN.as_bytes(),
                Some(0i32),
                &["/s/a.feature", "/s/b.feature"]
            )
            .err()
            .is_some()
        );
        assert!(
            parse_gplint(DIRTY.as_bytes(), Some(1i32), &["/s/other.feature"])
                .err()
                .is_some()
        );
        let twice =
            r#"[{"filePath":"/s/a.feature","errors":[]},{"filePath":"/s/a.feature","errors":[]}]"#;
        assert!(
            parse_gplint(twice.as_bytes(), Some(0i32), FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_gplint(CLEAN.as_bytes(), Some(1i32), FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_gplint(DIRTY.as_bytes(), Some(0i32), FILES)
                .err()
                .is_some()
        );
    }

    #[test]
    fn gplint_warnings_exit_zero() {
        let report = r#"[{"filePath":"/s/a.feature","errors":[{"level":1,"message":"m","rule":"r","line":2,"column":3}]}]"#;
        let findings = parse_gplint(report.as_bytes(), Some(0i32), FILES).expect("parsed");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
    }

    #[test]
    fn gplint_columns_are_scalars_after_astral_characters() {
        let source = "  @\u{1f600} @a @a\n";
        let report = r#"[{"filePath":"/s/a.feature","errors":[{"level":2,"message":"m","rule":"no-duplicate-tags","line":1,"column":9}]}]"#;
        let findings = parse_gplint(report.as_bytes(), Some(1i32), FILES).expect("parsed");
        let placed = quality_adapter::place_finding(&findings[0].finding, "a.feature", source)
            .expect("placed");
        assert_eq!(placed.start_byte, Some(11));
    }
}
