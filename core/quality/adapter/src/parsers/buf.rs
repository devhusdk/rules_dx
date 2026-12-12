use dx_path_core::host::Os;
use serde::Deserialize;

use super::common::{FileFinding, ParseError, as_text, code_name, known, rewrite_format};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const FINDINGS_EXIT: i32 = 100;

#[derive(Debug, Deserialize)]
struct BufLintRecord {
    #[serde(default)]
    end_column: Option<u64>,
    #[serde(default)]
    end_line: Option<u64>,
    #[serde(rename = "type")]
    kind: String,
    message: String,
    path: String,
    #[serde(default)]
    start_column: Option<u64>,
    #[serde(default)]
    start_line: Option<u64>,
}

fn posix_directories(kind: &str, message: String) -> String {
    if kind == "PACKAGE_DIRECTORY_MATCH" {
        message.replace("\\\\", "/").replace('\\', "/")
    } else {
        message
    }
}

fn require_findings_exit(code: Option<i32>) -> Result<(), ParseError> {
    if code == Some(FINDINGS_EXIT) {
        return Ok(());
    }
    Err(ParseError::Shape {
        detail: format!(
            "findings with exit {} (want {FINDINGS_EXIT})",
            code_name(code)
        ),
        tool: "buf",
    })
}

fn record_positions(
    record: &BufLintRecord,
    trimmed: &str,
) -> Result<(u64, u64, Option<TextPosition>), ParseError> {
    const TOOL: &str = "buf";
    let (start_line, start_column) = match (record.start_line, record.start_column) {
        (Some(line), Some(column)) => {
            if line == 0 || column == 0 {
                return Err(ParseError::Shape {
                    detail: format!("malformed start: {trimmed}"),
                    tool: TOOL,
                });
            }
            (line, column)
        }
        _ => {
            return Err(ParseError::Shape {
                detail: format!("missing start: {trimmed}"),
                tool: TOOL,
            });
        }
    };
    let end = match (record.end_line, record.end_column) {
        (Some(line), Some(column)) => {
            if line == 0 || column == 0 {
                return Err(ParseError::Shape {
                    detail: format!("malformed end: {trimmed}"),
                    tool: TOOL,
                });
            }
            Some(TextPosition { column, line })
        }
        (None, None) => None,
        _ => {
            return Err(ParseError::Shape {
                detail: format!("partial end: {trimmed}"),
                tool: TOOL,
            });
        }
    };
    Ok((start_line, start_column, end))
}

#[inline]
pub fn parse_buf_lint(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    context: &[(&str, &str)],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_buf_lint_for(stdout, code, files, context, Os::host())
}

fn parse_buf_lint_for(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    context: &[(&str, &str)],
    os: Os,
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "buf";
    let text = core::str::from_utf8(stdout).map_err(|err| ParseError::Shape {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    let mut findings = Vec::new();
    let mut broken = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let record: BufLintRecord =
            serde_json::from_str(trimmed).map_err(|err| ParseError::Json {
                detail: err.to_string(),
                tool: TOOL,
            })?;
        if record.kind.is_empty() || record.message.is_empty() {
            return Err(ParseError::Shape {
                detail: format!("malformed record: {trimmed}"),
                tool: TOOL,
            });
        }
        let (start_line, start_column, end) = record_positions(&record, trimmed)?;
        if !files.contains(&record.path.as_str())
            && let Some(&(_, shown)) = context.iter().find(|entry| entry.0 == record.path)
        {
            broken.push(format!(
                "{shown}:{start_line}:{start_column}: {}",
                record.message
            ));
            continue;
        }
        let checked = known(TOOL, files, &record.path)?;
        let message = if os == Os::Windows {
            posix_directories(&record.kind, record.message)
        } else {
            record.message
        };
        findings.push(FileFinding {
            file: checked.to_owned(),
            finding: Finding {
                tool_id: TOOL.to_owned(),
                rule_id: record.kind,
                message,
                severity: ToolSeverity::Error,
                start: TextPosition {
                    line: start_line,
                    column: start_column,
                },
                end,
                suggestions: Vec::new(),
                encoding: ColumnEncoding::ScalarsTabs { width: 8 },
                related: Vec::new(),
            },
        });
    }
    if !broken.is_empty() {
        require_findings_exit(code)?;
        broken.sort();
        broken.dedup();
        return Err(ParseError::Incomplete {
            detail: format!("imported file does not compile: {}", broken.join("; ")),
            tool: TOOL,
        });
    }
    if findings.is_empty() {
        if code != Some(0i32) {
            return Err(ParseError::Shape {
                detail: format!("exit {} with no findings", code_name(code)),
                tool: TOOL,
            });
        }
    } else {
        require_findings_exit(code)?;
    }
    Ok(findings)
}

#[inline]
pub fn parse_buf_format(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    input: &[u8],
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "buf";
    let _: &str = as_text(TOOL, stdout)?;
    if code != Some(0i32) {
        let stderr_text = String::from_utf8_lossy(stderr);
        let cause = stderr_text.trim();
        let detail = if cause.is_empty() {
            format!("exit {} (want 0)", code_name(code))
        } else {
            format!("exit {} (want 0): {cause}", code_name(code))
        };
        return Err(ParseError::Shape { detail, tool: TOOL });
    }
    rewrite_format(TOOL, stdout, code, input, file, ColumnEncoding::Scalars)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINT: &str = "{\"path\": \"proto/hello.proto\", \"start_line\": 4, \"start_column\": 3, \"end_line\": 4, \"end_column\": 12, \"type\": \"PACKAGE_DIRECTORY_MATCH\", \"message\": \"Files with package foo must be in a directory foo.\"}\n";

    const BROKEN: &str = "{\"path\": \"/s/item/v1/item.proto\", \"start_line\": 5, \"start_column\": 19, \"type\": \"COMPILE\", \"message\": \"syntax error: unexpected '{'\"}\n";

    #[test]
    fn package_directory_match_directories_use_forward_slashes() {
        let expected = r#"Files with package "a.b" must be within a directory "a/b" relative to root but were in directory "c/d"."#;
        let quoted = r#"Files with package "a.b" must be within a directory "a\\b" relative to root but were in directory "c\\d"."#;
        assert_eq!(
            posix_directories("PACKAGE_DIRECTORY_MATCH", quoted.to_owned()),
            expected
        );
        let plain = r#"Files with package "a.b" must be within a directory "a\b" relative to root but were in directory "c\d"."#;
        assert_eq!(
            posix_directories("PACKAGE_DIRECTORY_MATCH", plain.to_owned()),
            expected
        );
        assert_eq!(
            posix_directories("FIELD_LOWER_SNAKE_CASE", r"a\b".to_owned()),
            r"a\b"
        );
    }

    #[test]
    fn buf_lint_rewrites_package_directory_separators_only_on_windows() {
        let record = r#"{"path": "proto/hello.proto", "start_line": 4, "start_column": 3, "type": "PACKAGE_DIRECTORY_MATCH", "message": "directory \"a\\b\""}"#;
        let files = ["proto/hello.proto"];
        let message = |os| {
            parse_buf_lint_for(record.as_bytes(), Some(100i32), &files, &[], os)
                .expect("parsed")
                .remove(0)
                .finding
                .message
        };
        assert_eq!(message(Os::Windows), "directory \"a/b\"");
        assert_eq!(message(Os::Linux), "directory \"a\\b\"");
        assert_eq!(message(Os::Macos), "directory \"a\\b\"");
    }

    #[test]
    fn buf_lint_counts_a_tab_as_eight_columns() {
        let findings = parse_buf_lint(LINT.as_bytes(), Some(100i32), &["proto/hello.proto"], &[])
            .expect("parsed");
        let encoding = findings[0].finding.encoding;
        assert_eq!(encoding, ColumnEncoding::ScalarsTabs { width: 8 });
        assert_eq!(
            crate::line_col_to_byte("\tx = undefinedVar", 1, 9, encoding),
            Some(1)
        );
    }

    #[test]
    fn buf_lint_reports_jsonl_records() {
        let findings = parse_buf_lint(LINT.as_bytes(), Some(100i32), &["proto/hello.proto"], &[])
            .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "PACKAGE_DIRECTORY_MATCH");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        let clean = parse_buf_lint(b"", Some(0i32), &["proto/hello.proto"], &[]).expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_buf_lint(LINT.as_bytes(), Some(0i32), &["proto/hello.proto"], &[])
                .err()
                .is_some()
        );
        assert!(
            parse_buf_lint(b"", Some(1i32), &["proto/hello.proto"], &[])
                .err()
                .is_some()
        );
        assert!(
            parse_buf_lint(LINT.as_bytes(), Some(1i32), &["proto/hello.proto"], &[])
                .err()
                .is_some()
        );
        assert!(
            parse_buf_lint(LINT.as_bytes(), Some(100i32), &["other.proto"], &[])
                .err()
                .is_some()
        );
        assert!(
            parse_buf_lint(b"not json\n", Some(100i32), &["proto/hello.proto"], &[])
                .err()
                .is_some()
        );
        assert!(
            parse_buf_lint(&[0xff], Some(100i32), &["x"], &[])
                .err()
                .is_some()
        );
    }

    #[test]
    fn buf_breaking_records_parse_like_lint() {
        let record = "{\"path\": \"proto/hello.proto\", \"start_line\": 6, \"start_column\": 1, \"end_line\": 6, \"end_column\": 2, \"type\": \"FIELD_NO_DELETE\", \"message\": \"Previously present field \\\"2\\\" with name \\\"name\\\" on message \\\"Hello\\\" was deleted.\"}\n";
        let findings = parse_buf_lint(record.as_bytes(), Some(100i32), &["proto/hello.proto"], &[])
            .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "FIELD_NO_DELETE");
        assert!(findings[0].finding.message.contains("was deleted"));
    }

    #[test]
    fn buf_lint_names_an_imported_file_that_does_not_compile() {
        let context = [("/s/item/v1/item.proto", "item/v1/item.proto")];
        let files = ["/s/order/v1/order.proto"];
        let broken_err = parse_buf_lint(BROKEN.as_bytes(), Some(100i32), &files, &context)
            .expect_err("broken import");
        assert!(
            matches!(broken_err, ParseError::Incomplete { .. }),
            "{broken_err}"
        );
        let text = broken_err.to_string();
        assert!(text.contains("item/v1/item.proto:5:19"), "{text}");
        assert!(!text.contains("/s/"), "{text}");
        let twice = format!("{BROKEN}{BROKEN}");
        let twice_err = parse_buf_lint(twice.as_bytes(), Some(100i32), &files, &context)
            .expect_err("broken import");
        assert_eq!(
            twice_err
                .to_string()
                .matches("item/v1/item.proto:5:19")
                .count(),
            1
        );
        let both = format!(
            "{BROKEN}{{\"path\": \"/s/order/v1/order.proto\", \"start_line\": 1, \"start_column\": 1, \"type\": \"PACKAGE_DEFINED\", \"message\": \"Files must have a package defined.\"}}\n"
        );
        let both_err = parse_buf_lint(both.as_bytes(), Some(100i32), &files, &context)
            .expect_err("broken import");
        assert!(
            matches!(both_err, ParseError::Incomplete { .. }),
            "{both_err}"
        );
        for code in [Some(0i32), Some(1i32)] {
            let wrong_exit_err =
                parse_buf_lint(BROKEN.as_bytes(), code, &files, &context).expect_err("wrong exit");
            assert!(
                !matches!(wrong_exit_err, ParseError::Incomplete { .. }),
                "{wrong_exit_err}"
            );
        }
        let unknown_err =
            parse_buf_lint(BROKEN.as_bytes(), Some(100i32), &files, &[]).expect_err("unknown file");
        assert!(
            matches!(unknown_err, ParseError::UnknownFile { .. }),
            "{unknown_err}"
        );
        let linted = parse_buf_lint(
            BROKEN.as_bytes(),
            Some(100i32),
            &["/s/item/v1/item.proto"],
            &context,
        )
        .expect("linted first");
        assert_eq!(linted[0].finding.rule_id, "COMPILE");
    }

    #[test]
    fn buf_format_reports_a_file_whose_formatted_output_differs() {
        let formatted = b"syntax = \"proto3\";\n";
        let findings = parse_buf_format(
            formatted,
            b"",
            Some(0i32),
            b"syntax=\"proto3\";\n",
            "a.proto",
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.message, "file is not formatted");
        let clean =
            parse_buf_format(formatted, b"", Some(0i32), formatted, "a.proto").expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_buf_format(formatted, b"", Some(1i32), formatted, "a.proto")
                .err()
                .is_some()
        );
        let failed = parse_buf_format(
            b"",
            b"a.proto:5:1:missing name",
            Some(1i32),
            formatted,
            "a.proto",
        )
        .expect_err("failed");
        assert!(
            failed.to_string().contains("a.proto:5:1:missing name"),
            "{failed}"
        );
        assert!(
            parse_buf_format(formatted, b"", None, formatted, "a.proto")
                .err()
                .is_some()
        );
        assert!(
            parse_buf_format(&[0xff], b"", Some(0i32), b"", "a.proto")
                .err()
                .is_some()
        );
    }
}
