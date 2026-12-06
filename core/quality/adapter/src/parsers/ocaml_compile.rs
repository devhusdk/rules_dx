//! Parser for ocaml compile output.

use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

use super::common::{FileFinding, ParseError, as_text, code_name, finding};

const TOOL: &str = "ocaml";

struct Pending {
    column: u64,
    file: String,
    line: u64,
    message: Vec<String>,
}

/// Parses ocaml compile.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_ocaml_compile(
    output: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, output)?;
    let mut pending: Option<Pending> = None;
    let mut found = Vec::new();
    for line in text.lines() {
        if let Some((path, row, col)) = header(line) {
            flush(&mut pending, &mut found);
            let Some(owned) = files
                .iter()
                .copied()
                .find(|file| *file == path || path.strip_prefix("./") == Some(*file))
            else {
                return Err(ParseError::UnknownFile {
                    path: path.to_owned(),
                    tool: TOOL,
                });
            };
            pending = Some(Pending {
                column: col,
                file: owned.to_owned(),
                line: row,
                message: Vec::new(),
            });
        } else if let Some(open) = pending.as_mut() {
            let continuation = line.starts_with(char::is_whitespace) || line.starts_with("Hint:");
            if open.message.is_empty() || (continuation && !line.trim().is_empty()) {
                open.message.push(line.trim_end().to_owned());
            } else {
                flush(&mut pending, &mut found);
            }
        }
    }
    flush(&mut pending, &mut found);
    let errors = found
        .iter()
        .filter(|entry| entry.finding.severity == ToolSeverity::Error)
        .count();
    match code {
        Some(0) if errors == 0usize => Ok(found),
        Some(0) => Err(ParseError::shape(
            TOOL,
            "exit 0 with error diagnostics (want a nonzero exit)",
        )),
        Some(_) if errors > 0usize => Ok(found),
        other => {
            let first = text
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("no output");
            Err(ParseError::shape(
                TOOL,
                format!(
                    "exit {} without a diagnostic for a checked file: {first}",
                    code_name(other)
                ),
            ))
        }
    }
}

fn header(line: &str) -> Option<(&str, u64, u64)> {
    let rest = line.strip_prefix("File \"")?;
    let (path, after_path) = rest.split_once("\", line")?;
    let after_s = after_path
        .strip_prefix('s')
        .unwrap_or(after_path)
        .trim_start();
    let body = after_s.strip_suffix(':')?;
    let (lines, chars) = match body.split_once(", characters ") {
        Some((lines, chars)) => (lines, Some(chars)),
        None => (body, None),
    };
    let row = lines.split('-').next()?.trim().parse::<u64>().ok()?;
    let col = match chars {
        Some(chars) => chars.split('-').next()?.trim().parse::<u64>().ok()? + 1,
        None => 1,
    };
    Some((path, row, col))
}

fn flush(pending: &mut Option<Pending>, found: &mut Vec<FileFinding>) {
    let Some(done) = pending.take() else {
        return;
    };
    let raw = done.message.join(" ");
    let joined = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((severity, rule, message)) = classify(&joined) else {
        return;
    };
    found.push(finding(
        TOOL,
        &done.file,
        rule,
        message,
        severity,
        TextPosition {
            line: done.line,
            column: done.column,
        },
        ColumnEncoding::Utf8,
    ));
}

fn classify(text: &str) -> Option<(ToolSeverity, String, String)> {
    if let Some(message) = text.strip_prefix("Error:") {
        return Some((
            ToolSeverity::Error,
            "compile".to_owned(),
            message.trim().to_owned(),
        ));
    }
    if let Some(rest) = text.strip_prefix("Error (") {
        let (what, message) = rest.split_once("):")?;
        return Some((
            ToolSeverity::Error,
            rule_of(what),
            message.trim().to_owned(),
        ));
    }
    if let Some(rest) = text.strip_prefix("Warning ") {
        let (what, message) = rest.split_once(':')?;
        return Some((
            ToolSeverity::Warning,
            rule_of(&format!("warning {what}")),
            message.trim().to_owned(),
        ));
    }
    if let Some(rest) = text.strip_prefix("Alert ") {
        let (name, message) = rest.split_once(':')?;
        return Some((
            ToolSeverity::Warning,
            format!("alert-{}", name.trim()),
            message.trim().to_owned(),
        ));
    }
    None
}

fn rule_of(what: &str) -> String {
    if let (Some(open), Some(close)) = (what.find('['), what.rfind(']'))
        && open < close
        && let Some(name) = what.get(open + 1..close)
    {
        return name.to_owned();
    }
    let mut words = what.split_whitespace();
    match (words.next(), words.next()) {
        (Some(kind), Some(id)) => format!("{kind}-{id}"),
        _ => "compile".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 2] = ["ocaml/a.ml", "ocaml/a.mli"];

    #[test]
    fn clean_run_has_no_findings() {
        let actual = parse_ocaml_compile(b"", Some(0i32), &FILES).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn a_type_error_is_reported_with_a_one_based_column_and_joined_message() {
        let err = "File \"ocaml/a.ml\", line 2, characters 12-15:\nError: This constant has type string but an expression was expected of type\n         int\n";
        let found = parse_ocaml_compile(err.as_bytes(), Some(2i32), &FILES).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "ocaml/a.ml");
        assert_eq!(found[0].finding.rule_id, "compile");
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
        assert_eq!(found[0].finding.start.line, 2);
        assert_eq!(found[0].finding.start.column, 13);
        assert_eq!(
            found[0].finding.message,
            "This constant has type string but an expression was expected of type int"
        );
    }

    #[test]
    fn a_multi_line_span_starts_at_its_first_line() {
        let err = "File \"ocaml/a.mli\", lines 3-5, characters 2-10:\nError: Signature mismatch\n";
        let found = parse_ocaml_compile(err.as_bytes(), Some(2i32), &FILES).expect("parsed");
        assert_eq!(found[0].file, "ocaml/a.mli");
        assert_eq!(found[0].finding.start.line, 3);
        assert_eq!(found[0].finding.start.column, 3);
    }

    #[test]
    fn warnings_and_warnings_as_errors_carry_the_warning_name() {
        let err = "File \"ocaml/a.ml\", line 1, characters 4-5:\nWarning 26 [unused-var]: unused variable x.\nFile \"ocaml/a.ml\", line 2, characters 0-1:\nError (warning 32 [unused-value-declaration]): unused value y.\n";
        let found = parse_ocaml_compile(err.as_bytes(), Some(2i32), &FILES).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].finding.rule_id, "unused-var");
        assert_eq!(found[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(found[1].finding.rule_id, "unused-value-declaration");
        assert_eq!(found[1].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn warnings_on_a_clean_exit_are_findings() {
        let err = "File \"ocaml/a.ml\", line 1, characters 4-5:\nWarning 26 [unused-var]: unused variable x.\n";
        let found = parse_ocaml_compile(err.as_bytes(), Some(0i32), &FILES).expect("parsed");
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn alerts_are_warnings() {
        let err = "File \"ocaml/a.ml\", line 1, characters 0-3:\nAlert deprecated: module Foo\nUse Bar.\n";
        let found = parse_ocaml_compile(err.as_bytes(), Some(0i32), &FILES).expect("parsed");
        assert_eq!(found[0].finding.rule_id, "alert-deprecated");
        assert_eq!(found[0].finding.severity, ToolSeverity::Warning);
    }

    #[test]
    fn failures_are_errors() {
        assert!(parse_ocaml_compile(b"", Some(2i32), &FILES).err().is_some());
        assert!(parse_ocaml_compile(b"", None, &FILES).err().is_some());
        assert!(
            parse_ocaml_compile(b"Error: Unbound module X\n", Some(2i32), &FILES)
                .err()
                .is_some()
        );
        let warn = "File \"ocaml/a.ml\", line 1, characters 4-5:\nWarning 26 [unused-var]: unused variable x.\n";
        assert!(
            parse_ocaml_compile(warn.as_bytes(), Some(2i32), &FILES)
                .err()
                .is_some()
        );
        let err = "File \"ocaml/a.ml\", line 1, characters 0-1:\nError: bad\n";
        assert!(
            parse_ocaml_compile(err.as_bytes(), Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_ocaml_compile(&[0xff], Some(2i32), &FILES)
                .err()
                .is_some()
        );
    }

    #[test]
    fn a_diagnostic_in_a_foreign_file_is_rejected() {
        let err =
            "File \"bazel-out/k8/bin/ocaml/__obazl/A.ml\", line 2, characters 0-1:\nError: bad\n";
        let error = parse_ocaml_compile(err.as_bytes(), Some(2i32), &FILES).expect_err("foreign");
        assert!(
            matches!(error, ParseError::UnknownFile { tool: _, path: _ }),
            "{error}"
        );
        assert!(error.to_string().contains("__obazl/A.ml"), "{error}");
    }
}
