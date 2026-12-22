use std::collections::BTreeMap;

use serde::Deserialize;

use super::common::{FileFinding, ParseError, finding, known, require_findings, unplaced};
use crate::{ColumnEncoding, TextPosition, ToolSeverity};

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Analyzer {
    Diagnostics(Vec<Diagnostic>),
    Failure { error: String },
}

#[derive(Debug, Deserialize)]
struct Diagnostic {
    message: String,
    posn: String,
}

type Report = BTreeMap<String, BTreeMap<String, Analyzer>>;

fn split_posn(posn: &str) -> (&str, TextPosition) {
    fn numbered(text: &str) -> Option<(&str, u64)> {
        let (rest, number) = text.rsplit_once(':')?;
        Some((rest, number.parse().ok()?))
    }
    let Some((rest, last)) = numbered(posn) else {
        return (posn, TextPosition::FILE);
    };
    let (file, line, column) =
        numbered(rest).map_or((rest, last, 0), |(file, line)| (file, line, last));
    (file, TextPosition { column, line })
}

#[inline]
pub fn parse_go_analysis(
    tool: &'static str,
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_report(tool, stdout, code, files, ToolSeverity::Warning)
}

#[inline]
pub fn parse_gotype(
    tool: &'static str,
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_report(tool, stdout, code, files, ToolSeverity::Error)
}

fn parse_report(
    tool: &'static str,
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    severity: ToolSeverity,
) -> Result<Vec<FileFinding>, ParseError> {
    let mut findings = Vec::new();
    let stream = serde_json::Deserializer::from_slice(stdout).into_iter::<Report>();
    for report in stream {
        let parsed = report.map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool,
        })?;
        for (package, analyzers) in parsed {
            for (analyzer, result) in analyzers {
                let diagnostics = match result {
                    Analyzer::Failure { error } => {
                        return Err(ParseError::shape(
                            tool,
                            format!("{package}: analyzer {analyzer} failed: {error}"),
                        ));
                    }
                    Analyzer::Diagnostics(diagnostics) => diagnostics,
                };
                for diagnostic in diagnostics {
                    let (path, start) = split_posn(&diagnostic.posn);
                    findings.push(if matches!(path, "" | "-") {
                        unplaced(tool, files, analyzer.clone(), diagnostic.message, severity)?
                    } else {
                        finding(
                            tool,
                            known(tool, files, path)?,
                            analyzer.clone(),
                            diagnostic.message,
                            severity,
                            start,
                            ColumnEncoding::Utf8,
                        )
                    });
                }
            }
        }
    }
    require_findings(tool, &findings, code)?;
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: &str =
        r#"{"p":{"printf":[{"posn":"go/a.go:7:2","message":"bad verb"}],"unusedresult":[]}}"#;

    const TYPED: &str = r#"{"p":{"typecheck":[{"posn":"go/a.go:4:9","message":"undefined: x"}],"syntax":[{"posn":"go/a.go:9:1","message":"unexpected }"}]}}"#;

    #[test]
    fn reports_analyzer_diagnostics() {
        let findings =
            parse_go_analysis("govet", DIRTY.as_bytes(), Some(0i32), &["go/a.go"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "go/a.go");
        assert_eq!(findings[0].finding.rule_id, "printf");
        assert_eq!(findings[0].finding.tool_id, "govet");
        assert_eq!(findings[0].finding.start.line, 7);
    }

    #[test]
    fn govet_reports_compiler_type_errors_as_findings() {
        let out = br#"{"p":{"typecheck":[{"posn":"go/a.go:3:13","message":"cannot use \"s\" (untyped string constant) as int value in variable declaration"}]}}"#;
        let findings = parse_go_analysis("govet", out, Some(0i32), &["go/a.go"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "go/a.go");
        assert_eq!(findings[0].finding.rule_id, "typecheck");
        assert_eq!(findings[0].finding.start.line, 3);
        assert!(findings[0].finding.message.starts_with("cannot use"));
    }

    #[test]
    fn clean_and_empty_are_clean_only_on_zero() {
        let actual = parse_go_analysis("govet", b"", Some(0i32), &[]).unwrap();
        assert!(actual.is_empty(), "{actual:?}");
        let nested = parse_go_analysis("govet", br#"{"p":{}}"#, Some(0i32), &[]).unwrap();
        assert!(nested.is_empty(), "{nested:?}");
        assert!(
            parse_go_analysis("govet", b"", Some(1i32), &[])
                .err()
                .is_some()
        );
        assert!(parse_go_analysis("govet", b"", None, &[]).err().is_some());
    }

    #[test]
    fn analyzer_error_is_never_clean() {
        let out = br#"{"p":{"printf":{"error":"typecheck failed"}}}"#;
        assert!(
            parse_go_analysis("govet", out, Some(0i32), &[])
                .err()
                .is_some()
        );
    }

    #[test]
    fn reads_every_form_of_a_go_position() {
        for (posn, file, line, column) in [
            ("go/b.go:7:2", "go/b.go", 7, 2),
            ("go/b.go:7", "go/b.go", 7, 0),
            ("go/b.go", "go/b.go", 0, 0),
            ("-", "go/a.go", 0, 0),
            ("", "go/a.go", 0, 0),
        ] {
            let out = format!(r#"{{"p":{{"x":[{{"posn":"{posn}","message":"m"}}]}}}}"#);
            let files = ["go/a.go", "go/b.go"];
            let findings =
                parse_go_analysis("govet", out.as_bytes(), Some(0i32), &files).expect(posn);
            assert_eq!(findings[0].file, file, "{posn}");
            assert_eq!(
                findings[0].finding.start,
                TextPosition { column, line },
                "{posn}"
            );
        }
    }

    #[test]
    fn rejects_unknown_files_and_bad_json() {
        assert!(
            parse_go_analysis("govet", DIRTY.as_bytes(), Some(0i32), &["other.go"])
                .err()
                .is_some()
        );
        assert!(
            parse_go_analysis("govet", b"{", Some(0i32), &[])
                .err()
                .is_some()
        );
        assert!(
            parse_go_analysis("govet", &[0xff], Some(0i32), &[])
                .err()
                .is_some()
        );
    }

    #[test]
    fn reads_drive_rooted_paths() {
        let out = br#"{"p":{"errcheck":[{"posn":"C:\\tmp\\a.go:3:1","message":"m"}]}}"#;
        let findings =
            parse_go_analysis("errcheck", out, Some(0i32), &["C:\\tmp\\a.go"]).expect("parsed");
        assert_eq!(findings[0].finding.start.column, 1);
    }

    #[test]
    fn gotype_reports_errors_with_stable_rule_ids() {
        let findings =
            parse_gotype("gotype", TYPED.as_bytes(), Some(0i32), &["go/a.go"]).expect("parsed");
        let ids: Vec<_> = findings
            .iter()
            .map(|entry| entry.finding.rule_id.as_str())
            .collect();
        assert_eq!(ids, ["syntax", "typecheck"]);
        assert!(
            findings
                .iter()
                .all(|entry| matches!(entry.finding.severity, ToolSeverity::Error))
        );
    }

    #[test]
    fn gotype_clean_and_context_failures() {
        let actual = parse_gotype("gotype", br#"{"p":{}}"#, Some(0i32), &[]).unwrap();
        assert!(actual.is_empty(), "{actual:?}");
        assert!(parse_gotype("gotype", b"", Some(1i32), &[]).err().is_some());
        let err = br#"{"p":{"typecheck":{"error":"missing export data"}}}"#;
        assert!(parse_gotype("gotype", err, Some(0i32), &[]).err().is_some());
        let drive = br#"{"p":{"typecheck":[{"posn":"C:\\t\\a.go:3:1","message":"m"}]}}"#;
        assert_eq!(
            parse_gotype("gotype", drive, Some(0i32), &["C:\\t\\a.go"])
                .unwrap()
                .len(),
            1
        );
    }
}
