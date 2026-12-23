use crate::{ColumnEncoding, TextPosition};
use std::path::Path;

use serde::Deserialize;

use super::common::{FileFinding, ParseError, code_name, finding, known, unformatted_file};
use crate::ToolSeverity;

const UNPARSED: &str = " could not be parsed by Fantomas";

#[derive(Debug, Deserialize)]
struct FantomasReport {
    #[serde(default)]
    error: Option<String>,
    files: Vec<FantomasFile>,
}

#[derive(Debug, Deserialize)]
struct FantomasFile {
    #[serde(default)]
    diagnostics: Vec<FantomasDiagnostic>,
    #[serde(default)]
    message: String,
    path: String,
    status: String,
}

#[derive(Debug, Deserialize)]
struct FantomasDiagnostic {
    code: String,
    message: String,
    #[serde(default)]
    range: Option<FantomasRange>,
    severity: String,
}

#[derive(Debug, Deserialize)]
struct FantomasRange {
    #[serde(rename = "startColumn")]
    start_column: u64,
    #[serde(rename = "startLine")]
    start_line: u64,
}

impl FantomasDiagnostic {
    fn severity(&self) -> Result<ToolSeverity, ParseError> {
        match self.severity.as_str() {
            "error" => Ok(ToolSeverity::Error),
            "warning" => Ok(ToolSeverity::Warning),
            "info" => Ok(ToolSeverity::Info),
            other => Err(ParseError::shape(
                "fantomas",
                format!("unknown severity: {other}"),
            )),
        }
    }
}

fn file_findings(
    entry: &FantomasFile,
    files: &[&str],
    root: &Path,
    findings: &mut Vec<FileFinding>,
    failed: &mut bool,
) -> Result<(), ParseError> {
    const TOOL: &str = "fantomas";
    let named = entry.path.strip_prefix("./").unwrap_or(&entry.path);
    let relative = Path::new(named)
        .strip_prefix(root)
        .map_or_else(|_| named.to_owned(), dx_path_core::posix);
    let normalized = relative.as_str();
    match entry.status.as_str() {
        "unchanged" | "formatted" => {
            let _: &str = known(TOOL, files, normalized)?;
        }
        "needs-formatting" => {
            let checked = known(TOOL, files, normalized)?;
            findings.push(unformatted_file(TOOL, checked));
        }
        "error" => {
            let checked = known(TOOL, files, normalized)?;
            *failed = true;
            if entry.diagnostics.is_empty() {
                findings.push(finding(
                    TOOL,
                    checked,
                    "syntax".to_owned(),
                    entry.message.clone(),
                    ToolSeverity::Error,
                    TextPosition::FILE,
                    ColumnEncoding::Utf16,
                ));
            }
            let about_the_file = entry.message.ends_with(UNPARSED);
            for diagnostic in &entry.diagnostics {
                let (message, start) = if about_the_file {
                    let start = diagnostic
                        .range
                        .as_ref()
                        .map_or(TextPosition::FILE, |range| TextPosition {
                            line: range.start_line,
                            column: range.start_column,
                        });
                    (diagnostic.message.clone(), start)
                } else {
                    let message = format!("{}: {}", entry.message, diagnostic.message);
                    (message, TextPosition::FILE)
                };
                findings.push(finding(
                    TOOL,
                    checked,
                    diagnostic.code.clone(),
                    message,
                    diagnostic.severity()?,
                    start,
                    ColumnEncoding::Utf16,
                ));
            }
        }
        other => {
            return Err(ParseError::Shape {
                detail: format!("unknown file status: {other}"),
                tool: TOOL,
            });
        }
    }
    Ok(())
}

fn check_exit(code: Option<i32>, failed: bool, no_findings: bool) -> Result<(), ParseError> {
    const TOOL: &str = "fantomas";
    if failed {
        if code != Some(1i32) {
            return Err(ParseError::Shape {
                detail: format!("unparsable files with exit {} (want 1)", code_name(code)),
                tool: TOOL,
            });
        }
    } else if no_findings {
        if code != Some(0i32) {
            return Err(ParseError::Shape {
                detail: format!("exit {} with no needs-formatting files", code_name(code)),
                tool: TOOL,
            });
        }
    } else if code != Some(99i32) {
        return Err(ParseError::Shape {
            detail: format!(
                "needs-formatting files with exit {} (want 99)",
                code_name(code)
            ),
            tool: TOOL,
        });
    }
    Ok(())
}

#[inline]
pub fn parse_fantomas(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    root: &Path,
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "fantomas";
    let text = core::str::from_utf8(stdout).map_err(|err| ParseError::Shape {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    if text.trim().is_empty() {
        return Err(ParseError::Shape {
            detail: format!("exit {} with empty output", code_name(code)),
            tool: TOOL,
        });
    }
    let report: FantomasReport = serde_json::from_str(text).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    if let Some(ref error) = report.error {
        return Err(ParseError::Incomplete {
            detail: error.clone(),
            tool: TOOL,
        });
    }
    let mut findings = Vec::new();
    let mut failed = false;
    for entry in &report.files {
        file_findings(entry, files, root, &mut findings, &mut failed)?;
    }
    check_exit(code, failed, findings.is_empty())?;
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "src/Sample.fs";
    const UNREADABLE: &str = "src/Sample.fs could not be parsed by Fantomas";
    const THROWN_AWAY: &str = "Fantomas formatted this file and then found that its own output did not pass validation, so the output was thrown away and your file is unchanged.";

    fn run(stdout: &str, code: i32) -> Result<Vec<FileFinding>, ParseError> {
        parse_fantomas(
            stdout.as_bytes(),
            Some(code),
            &[FILE],
            Path::new("/scratch"),
        )
    }

    fn report(files: &str) -> String {
        format!(
            r#"{{"command": "check", "workingDirectory": "/scratch", "exitCode": 0, "error": null, "files": [{files}]}}"#
        )
    }

    fn listed(path: &str, status: &str) -> String {
        report(&format!(r#"{{"path": "{path}", "status": "{status}"}}"#))
    }

    fn failed(message: &str, diagnostics: &str) -> String {
        report(&format!(
            r#"{{"path": "{FILE}", "status": "error", "message": "{message}", "diagnostics": [{diagnostics}]}}"#
        ))
    }

    fn diagnostic(severity: &str, range: &str) -> String {
        format!(
            r#"{{"severity": "{severity}", "code": "FS0010", "message": "Unexpected symbol"{range}}}"#
        )
    }

    const RANGE: &str =
        r#", "range": {"startLine": 2, "startColumn": 9, "endLine": 2, "endColumn": 10}"#;

    #[test]
    fn fantomas_reports_an_unformatted_file_by_its_checked_path() {
        for path in [FILE, "./src/Sample.fs", "/scratch/src/Sample.fs"] {
            let found = run(&listed(path, "needs-formatting"), 99i32).expect("parsed");
            assert_eq!(found, [unformatted_file("fantomas", FILE)], "{path}");
        }
        for status in ["unchanged", "formatted"] {
            let found = run(&listed(FILE, status), 0i32).expect("parsed");
            assert!(found.is_empty(), "{status}: {found:?}");
        }
    }

    #[test]
    fn fantomas_places_a_failure_only_where_it_is_in_the_file() {
        let place = TextPosition { line: 2, column: 9 };
        let discarded = format!("{THROWN_AWAY}: Unexpected symbol");
        for (name, stdout, rule, message, severity, start) in [
            (
                "error",
                failed(UNREADABLE, &diagnostic("error", RANGE)),
                "FS0010",
                "Unexpected symbol",
                ToolSeverity::Error,
                place,
            ),
            (
                "warning",
                failed(UNREADABLE, &diagnostic("warning", RANGE)),
                "FS0010",
                "Unexpected symbol",
                ToolSeverity::Warning,
                place,
            ),
            (
                "info",
                failed(UNREADABLE, &diagnostic("info", RANGE)),
                "FS0010",
                "Unexpected symbol",
                ToolSeverity::Info,
                place,
            ),
            (
                "no range",
                failed(UNREADABLE, &diagnostic("error", "")),
                "FS0010",
                "Unexpected symbol",
                ToolSeverity::Error,
                TextPosition::FILE,
            ),
            (
                "position in discarded output",
                failed(THROWN_AWAY, &diagnostic("error", RANGE)),
                "FS0010",
                discarded.as_str(),
                ToolSeverity::Error,
                TextPosition::FILE,
            ),
            (
                "no diagnostics",
                failed("Access to the path is denied.", ""),
                "syntax",
                "Access to the path is denied.",
                ToolSeverity::Error,
                TextPosition::FILE,
            ),
        ] {
            let found = run(&stdout, 1i32).expect(name);
            let want = finding(
                "fantomas",
                FILE,
                rule.to_owned(),
                message.to_owned(),
                severity,
                start,
                ColumnEncoding::Utf16,
            );
            assert_eq!(found, [want], "{name}");
        }
    }

    #[test]
    fn fantomas_counts_columns_in_utf16() {
        let text = "module Sample\nlet x = \"\u{1f600}\u{1f600}\" )\n";
        let range =
            r#", "range": {"startLine": 2, "startColumn": 16, "endLine": 2, "endColumn": 17}"#;
        let found = run(&failed(UNREADABLE, &diagnostic("error", range)), 1i32).expect("parsed");
        let starts: Vec<Option<u64>> = found
            .iter()
            .map(|found| {
                crate::place_finding(&found.finding, FILE, text)
                    .expect("placed")
                    .start_byte
            })
            .collect();
        let bracket = text.find(')').and_then(|at| u64::try_from(at).ok());
        assert_eq!(starts, [bracket]);
    }

    #[test]
    fn fantomas_fails_when_the_report_is_missing_or_disagrees_with_the_exit_code() {
        let syntax = failed(UNREADABLE, &diagnostic("error", RANGE));
        let odd_severity = failed(UNREADABLE, &diagnostic("fatal", RANGE));
        let stopped = r#"{"command": "check", "exitCode": 1, "error": "Input path 'x.fs' not found.", "files": []}"#;
        for (name, stdout, code) in [
            ("empty output", String::new(), 0i32),
            ("empty output of a failure", String::new(), 99i32),
            ("no file list", r#"{"error": null}"#.to_owned(), 0i32),
            ("run error", stopped.to_owned(), 1i32),
            ("run error with exit 0", stopped.to_owned(), 0i32),
            ("dirty with exit 0", listed(FILE, "needs-formatting"), 0i32),
            ("dirty with exit 1", listed(FILE, "needs-formatting"), 1i32),
            ("clean with exit 99", listed(FILE, "unchanged"), 99i32),
            ("syntax error with exit 0", syntax.clone(), 0i32),
            ("syntax error with exit 99", syntax, 99i32),
            (
                "unknown file",
                listed("other.fs", "needs-formatting"),
                99i32,
            ),
            ("unknown clean file", listed("other.fs", "unchanged"), 0i32),
            ("unknown status", listed(FILE, "bogus"), 99i32),
            ("unknown severity", odd_severity, 1i32),
        ] {
            assert!(run(&stdout, code).err().is_some(), "{name}");
        }
        assert!(
            parse_fantomas(&[0xff], Some(0i32), &[FILE], Path::new("/scratch"))
                .err()
                .is_some()
        );
    }
}
