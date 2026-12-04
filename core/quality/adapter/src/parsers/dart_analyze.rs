//! Parser for dart analyze output.

use super::common::same_drive_path;
use serde::Deserialize;

use super::common::{FileFinding, ParseError, check_output_size, code_name, finding};
use crate::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "dart";

/// Dart analyze view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DartAnalyzeView {
    /// The Lint.
    Lint,
    /// The Typecheck.
    Typecheck,
}

#[derive(Debug, Deserialize)]
struct Report {
    version: u64,
    diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Deserialize)]
struct Diagnostic {
    code: String,
    severity: String,
    #[serde(rename = "type")]
    kind: String,
    location: Location,
    #[serde(rename = "problemMessage")]
    problem_message: String,
    #[serde(rename = "correctionMessage")]
    correction_message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Location {
    file: String,
    range: Range,
}

#[derive(Debug, Deserialize)]
struct Range {
    start: Position,
}

#[derive(Debug, Deserialize)]
struct Position {
    line: u64,
    column: u64,
}

fn shape(detail: String) -> ParseError {
    ParseError::shape(TOOL, detail)
}

fn is_lint(kind: &str) -> Result<bool, ParseError> {
    match kind {
        "LINT" | "HINT" | "STATIC_WARNING" | "STATIC_TYPE_WARNING" | "TODO" => Ok(true),
        "COMPILE_TIME_ERROR" | "CHECKED_MODE_COMPILE_TIME_ERROR" | "SYNTACTIC_ERROR" => Ok(false),
        _ => Err(shape(format!("unknown diagnostic type: {kind}"))),
    }
}

/// Parses dart analyze.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_dart_analyze(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
    options_path: &str,
    view: DartAnalyzeView,
) -> Result<Vec<FileFinding>, ParseError> {
    check_output_size(TOOL, stdout)?;
    check_output_size(TOOL, stderr)?;
    let report: Report = serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
        tool: TOOL,
        detail: err.to_string(),
    })?;
    if report.version != 1 {
        return Err(shape(format!(
            "unsupported report version {}",
            report.version
        )));
    }
    let mut worst = 0_i32;
    let mut findings = Vec::new();
    for diagnostic in &report.diagnostics {
        let (severity, rank) = match diagnostic.severity.as_str() {
            "ERROR" => (ToolSeverity::Error, 3_i32),
            "WARNING" => (ToolSeverity::Warning, 2_i32),
            "INFO" => (ToolSeverity::Info, 0_i32),
            other => return Err(shape(format!("unknown severity: {other}"))),
        };
        worst = worst.max(rank);
        let lint = is_lint(&diagnostic.kind)?;
        let severity = if diagnostic.kind == "LINT" && severity == ToolSeverity::Info {
            ToolSeverity::Warning
        } else {
            severity
        };
        let message = match diagnostic.correction_message.as_deref() {
            Some(correction) if !correction.is_empty() => {
                format!("{} {correction}", diagnostic.problem_message)
            }
            _ => diagnostic.problem_message.clone(),
        };
        let file = diagnostic.location.file.as_str();
        if file == options_path {
            return Err(shape(format!(
                "analysis_options.yaml is unusable: {}: {message}",
                diagnostic.code
            )));
        }
        let Some(known) = files
            .iter()
            .copied()
            .find(|known| same_drive_path(known, file))
        else {
            return Err(ParseError::UnknownFile {
                tool: TOOL,
                path: file.to_owned(),
            });
        };
        let start = &diagnostic.location.range.start;
        if start.line < 1 || start.column < 1 {
            return Err(shape(format!(
                "bad position {}:{} in {file}",
                start.line, start.column
            )));
        }
        if lint != (view == DartAnalyzeView::Lint) {
            continue;
        }
        findings.push(finding(
            TOOL,
            known,
            diagnostic.code.clone(),
            message,
            severity,
            TextPosition {
                line: start.line,
                column: start.column,
            },
            ColumnEncoding::Utf16,
        ));
    }
    if code != Some(worst) {
        return Err(shape(format!(
            "exit {} with worst severity exit {worst}",
            code_name(code)
        )));
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPTIONS: &str = "/s/analysis_options.yaml";
    const FILES: [&str; 1] = ["/s/lib/a.dart"];

    fn diag(file: &str, kind: &str, severity: &str) -> String {
        format!(
            r#"{{"code":"c","severity":"{severity}","type":"{kind}","location":{{"file":"{file}","range":{{"start":{{"offset":3,"line":2,"column":5}},"end":{{"offset":4,"line":2,"column":6}}}}}},"problemMessage":"bad.","correctionMessage":"Fix it."}}"#
        )
    }

    fn report(diagnostics: &[String]) -> Vec<u8> {
        format!(
            r#"{{"version":1,"diagnostics":[{}]}}"#,
            diagnostics.join(",")
        )
        .into_bytes()
    }

    fn run(
        diagnostics: &[String],
        code: i32,
        view: DartAnalyzeView,
    ) -> Result<Vec<FileFinding>, ParseError> {
        parse_dart_analyze(&report(diagnostics), b"", Some(code), &FILES, OPTIONS, view)
    }

    #[test]
    fn clean_run_has_no_findings() {
        let actual = run(&[], 0, DartAnalyzeView::Lint).unwrap();
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn views_partition_the_same_output() {
        let all = [
            diag(FILES[0], "LINT", "INFO"),
            diag(FILES[0], "HINT", "WARNING"),
            diag(FILES[0], "COMPILE_TIME_ERROR", "ERROR"),
        ];
        let lint = run(&all, 3, DartAnalyzeView::Lint).unwrap();
        let types = run(&all, 3, DartAnalyzeView::Typecheck).unwrap();
        assert_eq!(lint.len(), 2);
        assert_eq!(types.len(), 1);
        assert_eq!(types[0].finding.severity, ToolSeverity::Error);
        assert_eq!(types[0].finding.message, "bad. Fix it.");
        assert_eq!(types[0].finding.start, TextPosition { line: 2, column: 5 });
        assert_eq!(types[0].finding.encoding, ColumnEncoding::Utf16);
    }

    #[test]
    fn lint_infos_are_warnings_and_hints_stay_info() {
        let all = [
            diag(FILES[0], "LINT", "INFO"),
            diag(FILES[0], "HINT", "INFO"),
        ];
        let found = run(&all, 0, DartAnalyzeView::Lint).unwrap();
        assert_eq!(found[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(found[1].finding.severity, ToolSeverity::Info);
    }

    #[test]
    fn options_file_diagnostics_are_a_config_error() {
        let found = [diag(OPTIONS, "COMPILE_TIME_ERROR", "ERROR")];
        let err = run(&found, 3, DartAnalyzeView::Lint).unwrap_err();
        assert!(
            err.to_string()
                .contains("analysis_options.yaml is unusable")
        );
    }

    #[test]
    fn exit_must_match_worst_severity() {
        let warn = [diag(FILES[0], "HINT", "WARNING")];
        assert!(run(&warn, 0, DartAnalyzeView::Lint).err().is_some());
        assert!(run(&warn, 2, DartAnalyzeView::Lint).ok().is_some());
        assert!(run(&[], 64, DartAnalyzeView::Lint).err().is_some());
    }

    #[test]
    fn unknown_input_fails_closed() {
        let unknown_file = [diag("/s/lib/b.dart", "LINT", "INFO")];
        assert!(run(&unknown_file, 0, DartAnalyzeView::Lint).err().is_some());
        let unknown_type = [diag(FILES[0], "NEW", "INFO")];
        assert!(run(&unknown_type, 0, DartAnalyzeView::Lint).err().is_some());
        let unknown_severity = [diag(FILES[0], "LINT", "FATAL")];
        assert!(
            run(&unknown_severity, 0, DartAnalyzeView::Lint)
                .err()
                .is_some()
        );
        assert!(
            parse_dart_analyze(
                b"nope",
                b"",
                Some(0_i32),
                &FILES,
                OPTIONS,
                DartAnalyzeView::Lint
            )
            .err()
            .is_some()
        );
        let bad_version = br#"{"version":2,"diagnostics":[]}"#;
        assert!(
            parse_dart_analyze(
                bad_version,
                b"",
                Some(0_i32),
                &FILES,
                OPTIONS,
                DartAnalyzeView::Lint
            )
            .err()
            .is_some()
        );
    }
}
