use serde::Deserialize;

use super::common::{FileFinding, ParseError, code_name, known_native};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "zanuda";

#[derive(Debug, Deserialize)]
struct Start {
    line: u64,
}

#[derive(Debug, Deserialize)]
struct Range {
    start: Start,
}

#[derive(Debug, Deserialize)]
struct Location {
    path: String,
    range: Range,
}

#[derive(Debug, Deserialize)]
struct Code {
    value: String,
}

#[derive(Debug, Deserialize)]
struct Line {
    code: Code,
    location: Location,
    message: String,
}

fn position(line: u64) -> Result<TextPosition, ParseError> {
    if line == 0 {
        return Err(ParseError::shape(TOOL, "line 0 in a finding"));
    }
    Ok(TextPosition { line, column: 1 })
}

#[inline]
pub fn parse_zanuda(
    report: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    if code != Some(0i32) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "exit {}: {}",
                code_name(code),
                String::from_utf8_lossy(stderr).trim()
            ),
        ));
    }
    let text = core::str::from_utf8(report).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    let mut findings = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let parsed: Line = serde_json::from_str(line).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool: TOOL,
        })?;
        if parsed.code.value.is_empty() {
            return Err(ParseError::shape(TOOL, "finding with an empty rule id"));
        }
        let checked = known_native(TOOL, files, &parsed.location.path)?;
        findings.push(FileFinding {
            file: checked.to_owned(),
            finding: Finding {
                tool_id: TOOL.to_owned(),
                rule_id: parsed.code.value,
                message: parsed.message.trim_end().to_owned(),
                severity: ToolSeverity::Warning,
                start: position(parsed.location.range.start.line)?,
                end: None,
                suggestions: Vec::new(),
                encoding: ColumnEncoding::Scalars,
                related: Vec::new(),
            },
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 2] = ["/s/a.ml", "/s/b.mli"];

    const DIRTY: &str = concat!(
        r#"{"message":"Executing 'if ... then true' smells bad\n","location":{"path":"/s/a.ml","range":{"start":{"line":1,"column":1}}},"severity":"INFO","code":{"value":"if_bool","url":"https://kakadu.github.io/zanuda/"}}"#,
        "\n",
        r#"{"message":"Type name `fooBar` should be in snake case","location":{"path":"/s/b.mli","range":{"start":{"line":4,"column":1}}},"severity":"INFO","code":{"value":"camel_cased_types","url":"https://kakadu.github.io/zanuda/"}}"#,
        "\n",
    );

    #[test]
    fn zanuda_is_clean_on_an_empty_report() {
        let actual = parse_zanuda(b"", b"", Some(0i32), &FILES).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn zanuda_reads_the_rule_line_and_file() {
        let findings = parse_zanuda(DIRTY.as_bytes(), b"", Some(0i32), &FILES).expect("parsed");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, "/s/a.ml");
        assert_eq!(findings[0].finding.tool_id, "zanuda");
        assert_eq!(findings[0].finding.rule_id, "if_bool");
        assert_eq!(
            findings[0].finding.message,
            "Executing 'if ... then true' smells bad"
        );
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(
            findings[0].finding.start,
            TextPosition { line: 1, column: 1 }
        );
        assert_eq!(findings[0].finding.end, None);
        assert_eq!(findings[1].file, "/s/b.mli");
        assert_eq!(findings[1].finding.start.line, 4);
    }

    #[test]
    fn zanuda_accepts_crlf_and_a_missing_final_newline() {
        let crlf = DIRTY.replace('\n', "\r\n");
        assert_eq!(
            parse_zanuda(crlf.as_bytes(), b"", Some(0i32), &FILES)
                .expect("parsed")
                .len(),
            2
        );
        assert_eq!(
            parse_zanuda(DIRTY.trim_end().as_bytes(), b"", Some(0i32), &FILES)
                .expect("parsed")
                .len(),
            2
        );
    }

    #[test]
    fn zanuda_failure_shows_its_stderr() {
        let err = parse_zanuda(b"", b"cannot read cmt\n", Some(1i32), &FILES).expect_err("crash");
        assert!(
            err.to_string().ends_with("exit 1: cannot read cmt"),
            "{err}"
        );
    }

    #[test]
    fn zanuda_fails_closed() {
        assert!(parse_zanuda(b"", b"", Some(1i32), &FILES).err().is_some());
        assert!(
            parse_zanuda(DIRTY.as_bytes(), b"", Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_zanuda(b"", b"", Some(2i32), &FILES).err().is_some());
        assert!(parse_zanuda(b"", b"", None, &FILES).err().is_some());
        assert!(
            parse_zanuda(b"not json", b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_zanuda(&DIRTY.as_bytes()[..60], b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_zanuda(&[0xff, 0xfe], b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_zanuda(DIRTY.as_bytes(), b"", Some(0i32), &["/s/other.ml"])
                .err()
                .is_some()
        );
        let no_code = DIRTY.replace(
            r#""code":{"value":"if_bool","url":"https://kakadu.github.io/zanuda/"}"#,
            r#""code":{}"#,
        );
        assert!(
            parse_zanuda(no_code.as_bytes(), b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        let empty_code = DIRTY.replace("\"if_bool\"", "\"\"");
        assert!(
            parse_zanuda(empty_code.as_bytes(), b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        let line_zero = DIRTY.replace("\"line\":1", "\"line\":0");
        assert!(
            parse_zanuda(line_zero.as_bytes(), b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
    }
}
