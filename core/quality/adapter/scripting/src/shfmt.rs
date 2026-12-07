//! Parser for shfmt output.

use quality_adapter::parsers::common::{DiffExit, FileFinding, ParseError, diff_format};

/// Parses shfmt.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_shfmt(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    diff_format("shfmt", stdout, code, files, DiffExit::ZeroOrOne)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DIRTY: &str = "--- run.sh.orig\n+++ run.sh\n@@ -1 +1 @@\n-BADFMT\n+fixed";
    #[test]
    fn shfmt_reports_diff_files() {
        let findings = parse_shfmt(DIRTY.as_bytes(), Some(0i32), &["run.sh"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        let clean = parse_shfmt(b"", Some(0i32), &["run.sh"]).expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(parse_shfmt(b"", Some(1i32), &["run.sh"]).err().is_some());
        assert!(
            parse_shfmt(DIRTY.as_bytes(), Some(0i32), &["other.sh"])
                .err()
                .is_some()
        );
        assert!(parse_shfmt(&[0xff], Some(0i32), &["x"]).err().is_some());
    }
}
