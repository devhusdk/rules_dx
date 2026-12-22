use quality_finding::common::{
    FileFinding, ParseError, as_text, code_name, finding, json_text, known_lexical,
    require_findings, unformatted_at,
};
use quality_finding::{ColumnEncoding, TextPosition, ToolSeverity};
use std::path::Path;

const TOOL: &str = "tombi";

const NOT_FORMATTED: &str = "not-formatted";

const IO_ERROR: &str = "io-error";

fn start(entry: &serde_json::Value) -> Result<TextPosition, ParseError> {
    let range = entry
        .get("range")
        .ok_or_else(|| ParseError::shape(TOOL, "missing range"))?;
    if range.is_null() {
        return Ok(TextPosition { line: 1, column: 1 });
    }
    let field = |key: &str| {
        range
            .get("start")
            .and_then(|start| start.get(key))
            .and_then(serde_json::Value::as_u64)
            .map(|number| number.max(1))
            .ok_or_else(|| ParseError::shape(TOOL, format!("missing range.start.{key}")))
    };
    Ok(TextPosition {
        line: field("line")?,
        column: field("column")?,
    })
}

#[inline]
pub fn parse_tombi(
    report: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
    cwd: &Path,
) -> Result<Vec<FileFinding>, ParseError> {
    if !matches!(code, Some(0i32 | 1i32)) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "exit {}: {}",
                code_name(code),
                String::from_utf8_lossy(stderr).trim()
            ),
        ));
    }
    let entries: Vec<serde_json::Value> =
        serde_json::from_str(as_text(TOOL, report)?).map_err(|err| ParseError::Json {
            detail: format!("the diagnostics file must be one JSON array ({err})"),
            tool: TOOL,
        })?;
    let mut findings = Vec::with_capacity(entries.len());
    for entry in &entries {
        let path = cwd.join(json_text(TOOL, entry, "path")?);
        let file = known_lexical(TOOL, files, &path.to_string_lossy())?;
        let rule_id = json_text(TOOL, entry, "code")?;
        let message = json_text(TOOL, entry, "message")?.trim();
        if rule_id == IO_ERROR {
            return Err(ParseError::shape(TOOL, format!("{file}: {message}")));
        }
        if rule_id == NOT_FORMATTED {
            findings.push(unformatted_at(TOOL, file, 1, 1, ColumnEncoding::Scalars));
            continue;
        }
        let severity = match json_text(TOOL, entry, "level")? {
            "error" => ToolSeverity::Error,
            "warning" => ToolSeverity::Warning,
            other => return Err(ParseError::shape(TOOL, format!("unknown level {other:?}"))),
        };
        if message.is_empty() {
            return Err(ParseError::shape(TOOL, "missing message"));
        }
        findings.push(finding(
            TOOL,
            file,
            rule_id.to_owned(),
            message.to_owned(),
            severity,
            start(entry)?,
            ColumnEncoding::Scalars,
        ));
    }
    require_findings(TOOL, &findings, code)?;
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: &str = r#"[
  {"path": "/s/a.toml", "level": "error", "code": "syntax/expected-value", "message": "expected value", "range": {"start": {"line": 2, "column": 5}, "end": {"line": 3, "column": 1}}},
  {"path": "b.toml", "level": "warning", "code": "discouraged/key-empty", "message": "an empty key is discouraged", "range": {"start": {"line": 1, "column": 1}, "end": {"line": 1, "column": 3}}},
  {"path": "/s/c.toml", "level": "error", "code": "not-formatted", "message": "File is not formatted", "range": null}
]"#;

    const FILES: &[&str] = &["/s/a.toml", "/s/b.toml", "/s/c.toml"];

    #[test]
    fn tombi_reports_rules_levels_and_unformatted_files() {
        let findings =
            parse_tombi(DIRTY.as_bytes(), b"", Some(1i32), FILES, Path::new("/s")).expect("parsed");
        assert_eq!(findings.len(), 3);
        assert_eq!(findings[0].file, "/s/a.toml");
        assert_eq!(findings[0].finding.rule_id, "syntax/expected-value");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(
            findings[0].finding.start,
            TextPosition { line: 2, column: 5 }
        );
        assert_eq!(findings[1].finding.severity, ToolSeverity::Warning);
        assert_eq!(findings[1].finding.rule_id, "discouraged/key-empty");
        assert_eq!(findings[2].file, "/s/c.toml");
        assert_eq!(findings[2].finding.message, "file is not formatted");
        assert_eq!(
            findings[2].finding.start,
            TextPosition { line: 1, column: 1 }
        );
    }

    #[test]
    fn tombi_clean_and_warning_reports_exit_zero() {
        let clean = parse_tombi(b"[]", b"", Some(0i32), FILES, Path::new("/s")).expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        let warning = r#"[{"path": "/s/./b.toml", "level": "warning", "code": "discouraged/key-empty", "message": "m", "range": null}]"#;
        let warned = parse_tombi(warning.as_bytes(), b"", Some(0i32), FILES, Path::new("/s"))
            .expect("parsed");
        assert_eq!(warned.len(), 1);
        assert_eq!(warned[0].file, "/s/b.toml");
    }

    #[test]
    fn tombi_rejects_reports_outside_the_grammar() {
        assert!(
            parse_tombi(b"[]", b"", Some(1i32), FILES, Path::new("/s"))
                .err()
                .is_some()
        );
        assert!(
            parse_tombi(b"[]", b"boom", Some(2i32), FILES, Path::new("/s"))
                .err()
                .is_some()
        );
        assert!(
            parse_tombi(b"", b"", Some(0i32), FILES, Path::new("/s"))
                .err()
                .is_some()
        );
        assert!(
            parse_tombi(&[0xff], b"", Some(1i32), FILES, Path::new("/s"))
                .err()
                .is_some()
        );
        assert!(
            parse_tombi(
                DIRTY.as_bytes(),
                b"",
                Some(1i32),
                &["/s/a.toml"],
                Path::new("/s")
            )
            .err()
            .is_some()
        );
        let io = r#"[{"path": "/s/a.toml", "level": "error", "code": "io-error", "message": "File not found", "range": null}]"#;
        assert!(
            parse_tombi(io.as_bytes(), b"", Some(1i32), FILES, Path::new("/s"))
                .err()
                .is_some()
        );
        let level = r#"[{"path": "/s/a.toml", "level": "hint", "code": "x", "message": "m", "range": null}]"#;
        assert!(
            parse_tombi(level.as_bytes(), b"", Some(1i32), FILES, Path::new("/s"))
                .err()
                .is_some()
        );
    }
}
