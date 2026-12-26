use serde::Deserialize;

use quality_finding::common::{FileFinding, ParseError, code_name, finding, known};
use quality_finding::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "schema_check";

#[derive(Debug, Deserialize)]
struct SchemaLine {
    column: u64,
    kind: String,
    line: u64,
    message: String,
    path: String,
}

#[inline]
pub fn parse_schema_findings(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const KINDS: &[&str] = &[
        "schema-invalid",
        "schema-mismatch",
        "schema-missing",
        "schema-remote",
        "schema-unread",
        "syntax",
    ];
    if code != Some(0) {
        return Err(shape(format!(
            "exit {}: findings exist only on exit 0",
            code_name(code)
        )));
    }
    let text = core::str::from_utf8(stdout).map_err(|err| json(err.to_string()))?;
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let parsed: SchemaLine =
                serde_json::from_str(line).map_err(|err| json(err.to_string()))?;
            if !KINDS.contains(&parsed.kind.as_str()) {
                return Err(shape(format!("unknown finding kind {:?}", parsed.kind)));
            }
            if parsed.line == 0 || parsed.column == 0 {
                return Err(shape(format!("no position for {}", parsed.kind)));
            }
            let severity = if parsed.kind == "schema-remote" {
                ToolSeverity::Warning
            } else {
                ToolSeverity::Error
            };
            Ok(finding(
                TOOL,
                known(TOOL, files, &parsed.path)?,
                parsed.kind,
                parsed.message,
                severity,
                TextPosition {
                    line: parsed.line,
                    column: parsed.column,
                },
                ColumnEncoding::Scalars,
            ))
        })
        .collect()
}

const fn json(detail: String) -> ParseError {
    ParseError::Json { detail, tool: TOOL }
}

const fn shape(detail: String) -> ParseError {
    ParseError::Shape { detail, tool: TOOL }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(path: &str, kind: &str, line: u64, column: u64) -> String {
        serde_json::json!({
            "column": column, "kind": kind, "line": line, "message": "m", "path": path,
        })
        .to_string()
    }

    #[test]
    fn findings_keep_their_file_kind_and_position() {
        let stdout = format!(
            "{}\n\n{}\n",
            line("a.json", "schema-mismatch", 3, 7),
            line("b/[id].toml", "schema-remote", 1, 1),
        );
        let found = parse_schema_findings(stdout.as_bytes(), Some(0), &["a.json", "b/[id].toml"])
            .expect("parsed");
        let seen: Vec<_> = found
            .iter()
            .map(|each| {
                (
                    each.file.as_str(),
                    each.finding.tool_id.as_str(),
                    each.finding.rule_id.as_str(),
                    each.finding.severity,
                    each.finding.start,
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                (
                    "a.json",
                    "schema_check",
                    "schema-mismatch",
                    ToolSeverity::Error,
                    TextPosition { line: 3, column: 7 }
                ),
                (
                    "b/[id].toml",
                    "schema_check",
                    "schema-remote",
                    ToolSeverity::Warning,
                    TextPosition { line: 1, column: 1 }
                ),
            ]
        );
    }

    #[test]
    fn output_that_is_no_report_is_an_error() {
        let clean = line("a.json", "syntax", 1, 1);
        let found = parse_schema_findings(clean.as_bytes(), Some(0), &["a.json"]);
        assert_eq!(found.expect("a report").len(), 1);
        for (stdout, code) in [
            (clean.as_bytes(), Some(1)),
            (clean.as_bytes(), None),
            (b"".as_slice(), Some(2)),
            (b"\xff", Some(0)),
            (b"{nope", Some(0)),
            (
                br#"{"path":"a.json","line":1,"column":1,"kind":"syntax"}"#,
                Some(0),
            ),
            (line("a.json", "other", 1, 1).as_bytes(), Some(0)),
            (line("a.json", "syntax", 0, 1).as_bytes(), Some(0)),
            (line("a.json", "syntax", 1, 0).as_bytes(), Some(0)),
            (line("b.json", "syntax", 1, 1).as_bytes(), Some(0)),
        ] {
            assert!(
                parse_schema_findings(stdout, code, &["a.json"]).is_err(),
                "{code:?}: {}",
                String::from_utf8_lossy(stdout)
            );
        }
    }
}
