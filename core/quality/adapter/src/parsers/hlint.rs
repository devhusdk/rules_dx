use dx_path_core::host::Os;
use serde::Deserialize;

use super::common::{FileFinding, ParseError, code_name, known_native_for};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "hlint";

const PARSE_ERROR: &str = "Parse error";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hint {
    end_column: u64,
    end_line: u64,
    file: String,
    from: Option<String>,
    #[serde(rename = "hint")]
    message: String,
    severity: String,
    start_column: u64,
    start_line: u64,
    to: Option<String>,
}

fn severity(value: &str) -> Result<ToolSeverity, ParseError> {
    match value {
        "Error" => Ok(ToolSeverity::Error),
        "Warning" => Ok(ToolSeverity::Warning),
        "Suggestion" => Ok(ToolSeverity::Info),
        _ => Err(ParseError::shape(
            TOOL,
            format!("unknown severity: {value}"),
        )),
    }
}

fn message(hint: &Hint) -> String {
    if hint.message.starts_with(PARSE_ERROR) {
        return hint.message.clone();
    }
    match (hint.from.as_deref(), hint.to.as_deref()) {
        (Some(from), Some(to)) if !from.is_empty() => {
            format!("{}: found `{from}`, perhaps `{to}`", hint.message)
        }
        (Some(from), None) if !from.is_empty() => {
            format!("{}: found `{from}`, perhaps remove it", hint.message)
        }
        _ => hint.message.clone(),
    }
}

#[inline]
pub fn parse_hlint(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_hlint_for(stdout, stderr, code, files, Os::host())
}

#[inline]
pub fn parse_hlint_for(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
    os: Os,
) -> Result<Vec<FileFinding>, ParseError> {
    if String::from_utf8_lossy(stderr).contains("error while loading shared libraries") {
        return Err(ParseError::shape(
            TOOL,
            "the host lacks libgmp.so.10; install it or set --@rules_dx//config:tool_hlint"
                .to_owned(),
        ));
    }
    if !matches!(code, Some(0i32 | 1i32)) {
        return Err(ParseError::shape(
            TOOL,
            format!("unexpected exit {}", code_name(code)),
        ));
    }
    let hints: Vec<Hint> = serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    if hints.is_empty() != (code == Some(0i32)) {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {} with {} hints", code_name(code), hints.len()),
        ));
    }
    let mut findings = Vec::with_capacity(hints.len());
    for hint in &hints {
        if hint.start_line == 0 || hint.start_column == 0 {
            return Err(ParseError::shape(TOOL, "zero start position".to_owned()));
        }
        let checked = known_native_for(TOOL, files, &hint.file, os)?;
        let end = (hint.end_line != 0 && hint.end_column != 0).then_some(TextPosition {
            line: hint.end_line,
            column: hint.end_column,
        });
        let rule_id = if hint.message.starts_with(PARSE_ERROR) {
            PARSE_ERROR.to_owned()
        } else {
            hint.message.clone()
        };
        findings.push(FileFinding {
            file: checked.to_owned(),
            finding: Finding {
                tool_id: TOOL.to_owned(),
                rule_id,
                message: message(hint),
                severity: severity(&hint.severity)?,
                start: TextPosition {
                    line: hint.start_line,
                    column: hint.start_column,
                },
                end,
                suggestions: Vec::new(),
                encoding: ColumnEncoding::ScalarsTabs { width: 8 },
                related: Vec::new(),
            },
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 2] = ["/s/haskell/A.hs", "/s/haskell/B.hs"];

    const DIRTY: &str = r#"[{"module":["A"],"decl":["f"],"severity":"Warning","hint":"Evaluate","file":"/s/haskell/A.hs","startLine":2,"startColumn":5,"endLine":2,"endColumn":21,"from":"map (\\ x -> x) []","to":"[]","note":[],"refactorings":"[]"}
,{"module":["A"],"decl":["f"],"severity":"Warning","hint":"Use id","file":"/s/haskell/A.hs","startLine":2,"startColumn":10,"endLine":2,"endColumn":17,"from":"\\ x -> x","to":"id","note":[],"refactorings":"[]"}]"#;

    const SYNTAX: &str = r#"[{"module":[],"decl":[],"severity":"Error","hint":"Parse error: on input `='","file":"/s/haskell/B.hs","startLine":3,"startColumn":11,"endLine":3,"endColumn":12,"from":"  x\n","to":null,"note":[],"refactorings":"[]"}]"#;

    fn parse(stdout: &str, code: i32) -> Result<Vec<FileFinding>, ParseError> {
        parse_hlint(stdout.as_bytes(), b"", Some(code), &FILES)
    }

    #[test]
    fn hlint_is_clean_on_an_empty_array_and_exit_zero() {
        let actual = parse("[]", 0).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn hlint_locates_each_hint() {
        let findings = parse(DIRTY, 1).expect("parsed");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[1].file, "/s/haskell/A.hs");
        assert_eq!(findings[1].finding.tool_id, "hlint");
        assert_eq!(findings[1].finding.rule_id, "Use id");
        assert_eq!(
            findings[1].finding.message,
            "Use id: found `\\ x -> x`, perhaps `id`"
        );
        assert_eq!(findings[1].finding.severity, ToolSeverity::Warning);
        assert_eq!(
            (findings[1].finding.start, findings[1].finding.end),
            (
                TextPosition {
                    line: 2,
                    column: 10
                },
                Some(TextPosition {
                    line: 2,
                    column: 17
                })
            )
        );
        assert_eq!(
            findings[1].finding.encoding,
            ColumnEncoding::ScalarsTabs { width: 8 }
        );
    }

    #[test]
    fn hlint_reports_a_parse_error_as_a_finding() {
        let findings = parse(SYNTAX, 1).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/haskell/B.hs");
        assert_eq!(findings[0].finding.rule_id, "Parse error");
        assert_eq!(findings[0].finding.message, "Parse error: on input `='");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn hlint_maps_suggestions_to_info_and_rejects_unknown_severities() {
        let info = SYNTAX.replace("\"Error\"", "\"Suggestion\"");
        assert_eq!(
            parse(&info, 1).expect("parsed")[0].finding.severity,
            ToolSeverity::Info
        );
        assert!(
            parse(&SYNTAX.replace("\"Error\"", "\"Ignore\""), 1)
                .err()
                .is_some()
        );
        assert!(
            parse(&SYNTAX.replace("\"Error\"", "\"Fatal\""), 1)
                .err()
                .is_some()
        );
    }

    #[test]
    fn hlint_fails_closed() {
        assert!(parse("[]", 1).err().is_some());
        assert!(parse(SYNTAX, 0).err().is_some());
        assert!(parse("[]", 2).err().is_some());
        assert!(parse(SYNTAX, 2).err().is_some());
        assert!(parse("", 127).err().is_some());
        assert!(parse_hlint(b"[]", b"", None, &FILES).err().is_some());
        assert!(parse("", 1).err().is_some());
        assert!(parse("Couldn't find file: x.hs", 1).err().is_some());
        assert!(
            parse_hlint(&[0xff, 0xfe], b"", Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(matches!(SYNTAX.get(..60), Some(cut) if parse(cut, 1).is_err()));
        assert!(
            parse_hlint(SYNTAX.as_bytes(), b"", Some(1i32), &["/s/other.hs"])
                .err()
                .is_some()
        );
        assert!(
            parse(&SYNTAX.replace("\"startLine\":3", "\"startLine\":0"), 1)
                .err()
                .is_some()
        );
        assert!(
            parse(
                &SYNTAX.replace("\"startColumn\":11", "\"startColumn\":0"),
                1
            )
            .err()
            .is_some()
        );
    }

    #[test]
    fn hlint_names_the_missing_library_and_the_override() {
        let err = parse_hlint(
            b"",
            b"hlint: error while loading shared libraries: libgmp.so.10: cannot open",
            Some(127i32),
            &FILES,
        )
        .expect_err("loader failure");
        let text = err.to_string();
        assert!(text.contains("libgmp.so.10"), "{text}");
        assert!(text.contains("--@rules_dx//config:tool_hlint"), "{text}");
    }

    #[test]
    fn hlint_accepts_either_separator_on_every_os() {
        let files = ["C:\\s\\haskell\\B.hs"];
        let report = SYNTAX.replace("/s/haskell/B.hs", "C:/s/haskell/B.hs");
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            assert!(
                parse_hlint_for(report.as_bytes(), b"", Some(1), &files, os)
                    .ok()
                    .is_some(),
                "{os:?}"
            );
        }
    }
}
