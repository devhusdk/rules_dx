//! Parser for check jsonschema output.

use std::collections::BTreeSet;

use super::common::{FileFinding, ParseError, as_text, code_name, point};
use crate::json_schema::{self, Filetype};
use crate::{ColumnEncoding, Finding, ToolSeverity};

const TOOL: &str = "check_jsonschema";
/// Rule id for a document that does not match its schema.
pub const RULE_VALIDATION: &str = "json-schema";
/// Rule id for a document that cannot be parsed.
pub const RULE_PARSE: &str = "parse-error";

/// Check jsonschema target.
#[derive(Debug, Clone, Copy)]
pub struct CheckJsonschemaTarget<'input> {
    /// The bytes.
    pub bytes: &'input [u8],
    /// The file.
    pub file: &'input str,
    /// The filetype.
    pub filetype: Filetype,
    /// The reported.
    pub reported: &'input str,
}

fn shape(detail: impl Into<String>) -> ParseError {
    ParseError::shape(TOOL, detail)
}

fn strings(report: &serde_json::Value, key: &str) -> Result<Option<Vec<String>>, ParseError> {
    let Some(value) = report.get(key) else {
        return Ok(None);
    };
    let items = value
        .as_array()
        .ok_or_else(|| shape(format!("{key} is not an array")))?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| shape(format!("{key} holds a non-string")))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn objects<'input>(
    report: &'input serde_json::Value,
    key: &str,
) -> Result<&'input [serde_json::Value], ParseError> {
    report
        .get(key)
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| shape(format!("missing {key} (the report needs -vv)")))
}

fn text<'input>(value: &'input serde_json::Value, key: &str) -> Result<&'input str, ParseError> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| shape(format!("{key} is missing or not a string")))
}

fn target<'input, 'b>(
    targets: &'b [CheckJsonschemaTarget<'input>],
    name: &str,
) -> Result<&'b CheckJsonschemaTarget<'input>, ParseError> {
    targets
        .iter()
        .find(|target| target.reported == name)
        .ok_or_else(|| ParseError::UnknownFile {
            path: name.to_owned(),
            tool: TOOL,
        })
}

fn clean(message: &str, targets: &[CheckJsonschemaTarget<'_>]) -> String {
    let mut out = message.to_owned();
    for target in targets {
        if !target.reported.is_empty() && target.reported != target.file {
            out = out.replace(target.reported, target.file);
        }
    }
    out.trim().to_owned()
}

fn finding(file: &str, rule: &str, message: String, line: u64, column: u64) -> FileFinding {
    let (start, end) = point(line, column);
    FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: TOOL.to_owned(),
            rule_id: rule.to_owned(),
            message,
            severity: ToolSeverity::Error,
            start,
            end,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    }
}

fn check_clean_report(
    value: &serde_json::Value,
    targets: &[CheckJsonschemaTarget<'_>],
    passed: &BTreeSet<&str>,
) -> Result<(), ParseError> {
    let errors = value.get("errors").and_then(serde_json::Value::as_array);
    if errors.is_some_and(|errors| !errors.is_empty()) {
        return Err(shape("exit 0 with errors"));
    }
    let checked = strings(value, "checked_paths")?
        .ok_or_else(|| shape("missing checked_paths (the report needs -vv)"))?;
    for name in &checked {
        let _: &CheckJsonschemaTarget<'_> = target(targets, name)?;
    }
    let checked_names: BTreeSet<&str> = checked.iter().map(String::as_str).collect();
    if checked_names != *passed {
        return Err(ParseError::Incomplete {
            detail: format!("checked {} of {} files", checked_names.len(), passed.len()),
            tool: TOOL,
        });
    }
    Ok(())
}

fn validation_findings(
    errors: &[serde_json::Value],
    targets: &[CheckJsonschemaTarget<'_>],
    seen: &mut BTreeSet<String>,
    findings: &mut Vec<FileFinding>,
) -> Result<(), ParseError> {
    for error in errors {
        let name = text(error, "filename")?;
        let entry = target(targets, name)?;
        let _: bool = seen.insert(name.to_owned());
        let deep = error
            .get("has_sub_errors")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
            .then(|| error.get("best_deep_match"))
            .flatten()
            .filter(|deep| deep.is_object());
        let source = deep.unwrap_or(error);
        let path = text(source, "path")?;
        let message = clean(text(source, "message")?, targets);
        let (line, column) = json_schema::locate(entry.bytes, entry.filetype, path);
        findings.push(finding(
            entry.file,
            RULE_VALIDATION,
            format!("{path}: {message}"),
            line,
            column,
        ));
    }
    Ok(())
}

fn parse_error_findings(
    parse_errors: &[serde_json::Value],
    targets: &[CheckJsonschemaTarget<'_>],
    seen: &mut BTreeSet<String>,
    findings: &mut Vec<FileFinding>,
) -> Result<(), ParseError> {
    for error in parse_errors {
        let name = text(error, "filename")?;
        let entry = target(targets, name)?;
        let _: bool = seen.insert(name.to_owned());
        let tool_message = clean(text(error, "message")?, targets);
        let (line, column, message) = match json_schema::syntax_problem(entry.bytes, entry.filetype)
        {
            Some((line, column, detail)) => (line, column, format!("{detail}: {tool_message}")),
            None => (1, 1, tool_message),
        };
        findings.push(finding(entry.file, RULE_PARSE, message, line, column));
    }
    Ok(())
}

/// Parses check jsonschema.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_check_jsonschema(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    targets: &[CheckJsonschemaTarget<'_>],
) -> Result<Vec<FileFinding>, ParseError> {
    let stderr_text = String::from_utf8_lossy(stderr);
    let cause = stderr_text.trim();
    if !matches!(code, Some(0i32 | 1i32)) {
        return Err(shape(format!("exit {}: {cause}", code_name(code))));
    }
    let report = as_text(TOOL, stdout)?.trim();
    if !report.starts_with('{') {
        return Err(shape(format!(
            "exit {} without a JSON report: {cause}",
            code_name(code)
        )));
    }
    let value: serde_json::Value =
        serde_json::from_str(report).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool: TOOL,
        })?;
    let passed: BTreeSet<&str> = targets.iter().map(|target| target.reported).collect();
    let status = text(&value, "status")?;
    let mut findings = Vec::new();
    match (code, status) {
        (Some(0i32), "ok") => {
            check_clean_report(&value, targets, &passed)?;
            return Ok(findings);
        }
        (Some(1i32), "fail") => {}
        (_, other) => {
            return Err(shape(format!(
                "exit {} with status {other:?}",
                code_name(code)
            )));
        }
    }
    let mut seen: BTreeSet<String> = strings(&value, "successes")?
        .ok_or_else(|| shape("missing successes (the report needs -vv)"))?
        .into_iter()
        .collect();
    for name in &seen {
        let _: &CheckJsonschemaTarget<'_> = target(targets, name)?;
    }
    let errors = objects(&value, "errors")?;
    let parse_errors = objects(&value, "parse_errors")?;
    if errors.is_empty() && parse_errors.is_empty() {
        return Err(shape("exit 1 without an error"));
    }
    validation_findings(errors, targets, &mut seen, &mut findings)?;
    parse_error_findings(parse_errors, targets, &mut seen, &mut findings)?;
    let seen_names: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    if seen_names != passed {
        return Err(ParseError::Incomplete {
            detail: format!(
                "the report accounts for {} of {} files",
                seen_names.len(),
                passed.len()
            ),
            tool: TOOL,
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAN: &str = r#"{"status":"ok","errors":[],"checked_paths":["/s/b.json","/s/a.json"]}"#;
    const SOURCE: &[u8] = b"{\n  \"n\": 1\n}\n";

    fn targets(bytes: &[u8]) -> Vec<CheckJsonschemaTarget<'_>> {
        vec![
            CheckJsonschemaTarget {
                bytes,
                file: "a.json",
                filetype: Filetype::Json,
                reported: "/s/a.json",
            },
            CheckJsonschemaTarget {
                bytes: b"{}",
                file: "b.json",
                filetype: Filetype::Json,
                reported: "/s/b.json",
            },
        ]
    }

    fn run(stdout: &str, code: i32, bytes: &[u8]) -> Result<Vec<FileFinding>, ParseError> {
        parse_check_jsonschema(stdout.as_bytes(), b"", Some(code), &targets(bytes))
    }

    #[test]
    fn clean_run_has_no_findings() {
        assert_eq!(run(CLEAN, 0, SOURCE).expect("clean"), vec![]);
    }

    #[test]
    fn clean_must_cover_every_file() {
        let short = r#"{"status":"ok","errors":[],"checked_paths":["/s/a.json"]}"#;
        assert!(matches!(
            run(short, 0, SOURCE),
            Err(ParseError::Incomplete { .. })
        ));
        let extra =
            r#"{"status":"ok","errors":[],"checked_paths":["/s/a.json","/s/b.json","/s/c.json"]}"#;
        assert!(matches!(
            run(extra, 0, SOURCE),
            Err(ParseError::UnknownFile { .. })
        ));
        let no_paths = r#"{"status":"ok","errors":[]}"#;
        assert!(run(no_paths, 0, SOURCE).err().is_some());
    }

    #[test]
    fn dirty_run_places_the_finding() {
        let dirty = r#"{"status":"fail","successes":["/s/b.json"],"errors":[{"filename":"/s/a.json","path":"$.n","message":"1 is not of type 'string'","has_sub_errors":false}],"parse_errors":[]}"#;
        let found = run(dirty, 1, SOURCE).expect("dirty");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "a.json");
        assert_eq!(found[0].finding.rule_id, RULE_VALIDATION);
        assert_eq!(found[0].finding.message, "$.n: 1 is not of type 'string'");
        assert_eq!(
            (found[0].finding.start.line, found[0].finding.start.column),
            (2, 3)
        );
    }

    #[test]
    fn sub_errors_use_the_best_deep_match() {
        let dirty = r#"{"status":"fail","successes":["/s/b.json"],"errors":[{"filename":"/s/a.json","path":"$","message":"no match","has_sub_errors":true,"best_deep_match":{"path":"$.n","message":"deep"}}],"parse_errors":[]}"#;
        let found = run(dirty, 1, SOURCE).expect("dirty");
        assert_eq!(found[0].finding.message, "$.n: deep");
        assert_eq!(found[0].finding.start.line, 2);
    }

    #[test]
    fn parse_errors_are_findings() {
        let dirty = r#"{"status":"fail","successes":["/s/b.json"],"errors":[],"parse_errors":[{"filename":"/s/a.json","message":"bad /s/a.json"}]}"#;
        let found = run(dirty, 1, b"{\n  \"n\": ,\n}").expect("parse error");
        assert_eq!(found[0].finding.rule_id, RULE_PARSE);
        assert_eq!(found[0].finding.start.line, 2);
        assert!(found[0].finding.message.contains("bad a.json"));
    }

    #[test]
    fn malformed_and_dropped_files_fail_closed() {
        let dropped = r#"{"status":"fail","successes":[],"errors":[{"filename":"/s/a.json","path":"$","message":"m","has_sub_errors":false}],"parse_errors":[]}"#;
        assert!(matches!(
            run(dropped, 1, SOURCE),
            Err(ParseError::Incomplete { .. })
        ));
        let unknown = r#"{"status":"fail","successes":["/s/b.json"],"errors":[{"filename":"/s/zzz.json","path":"$","message":"m","has_sub_errors":false}],"parse_errors":[]}"#;
        assert!(matches!(
            run(unknown, 1, SOURCE),
            Err(ParseError::UnknownFile { .. })
        ));
        let none = r#"{"status":"fail","successes":["/s/a.json","/s/b.json"],"errors":[],"parse_errors":[]}"#;
        assert!(run(none, 1, SOURCE).err().is_some());
        assert!(run(CLEAN, 1, SOURCE).err().is_some());
        let dirty_zero = r#"{"status":"fail","successes":[],"errors":[],"parse_errors":[]}"#;
        assert!(run(dirty_zero, 0, SOURCE).err().is_some());
        assert!(run("{not json", 0, SOURCE).err().is_some());
        assert!(run("[]", 0, SOURCE).err().is_some());
    }

    #[test]
    fn exit_one_without_a_report_is_a_process_error_with_stderr() {
        let err = parse_check_jsonschema(
            b"",
            b"Failure resolving $ref within schema\n",
            Some(1i32),
            &targets(SOURCE),
        )
        .unwrap_err();
        assert!(err.to_string().contains("Failure resolving $ref"), "{err}");
        assert!(
            parse_check_jsonschema(CLEAN.as_bytes(), b"boom", Some(2i32), &targets(SOURCE))
                .unwrap_err()
                .to_string()
                .contains("boom")
        );
        assert!(
            parse_check_jsonschema(CLEAN.as_bytes(), b"", None, &targets(SOURCE))
                .err()
                .is_some()
        );
    }

    #[test]
    fn non_utf8_output_is_rejected() {
        assert!(
            parse_check_jsonschema(&[0xff, 0xfe], b"", Some(0i32), &targets(SOURCE))
                .err()
                .is_some()
        );
    }
}
