//! Parser for google java format output.

use super::common::{FileFinding, ParseError, Spelling, listed_paths};

/// Parses google java format.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_google_java_format(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    listed_paths(
        "google_java_format",
        stdout,
        code,
        files,
        &[],
        Spelling::Exact,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_java_format_reports_paths() {
        let stdout = "/s/Dirty.java\n";
        let findings = parse_google_java_format(stdout.as_bytes(), Some(1_i32), &["/s/Dirty.java"])
            .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/Dirty.java");
        assert_eq!(findings[0].finding.message, "file is not formatted");
        let clean = parse_google_java_format(b"", Some(0_i32), &["/s/Dirty.java"]).expect("clean");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_google_java_format(b"", Some(1_i32), &["/s/Dirty.java"])
                .err()
                .is_some()
        );
        assert!(
            parse_google_java_format(b"/s/other.java\n", Some(1_i32), &["/s/Dirty.java"])
                .err()
                .is_some()
        );
        assert!(
            parse_google_java_format(&[0xff], Some(1_i32), &["/s/Dirty.java"])
                .err()
                .is_some()
        );
    }
}
