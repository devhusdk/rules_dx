use std::collections::BTreeMap;

use dx_host::Os;
use serde::Deserialize;

use super::common::{FileFinding, ParseError, as_text, code_name, known, rewrite_format};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "buf";

const FINDINGS_EXIT: i32 = 100;

const COMPILE: &str = "COMPILE";

const REWRITTEN: &str = ";,:<>{}/*+";

#[derive(Debug, Deserialize)]
struct BufRecord {
    #[serde(default)]
    end_column: Option<u64>,
    #[serde(default)]
    end_line: Option<u64>,
    #[serde(rename = "type")]
    kind: String,
    message: String,
    #[serde(default)]
    path: Option<String>,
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

fn read_records(stdout: &[u8], code: Option<i32>) -> Result<Vec<(&str, BufRecord)>, ParseError> {
    let shape = |detail| ParseError::Shape { detail, tool: TOOL };
    let text = core::str::from_utf8(stdout).map_err(|err| shape(err.to_string()))?;
    let mut records = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let record: BufRecord = serde_json::from_str(trimmed).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool: TOOL,
        })?;
        if record.kind.is_empty() || record.message.is_empty() {
            return Err(shape(format!("malformed record: {trimmed}")));
        }
        records.push((trimmed, record));
    }
    match (records.is_empty(), code) {
        (true, Some(0i32)) | (false, Some(FINDINGS_EXIT)) => Ok(records),
        (true, _) => Err(shape(format!("exit {} with no findings", code_name(code)))),
        (false, _) => Err(shape(format!(
            "findings with exit {} (want {FINDINGS_EXIT})",
            code_name(code)
        ))),
    }
}

fn import_name<'names>(
    path: &str,
    files: &[&str],
    context: &[(&str, &'names str)],
) -> Option<&'names str> {
    if files.contains(&path) {
        return None;
    }
    let below = |shown: &str| {
        path.strip_suffix(shown)
            .is_some_and(|parent| parent.ends_with(['/', '\\']))
    };
    context
        .iter()
        .find(|entry| entry.0 == path)
        .or_else(|| context.iter().find(|entry| below(entry.1)))
        .map(|entry| entry.1)
}

#[inline]
pub fn parse_buf_lint(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    context: &[(&str, &str)],
) -> Result<Vec<FileFinding>, ParseError> {
    convert(read_records(stdout, code)?, files, context, Os::host())
}

#[inline]
pub fn parse_buf_breaking(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    context: &[(&str, &str)],
) -> Result<Vec<FileFinding>, ParseError> {
    let mut records = read_records(stdout, code)?;
    records.retain(|entry| {
        let record = &entry.1;
        record.kind == COMPILE
            || record
                .path
                .as_ref()
                .is_some_and(|path| import_name(path, files, context).is_none())
    });
    convert(records, files, context, Os::host())
}

fn convert(
    records: Vec<(&str, BufRecord)>,
    files: &[&str],
    context: &[(&str, &str)],
    os: Os,
) -> Result<Vec<FileFinding>, ParseError> {
    let mut findings = Vec::new();
    let mut broken = Vec::new();
    for (trimmed, record) in records {
        let start = TextPosition::reported(record.start_line, record.start_column);
        let path = record.path.as_ref().ok_or_else(|| ParseError::Shape {
            detail: format!("missing path: {trimmed}"),
            tool: TOOL,
        })?;
        if let Some(shown) = import_name(path, files, context) {
            broken.push(format!("{}: {}", start.shown_in(shown), record.message));
            continue;
        }
        let checked = known(TOOL, files, path)?;
        let encoding = if record.kind == COMPILE {
            ColumnEncoding::Utf8
        } else {
            ColumnEncoding::ScalarsTabs { width: 4 }
        };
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
                start,
                end: Some(TextPosition::reported(record.end_line, record.end_column)),
                suggestions: Vec::new(),
                encoding,
                related: Vec::new(),
            },
        });
    }
    if broken.is_empty() {
        return Ok(findings);
    }
    broken.sort();
    broken.dedup();
    Err(ParseError::Incomplete {
        detail: format!("imported file does not compile: {}", broken.join("; ")),
        tool: TOOL,
    })
}

#[inline]
pub fn parse_buf_format(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    input: &[u8],
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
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
    if let Some(lost) = lost_character(input, stdout) {
        return Err(ParseError::Incomplete {
            detail: format!(
                "{file} has a syntax error and formatting it would delete `{lost}`; fix it first"
            ),
            tool: TOOL,
        });
    }
    rewrite_format(TOOL, stdout, code, input, file)
}

fn lost_character(input: &[u8], output: &[u8]) -> Option<char> {
    let mut left: BTreeMap<char, usize> = BTreeMap::new();
    for found in String::from_utf8_lossy(output).chars() {
        *left.entry(found).or_default() += 1;
    }
    String::from_utf8_lossy(input)
        .chars()
        .filter(|found| !found.is_whitespace() && !REWRITTEN.contains(*found))
        .find(|found| match left.get_mut(found) {
            Some(count) if *count > 0 => {
                *count -= 1;
                false
            }
            _ => true,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINT: &str = "{\"path\": \"proto/hello.proto\", \"start_line\": 4, \"start_column\": 3, \"end_line\": 4, \"end_column\": 12, \"type\": \"PACKAGE_DIRECTORY_MATCH\", \"message\": \"Files with package foo must be in a directory foo.\"}\n";

    const BROKEN: &str = "{\"path\": \"/s/item/v1/item.proto\", \"start_line\": 5, \"start_column\": 19, \"type\": \"COMPILE\", \"message\": \"syntax error: unexpected '{'\"}\n";

    #[test]
    fn a_copy_of_an_import_below_a_module_folder_is_still_that_import() {
        let moved = BROKEN.replace("/s/item", "/s/proto/item");
        let context = [("/s/item/v1/item.proto", "item/v1/item.proto")];
        let error = parse_buf_lint(moved.as_bytes(), Some(100i32), &["a.proto"], &context)
            .expect_err("broken import");
        assert!(
            error.to_string().contains("item/v1/item.proto:5:19"),
            "{error}"
        );
    }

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
            let records = read_records(record.as_bytes(), Some(100i32)).expect("records");
            convert(records, &files, &[], os)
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
    fn buf_lint_and_the_buf_compiler_count_columns_in_their_own_way() {
        let place = |text: &str, record: &str| {
            let found = parse_buf_lint(record.as_bytes(), Some(100i32), &["a.proto"], &[])
                .expect("parsed")
                .remove(0)
                .finding;
            crate::line_col_to_byte(text, 1, found.start.column, found.encoding)
                .and_then(|at| text.get(usize::try_from(at).ok()?..))
                .map(str::to_owned)
        };
        for (case, text, record, want) in [
            (
                "lint rule behind one tab",
                "\tstring B = 1;",
                r#"{"path":"a.proto","start_line":1,"start_column":12,"end_line":1,"end_column":13,"type":"FIELD_LOWER_SNAKE_CASE","message":"Field name \"B\" should be lower_snake_case, such as \"b\"."}"#,
                "B = 1;",
            ),
            (
                "lint rule behind four spaces and a tab",
                "    \tstring B = 1;",
                r#"{"path":"a.proto","start_line":1,"start_column":16,"end_line":1,"end_column":17,"type":"FIELD_LOWER_SNAKE_CASE","message":"Field name \"B\" should be lower_snake_case, such as \"b\"."}"#,
                "B = 1;",
            ),
            (
                "unknown type behind one tab",
                "\tNope b = 1;",
                r#"{"path":"a.proto","start_line":1,"start_column":2,"end_line":1,"end_column":6,"type":"COMPILE","message":"cannot find `Nope` in this scope"}"#,
                "Nope b = 1;",
            ),
            (
                "unknown type behind other alphabets",
                "message a { /* 漢b */ Nope b = 1; }",
                r#"{"path":"a.proto","start_line":1,"start_column":24,"end_line":1,"end_column":28,"type":"COMPILE","message":"cannot find `Nope` in this scope"}"#,
                "Nope b = 1; }",
            ),
        ] {
            assert_eq!(place(text, record).as_deref(), Some(want), "{case}");
        }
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

    fn breaking_record(path: Option<&str>, kind: &str, message: &str) -> String {
        let mut record = serde_json::json!({
            "start_line": 1,
            "start_column": 1,
            "end_line": 1,
            "end_column": 1,
            "type": kind,
            "message": message,
        });
        if let Some(path) = path {
            record["path"] = path.into();
        }
        format!("{record}\n")
    }

    #[test]
    fn buf_breaking_reports_only_changes_in_the_files_it_checks() {
        const OWNED: &str = "/s/order/v1/order.proto";
        const IMPORT: &str = "/s/item/v1/item.proto";
        let field =
            "Previously present field \"2\" with name \"name\" on message \"Order\" was deleted.";
        let file = "Previously present file \"other/v1/other.proto\" was deleted.";
        let message = "Previously present message \"Other\" was deleted from package \"order.v1\".";
        let in_owned = breaking_record(Some(OWNED), "FIELD_NO_DELETE", field);
        let in_import = breaking_record(Some(IMPORT), "FIELD_NO_DELETE", field);
        let without_file = breaking_record(None, "FILE_NO_DELETE", file);
        let without_message = breaking_record(None, "PACKAGE_MESSAGE_NO_DELETE", message);
        for (stdout, want) in [
            (in_owned.clone(), vec!["FIELD_NO_DELETE"]),
            (in_import.clone(), vec![]),
            (without_file.clone(), vec![]),
            (without_message, vec![]),
            (
                format!("{without_file}{in_import}{in_owned}"),
                vec!["FIELD_NO_DELETE"],
            ),
        ] {
            let findings = parse_buf_breaking(
                stdout.as_bytes(),
                Some(100i32),
                &[OWNED],
                &[(IMPORT, "item/v1/item.proto")],
            )
            .expect("parsed");
            let found: Vec<(&str, &str)> = findings
                .iter()
                .map(|item| (item.file.as_str(), item.finding.rule_id.as_str()))
                .collect();
            let want: Vec<(&str, &str)> = want.into_iter().map(|kind| (OWNED, kind)).collect();
            assert_eq!(found, want, "{stdout}");
        }
    }

    #[test]
    fn buf_breaking_fails_on_output_it_cannot_place() {
        const OWNED: &str = "/s/order/v1/order.proto";
        let context = [("/s/item/v1/item.proto", "item/v1/item.proto")];
        let deleted = breaking_record(
            None,
            "FILE_NO_DELETE",
            "Previously present file was deleted.",
        );
        let compile = breaking_record(None, "COMPILE", "syntax error");
        let unknown = breaking_record(Some("/s/x.proto"), "FIELD_NO_DELETE", "deleted");
        for (stdout, code) in [
            (deleted.as_str(), 0i32),
            (deleted.as_str(), 1i32),
            ("", 100i32),
            (compile.as_str(), 100i32),
            (unknown.as_str(), 100i32),
            (BROKEN, 100i32),
        ] {
            let result = parse_buf_breaking(stdout.as_bytes(), Some(code), &[OWNED], &context);
            assert!(result.err().is_some(), "exit {code}: {stdout}");
        }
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
        let unplaced = BROKEN.replace(r#""start_line": 5, "start_column": 19, "#, "");
        let unplaced_err = parse_buf_lint(unplaced.as_bytes(), Some(100i32), &files, &context)
            .expect_err("broken import");
        assert!(
            unplaced_err
                .to_string()
                .contains("item/v1/item.proto: syntax error"),
            "{unplaced_err}"
        );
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
    fn buf_format_refuses_output_that_deletes_source_text() {
        for (input, output) in [
            ("enum E { A 0; }", "enum E {\n  A;\n}\n"),
            (
                "message A { int32 = 2; }",
                "message A {\n  int32;\n}\n",
            ),
            ("message A { @@@ }", "message A {}\n"),
        ] {
            let error = parse_buf_format(
                output.as_bytes(),
                b"",
                Some(0i32),
                input.as_bytes(),
                "a.proto",
            )
            .expect_err(input);
            assert!(
                error.to_string().contains("would delete"),
                "{input}: {error}"
            );
        }
        let moved = parse_buf_format(
            b"import \"a.proto\";\nimport \"z.proto\";\noption (o) = {\n  a: inf\n};\n",
            b"",
            Some(0i32),
            b"import \"z.proto\";;\nimport \"a.proto\";\noption (o) = < a: +inf >;\n",
            "a.proto",
        )
        .expect("reordered");
        assert_eq!(moved.len(), 1);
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
