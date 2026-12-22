use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

use super::common::{FileFinding, ParseError, as_text, finding, missing, require_error};

const TOOL: &str = "ocaml";

const NO_FILE: &str = "_none_";

struct Report<'input> {
    path: &'input str,
    start: TextPosition,
    text: Vec<&'input str>,
}

#[inline]
pub fn parse_ocaml_compile(
    output: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, output)?;
    let mut found = Vec::new();
    for report in reports(text) {
        let joined = report.text.join(" ");
        let Some((severity, rule, message)) = classify(&joined) else {
            return Err(missing(TOOL, "report", &joined));
        };
        let owned = if report.path == NO_FILE {
            files.first().copied()
        } else {
            files
                .iter()
                .copied()
                .find(|file| *file == report.path || report.path.strip_prefix("./") == Some(*file))
        };
        let Some(file) = owned else {
            return Err(ParseError::UnknownFile {
                path: report.path.to_owned(),
                tool: TOOL,
            });
        };
        found.push(finding(
            TOOL,
            file,
            rule,
            message,
            severity,
            report.start,
            ColumnEncoding::Utf8,
        ));
    }
    let failed = found
        .iter()
        .any(|entry| entry.finding.severity == ToolSeverity::Error);
    if code == Some(0i32) && failed {
        return Err(ParseError::shape(
            TOOL,
            "exit 0 with error diagnostics (want a nonzero exit)",
        ));
    }
    require_error(TOOL, &found, code, text)?;
    Ok(found)
}

fn reports(text: &str) -> Vec<Report<'_>> {
    let mut found: Vec<Report<'_>> = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let detail = lines
            .peek()
            .is_some_and(|next| next.starts_with(char::is_whitespace));
        match header(line) {
            Some((path, start)) if !detail => found.push(Report {
                path,
                start,
                text: Vec::new(),
            }),
            _ => {
                if let Some(report) = found.last_mut() {
                    report.text.extend(line.split_whitespace());
                }
            }
        }
    }
    found
}

fn header(line: &str) -> Option<(&str, TextPosition)> {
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
    let start = match chars {
        Some(chars) => TextPosition {
            column: chars.split('-').next()?.trim().parse::<u64>().ok()? + 1,
            line: row,
        },
        None => TextPosition::FILE,
    };
    Some((path, start))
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
        assert_eq!(found[0].finding.message, "module Foo Use Bar.");
    }

    #[test]
    fn the_places_a_message_refers_to_belong_to_it() {
        let details = "File \"ocaml/a.mli\", line 1, characters 0-11:\n  Expected declaration\nFile \"lib/dep.mli\", line 9, characters 0-11:\n  Actual declaration\n";
        let err = format!(
            "File \"ocaml/a.ml\", line 1:\nError: The implementation ocaml/a.ml does not match the interface ocaml/a.cmi:\n       Values do not match: val x : string is not included in val x : int\n{details}\nFile \"ocaml/a.ml\", line 4, characters 0-1:\nError: bad\n"
        );
        let found = parse_ocaml_compile(err.as_bytes(), Some(2i32), &FILES).expect("parsed");
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            found[0]
                .finding
                .message
                .ends_with("File \"lib/dep.mli\", line 9, characters 0-11: Actual declaration"),
            "{found:?}"
        );
        assert_eq!(found[0].finding.start, TextPosition::FILE);
        assert_eq!(found[1].finding.start, TextPosition { column: 1, line: 4 });
    }

    #[test]
    fn a_message_without_a_file_is_on_the_first_file() {
        let err = "File \"_none_\", line 1:\nWarning 49 [no-cmi-file]: no cmi file was found in path for module Dep\n";
        let found = parse_ocaml_compile(err.as_bytes(), Some(0i32), &FILES).expect("parsed");
        assert_eq!(found[0].file, "ocaml/a.ml");
        assert_eq!(found[0].finding.rule_id, "no-cmi-file");
        assert_eq!(found[0].finding.start, TextPosition::FILE);
    }

    #[test]
    fn an_unknown_report_is_an_error() {
        for text in ["", "Note: odd\n"] {
            let err = format!("File \"ocaml/a.ml\", line 1, characters 0-1:\n{text}");
            let error =
                parse_ocaml_compile(err.as_bytes(), Some(0i32), &FILES).expect_err("unknown");
            assert!(error.to_string().contains(text.trim()), "{error}");
        }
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
        assert!(matches!(error, ParseError::UnknownFile { .. }), "{error}");
        assert!(error.to_string().contains("__obazl/A.ml"), "{error}");
    }
}
