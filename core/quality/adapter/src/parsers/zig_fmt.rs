//! Parser for zig fmt output.

use super::common::{FileFinding, ParseError, Spelling, code_name, listed_paths};
use super::zig_ast_check::zig_errors;

const TOOL: &str = "zig_fmt";

/// Parses zig fmt.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_zig_fmt(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let errors = zig_errors(TOOL, stderr, files, "syntax")?;
    if errors.is_empty() {
        return listed_paths(TOOL, stdout, code, files, &[], Spelling::Exact);
    }
    if code != Some(1_i32) {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {} with syntax errors (want 1)", code_name(code)),
        ));
    }
    let mut findings = listed_paths(TOOL, stdout, Some(0_i32), files, &[], Spelling::Exact)?;
    findings.extend(errors);
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolSeverity;

    const DIRTY: &str = "src/dirty.zig\n";
    const BROKEN: &str =
        "src/bad.zig:1:11: error: expected expression, found ';'\nconst x = ;\n          ^\n";

    #[test]
    fn zig_fmt_reports_listed_files() {
        let files = ["src/dirty.zig", "src/clean.zig"];
        let findings = parse_zig_fmt(DIRTY.as_bytes(), b"", Some(1_i32), &files).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "src/dirty.zig");
        assert_eq!(findings[0].finding.message, "file is not formatted");
        let actual = parse_zig_fmt(b"", b"", Some(0_i32), &files).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(parse_zig_fmt(b"", b"", Some(1_i32), &files).err().is_some());
        assert!(
            parse_zig_fmt(b"other.zig\n", b"", Some(1_i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_zig_fmt(&[0xff], b"", Some(0_i32), &files)
                .err()
                .is_some()
        );
    }

    #[test]
    fn zig_fmt_reports_syntax_errors_at_their_location() {
        let files = ["src/bad.zig", "src/dirty.zig"];
        let findings = parse_zig_fmt(DIRTY.as_bytes(), BROKEN.as_bytes(), Some(1_i32), &files)
            .expect("parsed");
        assert_eq!(findings.len(), 2);
        let error = &findings[1];
        assert_eq!(error.file, "src/bad.zig");
        assert_eq!(error.finding.severity, ToolSeverity::Error);
        assert_eq!(error.finding.rule_id, "syntax");
        assert_eq!(error.finding.message, "expected expression, found ';'");
        assert!(
            parse_zig_fmt(b"", BROKEN.as_bytes(), Some(0_i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_zig_fmt(b"", BROKEN.as_bytes(), Some(1_i32), &["src/other.zig"])
                .err()
                .is_some()
        );
        assert!(
            parse_zig_fmt(b"", &[0xff], Some(1_i32), &files)
                .err()
                .is_some()
        );
    }

    #[test]
    fn zig_fmt_columns_are_utf8_bytes() {
        let findings = parse_zig_fmt(b"", b"a.zig:1:31: error: bad\n", Some(1_i32), &["a.zig"])
            .expect("parsed");
        assert_eq!(findings[0].finding.encoding, crate::ColumnEncoding::Utf8);
    }

    #[test]
    fn zig_fmt_picks_the_longest_checked_file() {
        let findings = parse_zig_fmt(
            b"",
            b"/s/a.b:1:2: error: bad\n",
            Some(1_i32),
            &["/s/a", "/s/a.b"],
        )
        .expect("parsed");
        assert_eq!(findings[0].file, "/s/a.b");
    }
}
