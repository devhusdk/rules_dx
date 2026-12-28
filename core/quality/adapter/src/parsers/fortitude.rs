use dx_host::Os;
use serde::Deserialize;

use super::common::{FileFinding, ParseError, code_name, known_native_for};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "fortitude";

#[derive(Debug, Deserialize)]
struct Position {
    column: u64,
    row: u64,
}

#[derive(Debug, Deserialize)]
struct Diagnostic {
    code: String,
    end_location: Position,
    filename: String,
    location: Position,
    message: String,
    severity: String,
}

fn severity(value: &str) -> Result<ToolSeverity, ParseError> {
    match value {
        "error" => Ok(ToolSeverity::Error),
        "warning" => Ok(ToolSeverity::Warning),
        "info" => Ok(ToolSeverity::Info),
        _ => Err(ParseError::shape(
            TOOL,
            format!("unknown severity: {value}"),
        )),
    }
}

impl Position {
    fn text(&self) -> TextPosition {
        TextPosition {
            column: self.column,
            line: self.row,
        }
    }
}

#[inline]
pub fn parse_fortitude(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_fortitude_for(stdout, code, files, Os::host())
}

#[inline]
pub fn parse_fortitude_for(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    os: Os,
) -> Result<Vec<FileFinding>, ParseError> {
    if !matches!(code, Some(0i32 | 1i32)) {
        return Err(ParseError::shape(
            TOOL,
            format!("unexpected exit {}", code_name(code)),
        ));
    }
    let diagnostics: Vec<Diagnostic> =
        serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool: TOOL,
        })?;
    let fails = diagnostics.iter().any(|found| found.severity != "info");
    if fails != (code == Some(1i32)) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "exit {} with {} diagnostics",
                code_name(code),
                diagnostics.len()
            ),
        ));
    }
    let mut findings = Vec::with_capacity(diagnostics.len());
    for diagnostic in &diagnostics {
        let checked = known_native_for(TOOL, files, &diagnostic.filename, os)?;
        findings.push(FileFinding {
            file: checked.to_owned(),
            finding: Finding {
                tool_id: TOOL.to_owned(),
                rule_id: diagnostic.code.clone(),
                message: diagnostic.message.clone(),
                severity: severity(&diagnostic.severity)?,
                start: diagnostic.location.text(),
                end: Some(diagnostic.end_location.text()),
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

    const FILES: [&str; 2] = ["/s/fortran/a.f90", "/s/fortran/b.F90"];

    const DIRTY: &str = r#"[{"code":"C001","name":"implicit-typing","severity":"error","end_location":{"column":1,"row":2},"filename":"/s/fortran/a.f90","fix":{"applicability":"unsafe","edits":[],"message":"Insert `implicit none`"},"location":{"column":1,"row":1},"message":"program uses implicit typing","url":"https://fortitude.readthedocs.io//en/stable/rules/implicit-typing"}]"#;

    const SYNTAX: &str = r#"[{"code":"E001","name":"syntax-error","severity":"error","end_location":{"column":1,"row":5},"filename":"/s/fortran/b.F90","fix":null,"location":{"column":1,"row":1},"message":"Syntax error","url":null}]"#;

    #[test]
    fn fortitude_is_clean_on_an_empty_array_and_exit_zero() {
        let actual = parse_fortitude(b"[]", Some(0i32), &FILES).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn fortitude_locates_each_diagnostic() {
        let findings = parse_fortitude(DIRTY.as_bytes(), Some(1i32), &FILES).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/fortran/a.f90");
        assert_eq!(findings[0].finding.tool_id, "fortitude");
        assert_eq!(findings[0].finding.rule_id, "C001");
        assert_eq!(findings[0].finding.message, "program uses implicit typing");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(
            (findings[0].finding.start, findings[0].finding.end),
            (
                TextPosition { line: 1, column: 1 },
                Some(TextPosition { line: 2, column: 1 })
            )
        );
    }

    #[test]
    fn fortitude_exits_zero_when_every_diagnostic_is_info() {
        let info = DIRTY.replace("\"error\"", "\"info\"");
        let findings = parse_fortitude(info.as_bytes(), Some(0i32), &FILES).expect("parsed");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Info);
        assert!(
            parse_fortitude(info.as_bytes(), Some(1i32), &FILES)
                .err()
                .is_some()
        );
    }

    #[test]
    fn fortitude_reports_a_syntax_error_as_a_finding() {
        let findings = parse_fortitude(SYNTAX.as_bytes(), Some(1i32), &FILES).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/fortran/b.F90");
        assert_eq!(findings[0].finding.rule_id, "E001");
    }

    #[test]
    fn fortitude_fails_closed() {
        assert!(parse_fortitude(b"[]", Some(1i32), &FILES).err().is_some());
        assert!(
            parse_fortitude(DIRTY.as_bytes(), Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_fortitude(b"[]", Some(2i32), &FILES).err().is_some());
        assert!(
            parse_fortitude(DIRTY.as_bytes(), Some(2i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_fortitude(b"[]", None, &FILES).err().is_some());
        assert!(
            parse_fortitude(&DIRTY.as_bytes()[..60], Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_fortitude(b"error: bad flag", Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_fortitude(b"", Some(0i32), &FILES).err().is_some());
        assert!(
            parse_fortitude(&[0xff, 0xfe], Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_fortitude(DIRTY.as_bytes(), Some(1i32), &["/s/other.f90"])
                .err()
                .is_some()
        );
        let odd = DIRTY.replace("\"error\"", "\"fatal\"");
        assert!(
            parse_fortitude(odd.as_bytes(), Some(1i32), &FILES)
                .err()
                .is_some()
        );
    }

    #[test]
    fn fortitude_accepts_either_separator_on_every_os() {
        let files = ["C:\\s\\fortran\\a.f90"];
        let report = DIRTY.replace("/s/fortran/a.f90", "C:/s/fortran/a.f90");
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            assert!(
                parse_fortitude_for(report.as_bytes(), Some(1), &files, os)
                    .ok()
                    .is_some(),
                "{os:?}"
            );
        }
    }
}
