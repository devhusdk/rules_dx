use serde::Deserialize;

use super::common::{
    FileFinding, ParseError, as_text, code_name, extend_last, finding, known_native, unformatted_at,
};
use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

const TOOL: &str = "opa";
const FMT_FAILED: &str = "failed to format Rego source file: ";

#[derive(Debug, Deserialize)]
struct Report {
    #[serde(default)]
    errors: Vec<Problem>,
}

#[derive(Debug, Deserialize)]
struct Problem {
    code: String,
    location: Option<Location>,
    message: String,
}

#[derive(Debug, Deserialize)]
struct Location {
    col: u64,
    file: String,
    row: u64,
}

#[inline]
pub fn parse_opa_fmt(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    input: &[u8],
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    let errors = as_text(TOOL, stderr)?;
    if code == Some(0i32) {
        if !errors.trim().is_empty() {
            return Err(ParseError::shape(TOOL, "exit 0 with stderr output"));
        }
        if stdout.is_empty() && !input.is_empty() {
            return Err(ParseError::shape(TOOL, "empty output for a non-empty file"));
        }
        if stdout == input {
            return Ok(Vec::new());
        }
        let line = stdout
            .split(|byte| *byte == b'\n')
            .zip(input.split(|byte| *byte == b'\n'))
            .position(|(formatted, original)| formatted != original)
            .map_or_else(
                || {
                    stdout
                        .split(|byte| *byte == b'\n')
                        .count()
                        .min(input.split(|byte| *byte == b'\n').count())
                },
                |index| index + 1,
            );
        return Ok(vec![unformatted_at(
            TOOL,
            file,
            line as u64,
            1,
            ColumnEncoding::Scalars,
        )]);
    }
    if code.is_none() {
        return Err(ParseError::shape(TOOL, "killed by a signal"));
    }
    let mut findings = Vec::new();
    for line in errors.lines().filter(|line| !line.starts_with('\t')) {
        let error = line.strip_prefix(FMT_FAILED).map_or(line, |rest| {
            rest.split_once(" occurred:")
                .map_or(rest, |(_, first)| first.trim_start())
        });
        if let Some(found) = fmt_error(error, file) {
            findings.push(found);
        } else {
            extend_last(TOOL, &mut findings, error)?;
        }
    }
    if findings.is_empty() {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {} without a located error", code_name(code)),
        ));
    }
    Ok(findings)
}

fn fmt_error(error: &str, file: &str) -> Option<FileFinding> {
    let (row, detail) = error
        .strip_prefix(file)?
        .strip_prefix(':')?
        .split_once(": ")?;
    let (rule, message) = detail.split_once(": ")?;
    let line = row.parse::<u64>().ok()?.max(1);
    Some(finding(
        TOOL,
        file,
        rule.to_owned(),
        message.to_owned(),
        ToolSeverity::Error,
        TextPosition { line, column: 1 },
        ColumnEncoding::Scalars,
    ))
}

#[inline]
pub fn parse_opa_check(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let out = as_text(TOOL, stdout)?;
    let err = as_text(TOOL, stderr)?;
    if !out.trim().is_empty() {
        return Err(ParseError::shape(TOOL, "unexpected stdout output"));
    }
    match code {
        Some(0) => {
            if err.trim().is_empty() {
                Ok(Vec::new())
            } else {
                Err(ParseError::shape(TOOL, "exit 0 with stderr output"))
            }
        }
        Some(1) => {
            let report: Report = serde_json::from_str(err).map_err(|source| ParseError::Json {
                detail: source.to_string(),
                tool: TOOL,
            })?;
            if report.errors.is_empty() {
                return Err(ParseError::shape(TOOL, "exit 1 without errors"));
            }
            let mut findings = Vec::with_capacity(report.errors.len());
            for problem in report.errors {
                let Some(location) = problem.location else {
                    return Err(ParseError::shape(
                        TOOL,
                        format!("{} without a location: {}", problem.code, problem.message),
                    ));
                };
                let file = known_native(TOOL, files, &location.file)?;
                findings.push(finding(
                    TOOL,
                    file,
                    problem.code,
                    problem.message,
                    ToolSeverity::Error,
                    TextPosition {
                        line: location.row.max(1),
                        column: location.col.max(1),
                    },
                    ColumnEncoding::Scalars,
                ));
            }
            Ok(findings)
        }
        _ => Err(ParseError::shape(
            TOOL,
            format!("unexpected exit {}", code_name(code)),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 2] = ["/s/a.rego", "/s/b.rego"];
    const BROKEN: &str = r#"{"errors":[{"message":"undefined function data.lib.nope","code":"rego_type_error","location":{"file":"/s/b.rego","row":3,"col":6}}]}"#;

    #[test]
    fn fmt_clean_and_dirty() {
        let clean = b"package a\n\nx := 1\n";
        let actual = parse_opa_fmt(clean, b"", Some(0i32), clean, "/s/a.rego").expect("ok");
        assert!(actual.is_empty(), "{actual:?}");
        let dirty = b"package a\n\nx :=   1\n";
        let found = parse_opa_fmt(clean, b"", Some(0i32), dirty, "/s/a.rego").expect("ok");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.start.line, 3);
        assert_eq!(found[0].finding.message, "file is not formatted");
    }

    #[test]
    fn fmt_crlf_input_is_reported() {
        let found = parse_opa_fmt(
            b"package a\n",
            b"",
            Some(0i32),
            b"package a\r\n",
            "/s/a.rego",
        )
        .expect("ok");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.start.line, 1);
    }

    #[test]
    fn fmt_parse_error_is_a_finding() {
        let stderr = b"failed to format Rego source file: 2 errors occurred:\n/s/a.rego:2: rego_parse_error: unexpected assign token\n\tv := := 1\n\t     ^\n";
        let found = parse_opa_fmt(
            b"",
            stderr,
            Some(2i32),
            b"package x\nv := := 1\n",
            "/s/a.rego",
        )
        .expect("ok");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.rule_id, "rego_parse_error");
        assert_eq!(found[0].finding.start.line, 2);
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn fmt_reports_a_single_error_that_follows_the_lead() {
        let found = parse_opa_fmt(
            b"",
            b"failed to format Rego source file: 1 error occurred: /s/a.rego:2: rego_parse_error: package expected\n",
            Some(2i32),
            b"# c\nallow = true\n",
            "/s/a.rego",
        )
        .expect("ok");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.start.line, 2);
        assert_eq!(found[0].finding.message, "package expected");
    }

    #[test]
    fn fmt_loses_no_error() {
        for (stderr, want) in [
            (
                "failed to format Rego source file: 2 errors occurred:\n/s/a.rego:4: rego_compile_error: import must not shadow import data.x\n/s/a.rego:6: rego_parse_error: `if` keyword is required before rule body\n",
                Some(vec![
                    (
                        4,
                        "rego_compile_error",
                        "import must not shadow import data.x",
                    ),
                    (
                        6,
                        "rego_parse_error",
                        "`if` keyword is required before rule body",
                    ),
                ]),
            ),
            (
                "failed to format Rego source file: 1 error occurred: /s/a.rego:3: rego_parse_error: first\nsecond\n",
                Some(vec![(3, "rego_parse_error", "first second")]),
            ),
            (
                "failed to format Rego source file: 1 error occurred: 0:0: rego_format_error: negative indentation level\n",
                None,
            ),
            (
                "/s/a.rego was successfully formatted, but the result is invalid: 1 error occurred: formatted:2: rego_parse_error: x\n",
                None,
            ),
        ] {
            let found = parse_opa_fmt(
                b"",
                stderr.as_bytes(),
                Some(2i32),
                b"package a\n",
                "/s/a.rego",
            )
            .ok();
            let seen = found.as_ref().map(|all| {
                all.iter()
                    .map(|entry| {
                        (
                            entry.finding.start.line,
                            entry.finding.rule_id.as_str(),
                            entry.finding.message.as_str(),
                        )
                    })
                    .collect::<Vec<_>>()
            });
            assert_eq!(seen, want, "{stderr}");
        }
    }

    #[test]
    fn an_empty_module_is_shown_on_the_first_line() {
        let fmt = parse_opa_fmt(
            b"",
            b"failed to format Rego source file: /s/a.rego:0: rego_parse_error: empty module\n",
            Some(2i32),
            b"# c\n",
            "/s/a.rego",
        );
        let check = parse_opa_check(
            b"",
            br#"{"errors":[{"message":"empty module","code":"rego_parse_error","location":{"file":"/s/a.rego","row":0,"col":0}}]}"#,
            Some(1i32),
            &FILES,
        );
        for (command, result) in [("fmt", fmt), ("check", check)] {
            let found = result.unwrap_or_else(|err| panic!("{command}: {err}"));
            assert_eq!(found.len(), 1, "{command}");
            assert_eq!(found[0].finding.message, "empty module", "{command}");
            assert_eq!(
                found[0].finding.start,
                TextPosition { line: 1, column: 1 },
                "{command}"
            );
        }
    }

    #[test]
    fn fmt_anything_else_is_an_error() {
        let src = b"package a\n";
        assert!(
            parse_opa_fmt(b"", b"", Some(0i32), src, "/s/a.rego")
                .err()
                .is_some()
        );
        assert!(
            parse_opa_fmt(src, b"noise\n", Some(0i32), src, "/s/a.rego")
                .err()
                .is_some()
        );
        assert!(
            parse_opa_fmt(b"", b"boom\n", Some(2i32), src, "/s/a.rego")
                .err()
                .is_some()
        );
        assert!(
            parse_opa_fmt(b"", b"", Some(1i32), src, "/s/a.rego")
                .err()
                .is_some()
        );
        assert!(
            parse_opa_fmt(b"", b"", None, src, "/s/a.rego")
                .err()
                .is_some()
        );
        let other = b"/s/b.rego:2: rego_parse_error: x\n";
        assert!(
            parse_opa_fmt(b"", other, Some(2i32), src, "/s/a.rego")
                .err()
                .is_some()
        );
        assert!(
            parse_opa_fmt(&[0xff], b"", Some(0i32), src, "/s/a.rego")
                .ok()
                .is_some()
        );
        assert!(
            parse_opa_fmt(b"", &[0xff], Some(2i32), src, "/s/a.rego")
                .err()
                .is_some()
        );
    }

    #[test]
    fn check_clean_run_has_no_findings() {
        let actual = parse_opa_check(b"", b"", Some(0i32), &FILES).expect("ok");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn check_reports_errors_from_stderr() {
        let found = parse_opa_check(b"", BROKEN.as_bytes(), Some(1i32), &FILES).expect("ok");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "/s/b.rego");
        assert_eq!(found[0].finding.rule_id, "rego_type_error");
        assert_eq!(found[0].finding.start.line, 3);
        assert_eq!(found[0].finding.start.column, 6);
        assert_eq!(found[0].finding.encoding, ColumnEncoding::Scalars);
    }

    #[test]
    fn check_anything_else_is_an_error() {
        assert!(
            parse_opa_check(b"", b"noise\n", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_opa_check(BROKEN.as_bytes(), b"", Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_opa_check(BROKEN.as_bytes(), BROKEN.as_bytes(), Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_opa_check(b"", b"", Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_opa_check(b"", b"not json\n", Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_opa_check(b"", br#"{"errors":[]}"#, Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_opa_check(b"", BROKEN.as_bytes(), Some(2i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_opa_check(b"", BROKEN.as_bytes(), None, &FILES)
                .err()
                .is_some()
        );
        let stranger = BROKEN.replace("/s/b.rego", "/s/other.rego");
        assert!(
            parse_opa_check(b"", stranger.as_bytes(), Some(1i32), &FILES)
                .err()
                .is_some()
        );
        let unlocated = r#"{"errors":[{"message":"m","code":"rego_compile_error"}]}"#;
        assert!(
            parse_opa_check(b"", unlocated.as_bytes(), Some(1i32), &FILES)
                .err()
                .is_some()
        );
    }
}
