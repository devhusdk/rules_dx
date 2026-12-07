//! Parser for dscanner output.

use super::common::{FileFinding, ParseError, as_text, code_name, known_native};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "dscanner";

const DSCANNER_SENTINEL: &str = "dx";
const DSCANNER_FIELDS: usize = 9;

/// Parses dscanner.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_dscanner(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, stdout)?;
    let mut out = Vec::new();
    for line in text.lines() {
        out.push(diagnostic(line, files)?);
    }
    match (code, out.is_empty()) {
        (Some(0), true) | (Some(1), false) => Ok(out),
        (Some(0), false) => Err(shape(format!(
            "exit 0 with {} diagnostic lines (want none)",
            out.len()
        ))),
        (Some(1), true) => Err(shape("exit 1 without a diagnostic line".to_owned())),
        _ => Err(shape(format!("exit {} (want 0 or 1)", code_name(code)))),
    }
}

fn shape(detail: String) -> ParseError {
    ParseError::Shape { detail, tool: TOOL }
}

fn diagnostic(line: &str, files: &[&str]) -> Result<FileFinding, ParseError> {
    let bad = |detail: &str| shape(format!("{detail}: {line}"));
    let fields: Vec<&str> = line.splitn(DSCANNER_FIELDS, '\t').collect();
    let [
        sentinel,
        path,
        line_no,
        column,
        end_line,
        end_column,
        kind,
        name,
        message,
    ] = *fields.as_slice()
    else {
        return Err(bad("line outside the pinned format"));
    };
    if sentinel != DSCANNER_SENTINEL {
        return Err(bad("line outside the pinned format"));
    }
    let file = known_native(TOOL, files, path)?;
    let number = |text: &str| -> Result<u64, ParseError> {
        match text.parse::<u64>() {
            Ok(value) if value > 0 => Ok(value),
            _ => Err(bad("position is not a 1-based number")),
        }
    };
    let position = TextPosition {
        line: number(line_no)?,
        column: number(column)?,
    };
    let _: u64 = number(end_line)?;
    let _: u64 = number(end_column)?;
    let severity = match kind {
        "error" => ToolSeverity::Error,
        "warn" => ToolSeverity::Warning,
        _ => return Err(bad("unknown severity")),
    };
    let rule = match (name, severity) {
        ("", ToolSeverity::Error) => "syntax",
        ("", _) => return Err(bad("diagnostic without a check name")),
        (check, _) => check,
    };
    Ok(FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: TOOL.to_owned(),
            rule_id: rule.to_owned(),
            message: message.trim().to_owned(),
            severity,
            start: position,
            end: None,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Utf8,
            related: Vec::new(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quality_commands::commands::DSCANNER_FORMAT;

    const FIRST: &str = "/s/a.d";
    const SECOND: &str = "/s/b.d";
    const WARN: &[u8] =
        b"dx\t/s/a.d\t4\t9\t4\t10\twarn\tunused_variable_check\tVariable x is never used.\n";

    fn run(stdout: &[u8], code: i32) -> Result<Vec<FileFinding>, ParseError> {
        parse_dscanner(stdout, Some(code), &[FIRST, SECOND])
    }

    #[test]
    fn the_format_matches_the_parser_grammar() {
        assert_eq!(DSCANNER_FORMAT.split('\t').count(), DSCANNER_FIELDS);
        assert_eq!(DSCANNER_FORMAT.split('\t').next(), Some(DSCANNER_SENTINEL));
    }

    #[test]
    fn dscanner_is_clean_on_exit_zero_without_lines() {
        assert_eq!(run(b"", 0).expect("parsed"), Vec::<FileFinding>::new());
    }

    #[test]
    fn dscanner_reports_a_warning_with_its_check_name_and_byte_column() {
        let found = run(WARN, 1).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, FIRST);
        assert_eq!(found[0].finding.rule_id, "unused_variable_check");
        assert_eq!(found[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(found[0].finding.start.line, 4);
        assert_eq!(found[0].finding.start.column, 9);
        assert_eq!(found[0].finding.encoding, ColumnEncoding::Utf8);
        assert_eq!(found[0].finding.message, "Variable x is never used.");
    }

    #[test]
    fn dscanner_maps_a_nameless_error_to_a_syntax_error() {
        let line = b"dx\t/s/a.d\t1\t9\t1\t9\terror\t\tinvalid declaration\n";
        let found = run(line, 1).expect("parsed");
        assert_eq!(found[0].finding.rule_id, "syntax");
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn dscanner_keeps_tabs_inside_the_message() {
        let line = b"dx\t/s/a.d\t1\t1\t1\t2\twarn\tn\ta\tb\n";
        assert_eq!(run(line, 1).expect("parsed")[0].finding.message, "a\tb");
    }

    #[test]
    fn dscanner_never_trusts_an_exit_that_disagrees_with_its_output() {
        assert!(run(WARN, 0).err().is_some());
        assert!(run(b"", 1).err().is_some());
        assert!(run(b"", 2).err().is_some());
        assert!(parse_dscanner(b"", None, &[FIRST]).err().is_some());
        assert!(run(WARN, 2).err().is_some());
    }

    #[test]
    fn dscanner_fails_closed_on_anything_outside_the_format() {
        assert!(run(b"boom\n", 1).err().is_some());
        assert!(run(b"dx\t/s/a.d\t1\n", 1).err().is_some());
        assert!(
            run(b"dx\t/s/c.d\t1\t1\t1\t2\twarn\tn\tm\n", 1)
                .err()
                .is_some()
        );
        assert!(
            run(b"dx\t/s/a.d\t0\t1\t1\t2\twarn\tn\tm\n", 1)
                .err()
                .is_some()
        );
        assert!(
            run(b"dx\t/s/a.d\tx\t1\t1\t2\twarn\tn\tm\n", 1)
                .err()
                .is_some()
        );
        assert!(
            run(b"dx\t/s/a.d\t1\t1\t1\t2\tinfo\tn\tm\n", 1)
                .err()
                .is_some()
        );
        assert!(
            run(b"dx\t/s/a.d\t1\t1\t1\t2\twarn\t\tm\n", 1)
                .err()
                .is_some()
        );
        assert!(run(b"WARN\n\xff\n", 1).err().is_some());
    }
}
