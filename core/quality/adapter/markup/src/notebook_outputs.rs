use serde::Deserialize;

use quality_finding::common::{FileFinding, ParseError, code_name, finding, known_native};
use quality_finding::{ColumnEncoding, TextPosition, ToolSeverity};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OutputLine {
    cell: u64,
    column: u64,
    line: u64,
    message: String,
    path: String,
    rule: String,
}

#[inline]
pub fn parse_notebook_outputs(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "notebook_outputs";
    const RULES: &[&str] = &["cell-outputs", "execution-count"];
    if !matches!(code, Some(0i32 | 1i32)) {
        return Err(ParseError::Shape {
            detail: format!("exit {}: expected 0 or 1", code_name(code)),
            tool: TOOL,
        });
    }
    let text = core::str::from_utf8(stdout).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    let mut findings = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let parsed: OutputLine = serde_json::from_str(line).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool: TOOL,
        })?;
        if !RULES.contains(&parsed.rule.as_str()) {
            return Err(ParseError::Shape {
                detail: format!("unknown rule {:?}", parsed.rule),
                tool: TOOL,
            });
        }
        if parsed.cell == 0 {
            return Err(ParseError::Shape {
                detail: format!("zero cell for {}", parsed.rule),
                tool: TOOL,
            });
        }
        let checked = known_native(TOOL, files, &parsed.path)?;
        findings.push(finding(
            TOOL,
            checked,
            parsed.rule,
            parsed.message,
            ToolSeverity::Error,
            TextPosition {
                line: parsed.line,
                column: parsed.column,
            },
            ColumnEncoding::Scalars,
        ));
    }
    if code == Some(0i32) && !findings.is_empty() {
        return Err(ParseError::Shape {
            detail: "findings on exit 0".to_owned(),
            tool: TOOL,
        });
    }
    if code == Some(1i32) && findings.is_empty() {
        return Err(ParseError::Shape {
            detail: "exit 1 with no findings".to_owned(),
            tool: TOOL,
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: &str = "{\"path\":\"/w/a.ipynb\",\"cell\":2,\"line\":9,\"column\":4,\"rule\":\"cell-outputs\",\"message\":\"cell 2: code cell has saved outputs\"}\n";

    #[test]
    fn clean_exit_zero_has_no_findings() {
        let actual = parse_notebook_outputs(b"", Some(0i32), &["/w/a.ipynb"]).unwrap();
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn dirty_exit_one_parses_findings() {
        let found = parse_notebook_outputs(DIRTY.as_bytes(), Some(1i32), &["/w/a.ipynb"]).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "/w/a.ipynb");
        assert_eq!(found[0].finding.rule_id, "cell-outputs");
        assert_eq!(found[0].finding.start, TextPosition { line: 9, column: 4 });
        assert!(found[0].finding.message.starts_with("cell 2:"));
    }

    #[test]
    fn fails_closed() {
        let files = ["/w/a.ipynb"];
        assert!(
            parse_notebook_outputs(DIRTY.as_bytes(), Some(0i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_notebook_outputs(b"", Some(1i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_notebook_outputs(b"not json\n", Some(1i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_notebook_outputs(DIRTY.as_bytes(), Some(2i32), &files)
                .err()
                .is_some()
        );
        assert!(parse_notebook_outputs(b"", None, &files).err().is_some());
        assert!(
            parse_notebook_outputs(DIRTY.as_bytes(), Some(1i32), &["/w/b.ipynb"])
                .err()
                .is_some()
        );
        let bad = DIRTY.replace("cell-outputs", "other");
        assert!(
            parse_notebook_outputs(bad.as_bytes(), Some(1i32), &files)
                .err()
                .is_some()
        );
    }
}
