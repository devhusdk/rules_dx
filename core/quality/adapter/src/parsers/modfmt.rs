//! Parser for modfmt output.

use super::common::{FileFinding, ParseError, Spelling, listed_paths};

/// Parses modfmt.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_modfmt(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    listed_paths("modfmt", stdout, code, files, &[], Spelling::Exact)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: &str = "app.mod\n";

    #[test]
    fn modfmt_reports_listed_files() {
        let findings = parse_modfmt(DIRTY.as_bytes(), Some(1_i32), &["app.mod"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "app.mod");
        let clean = parse_modfmt(b"", Some(0_i32), &["app.mod"]).expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(parse_modfmt(b"", Some(1_i32), &["app.mod"]).err().is_some());
        assert!(
            parse_modfmt(DIRTY.as_bytes(), Some(1_i32), &["other.mod"])
                .err()
                .is_some()
        );
        assert!(parse_modfmt(&[0xff], Some(0_i32), &["x"]).err().is_some());
    }
}
