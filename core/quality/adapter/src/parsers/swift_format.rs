//! Parser for swift format output.

use super::common::{FileFinding, ParseError, as_text, code_name, rewrite_format};
use super::gnu_diagnostics::{Dialect, Disposition, read};
use crate::{ColumnEncoding, ToolSeverity};

const TOOL: &str = "swift_format";

const SYNTAX: Dialect = Dialect {
    bracket_rule: false,
    encoding: ColumnEncoding::Utf8,
    severity: |word| match word {
        "error" => Some(Disposition::Report(ToolSeverity::Error)),
        _ => None,
    },
    tool: TOOL,
};

/// Parses swift format.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_swift_format(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    input: &[u8],
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    let _: &str = as_text(TOOL, input)?;
    let _: &str = as_text(TOOL, stderr)?;
    match code {
        Some(0) => rewrite_format(TOOL, stdout, Some(0), input, file, ColumnEncoding::Utf8),
        Some(1) => syntax_errors(stderr, code, file),
        other => Err(ParseError::Shape {
            detail: format!("exit {} (want 0 or 1)", code_name(other)),
            tool: TOOL,
        }),
    }
}

fn syntax_errors(
    stderr: &[u8],
    code: Option<i32>,
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    let mut found = read(&SYNTAX, stderr, code, &[file])?;
    for finding in &mut found {
        "syntax".clone_into(&mut finding.finding.rule_id);
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "/s/a.swift";
    const TIDY: &[u8] = b"func f() {}\n";
    const UNTIDY: &[u8] = b"func  f() {}\n";
    const BROKEN_STDERR: &[u8] = b"/s/a.swift:1:6: error: expected identifier in function\n";

    fn run(
        stdout: &[u8],
        stderr: &[u8],
        code: i32,
        input: &[u8],
    ) -> Result<Vec<FileFinding>, ParseError> {
        parse_swift_format(stdout, stderr, Some(code), input, FILE)
    }

    #[test]
    fn swift_format_is_clean_when_output_matches_input() {
        let actual = run(TIDY, b"", 0, TIDY).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn swift_format_reports_a_file_whose_formatted_output_differs() {
        let findings = run(TIDY, b"", 0, UNTIDY).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, FILE);
        assert_eq!(findings[0].finding.message, "file is not formatted");
    }

    #[test]
    fn swift_format_reports_a_syntax_error_at_its_position() {
        let findings = run(b"", BROKEN_STDERR, 1, UNTIDY).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "syntax");
        assert_eq!(findings[0].finding.start.line, 1);
        assert_eq!(findings[0].finding.start.column, 6);
        assert_eq!(
            findings[0].finding.message,
            "expected identifier in function"
        );
    }

    #[test]
    fn swift_format_fails_closed_on_anything_it_does_not_know() {
        assert!(run(b"", b"boom\n", 1, UNTIDY).err().is_some());
        assert!(run(TIDY, b"", 2, TIDY).err().is_some());
        assert!(
            parse_swift_format(TIDY, b"", None, TIDY, FILE)
                .err()
                .is_some()
        );
        assert!(run(b"", b"", 0, UNTIDY).err().is_some());
        assert!(run(TIDY, b"", 0, &[0xff]).err().is_some());
        assert!(run(TIDY, &[0xff], 0, TIDY).err().is_some());
    }
}
