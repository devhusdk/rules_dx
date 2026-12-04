//! Parser for selene output.

use serde::Deserialize;

use super::common::{FileFinding, ParseError, check_output_size, code_name, known_native};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "selene";

#[derive(Debug, Deserialize)]
struct Span {
    start_line: u64,
    start_column: u64,
    end_line: u64,
    end_column: u64,
}

#[derive(Debug, Deserialize)]
struct Label {
    filename: String,
    span: Span,
}

#[derive(Debug, Deserialize)]
struct Diagnostic {
    severity: String,
    code: String,
    message: String,
    primary_label: Label,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum Line {
    Diagnostic(Box<Diagnostic>),
    Summary {},
}

fn severity(value: &str) -> Result<ToolSeverity, ParseError> {
    match value {
        "Error" => Ok(ToolSeverity::Error),
        "Warning" => Ok(ToolSeverity::Warning),
        "Note" | "Help" => Ok(ToolSeverity::Info),
        _ => Err(ParseError::shape(
            TOOL,
            format!("unknown severity: {value}"),
        )),
    }
}

fn position(line: u64, column: u64) -> Result<TextPosition, ParseError> {
    let overflow = || ParseError::shape(TOOL, "position overflow");
    Ok(TextPosition {
        line: line.checked_add(1).ok_or_else(overflow)?,
        column: column.checked_add(1).ok_or_else(overflow)?,
    })
}

/// Parses selene.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_selene(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    check_output_size(TOOL, stdout)?;
    if !matches!(code, Some(0_i32 | 1_i32)) {
        return Err(ParseError::shape(
            TOOL,
            format!("unexpected exit {}", code_name(code)),
        ));
    }
    let text = std::str::from_utf8(stdout).map_err(|err| ParseError::Json {
        tool: TOOL,
        detail: err.to_string(),
    })?;
    let mut findings = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let parsed: Line = serde_json::from_str(line).map_err(|err| ParseError::Json {
            tool: TOOL,
            detail: err.to_string(),
        })?;
        let Line::Diagnostic(diagnostic) = parsed else {
            continue;
        };
        let checked = known_native(TOOL, files, &diagnostic.primary_label.filename)?;
        let span = &diagnostic.primary_label.span;
        let finding = FileFinding {
            file: checked.to_owned(),
            finding: Finding {
                tool_id: TOOL.to_owned(),
                rule_id: diagnostic.code.clone(),
                message: diagnostic.message.clone(),
                severity: severity(&diagnostic.severity)?,
                start: position(span.start_line, span.start_column)?,
                end: Some(position(span.end_line, span.end_column)?),
                suggestions: Vec::new(),
                encoding: ColumnEncoding::Scalars,
                related: Vec::new(),
            },
        };
        if !findings.iter().any(|seen: &FileFinding| {
            seen.file == finding.file
                && seen.finding.rule_id == finding.finding.rule_id
                && seen.finding.start == finding.finding.start
                && seen.finding.message == finding.finding.message
        }) {
            findings.push(finding);
        }
    }
    if findings.is_empty() != (code == Some(0_i32)) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "exit {} with {} diagnostics",
                code_name(code),
                findings.len()
            ),
        ));
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::super::common::MAX_OUTPUT_BYTES;
    use super::*;

    const FILES: [&str; 2] = ["/s/lua/a.lua", "/s/lua/b.lua"];

    const DIRTY: &str = r#"{"type":"Diagnostic","severity":"Warning","code":"undefined_variable","message":"`foo` is not defined","primary_label":{"filename":"/s/lua/a.lua","span":{"start":0,"start_line":2,"start_column":4,"end":3,"end_line":2,"end_column":7},"message":""},"notes":[],"secondary_labels":[]}
{"type":"Summary","errors":0,"warnings":1,"parse_errors":0}
"#;

    const SYNTAX: &str = r#"{"type":"Diagnostic","severity":"Error","code":"parse_error","message":"unexpected token `=`","primary_label":{"filename":"/s/lua/b.lua","span":{"start":6,"start_line":0,"start_column":6,"end":7,"end_line":0,"end_column":7},"message":"x"},"notes":[],"secondary_labels":[]}
"#;

    #[test]
    fn selene_is_clean_on_no_output_and_exit_zero() {
        let actual = parse_selene(b"", Some(0_i32), &FILES).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        let summary = br#"{"type":"Summary","errors":0,"warnings":0,"parse_errors":0}"#;
        let actual = parse_selene(summary, Some(0_i32), &FILES).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn selene_converts_zero_based_positions() {
        let findings = parse_selene(DIRTY.as_bytes(), Some(1_i32), &FILES).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/lua/a.lua");
        assert_eq!(findings[0].finding.tool_id, "selene");
        assert_eq!(findings[0].finding.rule_id, "undefined_variable");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(
            (findings[0].finding.start, findings[0].finding.end),
            (
                TextPosition { line: 3, column: 5 },
                Some(TextPosition { line: 3, column: 8 })
            )
        );
    }

    #[test]
    fn selene_reports_a_parse_error_as_a_finding() {
        let findings = parse_selene(SYNTAX.as_bytes(), Some(1_i32), &FILES).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/lua/b.lua");
        assert_eq!(findings[0].finding.rule_id, "parse_error");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn selene_fails_closed() {
        assert!(parse_selene(b"", Some(1_i32), &FILES).err().is_some());
        assert!(
            parse_selene(b"ERROR: no such file", Some(1_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_selene(DIRTY.as_bytes(), Some(0_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_selene(b"", Some(2_i32), &FILES).err().is_some());
        assert!(
            parse_selene(DIRTY.as_bytes(), Some(101_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_selene(b"", None, &FILES).err().is_some());
        assert!(
            parse_selene(&DIRTY.as_bytes()[..60], Some(1_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_selene(&[0xff, 0xfe], Some(1_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_selene(DIRTY.as_bytes(), Some(1_i32), &["/s/other.lua"])
                .err()
                .is_some()
        );
        let odd = DIRTY.replace("\"Warning\"", "\"Fatal\"");
        assert!(
            parse_selene(odd.as_bytes(), Some(1_i32), &FILES)
                .err()
                .is_some()
        );
    }

    #[test]
    fn selene_columns_are_scalars_not_bytes() {
        let report = DIRTY
            .replace(
                "\"start_line\":2,\"start_column\":4",
                "\"start_line\":0,\"start_column\":10",
            )
            .replace(
                "\"end_line\":2,\"end_column\":7",
                "\"end_line\":0,\"end_column\":11",
            );
        let findings = parse_selene(report.as_bytes(), Some(1_i32), &FILES).expect("parsed");
        assert_eq!(
            findings[0].finding.start,
            TextPosition {
                line: 1,
                column: 11
            }
        );
        assert_eq!(findings[0].finding.encoding, ColumnEncoding::Scalars);
    }

    #[test]
    fn selene_collapses_a_repeated_parse_error() {
        let doubled = format!("{SYNTAX}{SYNTAX}");
        let findings = parse_selene(doubled.as_bytes(), Some(1_i32), &FILES).expect("parsed");
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn selene_rejects_oversize_output() {
        let big = vec![b' '; MAX_OUTPUT_BYTES + 1];
        assert!(parse_selene(&big, Some(0_i32), &FILES).err().is_some());
    }

    #[test]
    fn selene_tolerates_a_missing_summary() {
        let no_summary: String = DIRTY.lines().take(1).collect::<Vec<_>>().join("\n");
        assert_eq!(
            parse_selene(no_summary.as_bytes(), Some(1_i32), &FILES)
                .expect("parsed")
                .len(),
            1
        );
    }

    #[cfg(windows)]
    #[test]
    fn selene_accepts_either_separator_on_windows() {
        let files = ["C:\\s\\lua\\a.lua"];
        let report = DIRTY.replace("/s/lua/a.lua", "C:/s/lua/a.lua");
        assert!(
            parse_selene(report.as_bytes(), Some(1), &files)
                .ok()
                .is_some()
        );
    }
}
