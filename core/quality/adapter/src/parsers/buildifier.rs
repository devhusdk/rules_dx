use serde::Deserialize;

use super::common::{FileFinding, ParseError, excerpt, finding, known, unformatted_file};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

#[derive(Debug, Deserialize)]
struct BuildifierReport {
    files: Vec<BuildifierFile>,
}

#[derive(Debug, Deserialize)]
struct BuildifierFile {
    filename: String,
    formatted: bool,
    valid: bool,
    warnings: Vec<BuildifierWarning>,
}

#[derive(Debug, Deserialize)]
struct BuildifierWarning {
    category: String,
    end: BuildifierPosition,
    message: String,
    start: BuildifierPosition,
}

#[derive(Debug, Deserialize)]
struct BuildifierPosition {
    column: u64,
    line: u64,
}

#[inline]
pub fn parse_buildifier(
    stdout: &[u8],
    stderr: &[u8],
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "buildifier";
    let text = core::str::from_utf8(stdout).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    let report: BuildifierReport = serde_json::from_str(text).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    let stderr_text = String::from_utf8_lossy(stderr);
    let mut findings = Vec::new();
    let mut reported = Vec::with_capacity(report.files.len());
    for file in &report.files {
        let checked = known(TOOL, files, &file.filename)?;
        reported.push(checked);
        if !file.valid {
            let (start, message) = buildifier_syntax(&stderr_text, &file.filename);
            findings.push(finding(
                TOOL,
                checked,
                String::new(),
                message,
                ToolSeverity::Error,
                start,
                ColumnEncoding::Scalars,
            ));
            continue;
        }
        if !file.formatted {
            findings.push(unformatted_file(TOOL, checked));
        }
        for warning in &file.warnings {
            findings.push(FileFinding {
                file: checked.to_owned(),
                finding: Finding {
                    tool_id: TOOL.to_owned(),
                    rule_id: warning.category.clone(),
                    message: warning.message.clone(),
                    severity: ToolSeverity::Warning,
                    start: TextPosition {
                        line: warning.start.line,
                        column: warning.start.column,
                    },
                    end: Some(TextPosition {
                        line: warning.end.line,
                        column: warning.end.column,
                    }),
                    suggestions: Vec::new(),
                    encoding: ColumnEncoding::Scalars,
                    related: Vec::new(),
                },
            });
        }
    }
    if let Some(missing) = files.iter().find(|file| !reported.contains(file)) {
        return Err(ParseError::shape(
            TOOL,
            format!("no result for {missing}: {}", excerpt(&stderr_text)),
        ));
    }
    Ok(findings)
}

fn buildifier_syntax(stderr: &str, filename: &str) -> (TextPosition, String) {
    let prefix = format!("{filename}:");
    for line in stderr.lines() {
        if let Some(rest) = line.strip_prefix(&prefix) {
            let mut parts = rest.splitn(3, ':');
            if let (Some(line_text), Some(column_text), Some(message)) =
                (parts.next(), parts.next(), parts.next())
                && let (Ok(row), Ok(column)) =
                    (line_text.parse::<u64>(), column_text.parse::<u64>())
            {
                let trimmed = message.trim();
                let text = if trimmed.is_empty() {
                    "syntax error".to_owned()
                } else {
                    trimmed.to_owned()
                };
                return (TextPosition { column, line: row }, text);
            }
        }
    }
    (
        TextPosition::FILE,
        format!("syntax error: {}", excerpt(stderr)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Place;

    const BUILDIFIER_DIRTY: &str = r#"{"success":false,"files":[{"filename":"/s/dirty.bzl","formatted":false,"valid":true,"warnings":[{"start":{"line":1,"column":1},"end":{"line":1,"column":2},"category":"module-docstring","actionable":true,"autoFixable":false,"message":"The file has no module docstring.","url":"https://example.com"}]}]}"#;

    const BUILDIFIER_CLEAN: &str = r#"{"success":true,"files":[{"filename":"/s/clean.bzl","formatted":true,"valid":true,"warnings":[]}]}"#;

    const BUILDIFIER_BROKEN: &str = r#"{"success":false,"files":[{"filename":"/s/broken.bzl","formatted":false,"valid":false,"warnings":[]}]}"#;

    #[test]
    fn buildifier_reports_format_and_warnings() {
        let findings =
            parse_buildifier(BUILDIFIER_DIRTY.as_bytes(), b"", &["/s/dirty.bzl"]).expect("parsed");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, "/s/dirty.bzl");
        assert_eq!(findings[0].finding.rule_id, "");
        assert_eq!(findings[0].finding.message, "file is not formatted");
        assert_eq!(findings[0].finding.place(), Place::File);
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(findings[1].finding.rule_id, "module-docstring");
        assert_eq!(
            (findings[1].finding.start, findings[1].finding.end),
            (
                TextPosition { line: 1, column: 1 },
                Some(TextPosition { line: 1, column: 2 })
            )
        );
        let actual =
            parse_buildifier(BUILDIFIER_CLEAN.as_bytes(), b"", &["/s/clean.bzl"]).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn buildifier_positions_syntax_errors_from_stderr() {
        let findings = parse_buildifier(
            BUILDIFIER_BROKEN.as_bytes(),
            b"/s/broken.bzl:3:1: syntax error",
            &["/s/broken.bzl"],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(
            (findings[0].finding.start, findings[0].finding.end),
            (TextPosition { line: 3, column: 1 }, None)
        );
        assert_eq!(findings[0].finding.message, "syntax error");
        assert!(
            parse_buildifier(b"not json", b"crash", &["/s/broken.bzl"])
                .err()
                .is_some()
        );
        assert!(
            parse_buildifier(BUILDIFIER_CLEAN.as_bytes(), b"", &["/s/other.bzl"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn buildifier_fails_on_a_file_it_left_out_of_the_report() {
        let stderr = b"buildifier: open /s/gone.bzl: no such file or directory\n";
        let err = parse_buildifier(
            BUILDIFIER_CLEAN.as_bytes(),
            stderr,
            &["/s/clean.bzl", "/s/gone.bzl"],
        )
        .expect_err("one file has no result")
        .to_string();
        assert!(
            err.contains("no result for /s/gone.bzl") && err.contains("no such file or directory"),
            "{err}"
        );
    }

    #[test]
    fn buildifier_rejects_bytes_and_positions_outside_the_grammar() {
        assert!(
            parse_buildifier(b"\xff\xfe", b"", &["/s/x.bzl"])
                .err()
                .is_some()
        );
        let broken = r#"{"success":false,"files":[{"filename":"/s/broken.bzl","formatted":false,"valid":false,"warnings":[]}]}"#;
        for (stderr, message) in [
            (
                "noise without prefix\n/s/broken.bzl:0:5: bad line\n",
                "bad line",
            ),
            (
                "/s/broken.bzl:a:b: bad numbers\n/s/broken.bzl:nocolons",
                "bad numbers",
            ),
        ] {
            let found = parse_buildifier(broken.as_bytes(), stderr.as_bytes(), &["/s/broken.bzl"])
                .expect("parsed");
            assert_eq!(found.len(), 1, "{stderr}");
            assert_eq!(found[0].finding.place(), Place::File, "{stderr}");
            assert!(found[0].finding.message.contains(message), "{found:?}");
        }
        let empty = parse_buildifier(broken.as_bytes(), b"/s/broken.bzl:3:1:", &["/s/broken.bzl"])
            .expect("parsed");
        assert_eq!(empty[0].finding.message, "syntax error");
        assert_eq!(empty[0].finding.start, TextPosition { line: 3, column: 1 });
    }
}
