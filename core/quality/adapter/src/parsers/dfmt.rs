//! Parser for dfmt output.

use super::common::{FileFinding, ParseError, as_text, code_name, finding, rewrite_format};
use crate::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "dfmt";

/// Parses dfmt, which prints the formatted file and exits 1 without a message when it cannot lex it.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_dfmt(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    input: &[u8],
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    as_text(TOOL, input)?;
    let diagnostics = as_text(TOOL, stderr)?.trim();
    match code {
        Some(0) if diagnostics.is_empty() => {
            rewrite_format(TOOL, stdout, code, input, file, ColumnEncoding::Utf8)
        }
        Some(1) if diagnostics.is_empty() && stdout.is_empty() => Ok(vec![finding(
            TOOL,
            file,
            "syntax".to_owned(),
            "file cannot be tokenized".to_owned(),
            ToolSeverity::Error,
            TextPosition { column: 1, line: 1 },
            ColumnEncoding::Utf8,
        )]),
        _ => Err(ParseError::shape(
            TOOL,
            format!("exit {} (want 0): {diagnostics}", code_name(code)),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "/s/a.d";
    const TIDY: &[u8] = b"void main()\n{\n}\n";
    const UNTIDY: &[u8] = b"void main() {\n}\n";

    #[test]
    fn dfmt_is_clean_when_the_output_matches_the_input() {
        let found = parse_dfmt(TIDY, b"", Some(0i32), TIDY, FILE).expect("parsed");
        assert!(found.is_empty(), "{found:?}");
        let empty = parse_dfmt(b"", b"", Some(0i32), b"", FILE).expect("parsed");
        assert!(empty.is_empty(), "{empty:?}");
    }

    #[test]
    fn dfmt_reports_a_file_whose_formatted_output_differs() {
        let found = parse_dfmt(TIDY, b"", Some(0i32), UNTIDY, FILE).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, FILE);
        assert_eq!(found[0].finding.message, "file is not formatted");
    }

    #[test]
    fn dfmt_reports_a_file_it_cannot_tokenize_as_a_syntax_error() {
        let found = parse_dfmt(b"", b"", Some(1i32), b"string s = `\n", FILE).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.rule_id, "syntax");
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn dfmt_fails_closed_on_anything_outside_its_contract() {
        assert!(parse_dfmt(b"", b"", Some(0i32), UNTIDY, FILE).is_err());
        assert!(parse_dfmt(TIDY, b"noise", Some(0i32), TIDY, FILE).is_err());
        assert!(parse_dfmt(b"", b"bad flag", Some(1i32), TIDY, FILE).is_err());
        assert!(parse_dfmt(TIDY, b"", Some(1i32), TIDY, FILE).is_err());
        assert!(parse_dfmt(b"", b"", Some(2i32), TIDY, FILE).is_err());
        assert!(parse_dfmt(b"", b"", None, TIDY, FILE).is_err());
        assert!(parse_dfmt(&[0xff], b"", Some(0i32), TIDY, FILE).is_err());
        assert!(parse_dfmt(TIDY, &[0xff], Some(0i32), TIDY, FILE).is_err());
        assert!(parse_dfmt(TIDY, b"", Some(0i32), &[0xff], FILE).is_err());
    }
}
