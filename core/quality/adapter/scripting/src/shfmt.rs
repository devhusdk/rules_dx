use quality_finding::common::{DiffExit, FileFinding, ParseError, code_name, diff_format, excerpt};

const TOOL: &str = "shfmt";

#[inline]
pub fn parse_shfmt(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let errors = String::from_utf8_lossy(stderr);
    if !errors.trim().is_empty() {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {}: {}", code_name(code), excerpt(&errors)),
        ));
    }
    diff_format(TOOL, stdout, code, files, DiffExit::ZeroOrOne)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DIRTY: &str = "diff run.sh.orig run.sh\n--- run.sh.orig\n+++ run.sh\n@@ -1,1 +1,1 @@\n-echo   a\n+echo a\n";
    #[test]
    fn shfmt_reports_diff_files() {
        let findings = parse_shfmt(DIRTY.as_bytes(), b"", Some(1i32), &["run.sh"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        let clean = parse_shfmt(b"", b"", Some(0i32), &["run.sh"]).expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_shfmt(b"", b"", Some(1i32), &["run.sh"])
                .err()
                .is_some()
        );
        assert!(
            parse_shfmt(DIRTY.as_bytes(), b"", Some(1i32), &["other.sh"])
                .err()
                .is_some()
        );
        assert!(
            parse_shfmt(&[0xff], b"", Some(0i32), &["x"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn shfmt_never_hides_a_syntax_error_behind_the_diff_of_another_file() {
        let stderr = b"bad.sh:1:10: `then` must be followed by a statement list\n";
        for stdout in [DIRTY.as_bytes(), b""] {
            let err = parse_shfmt(stdout, stderr, Some(1i32), &["bad.sh", "run.sh"])
                .expect_err("bad.sh was not checked")
                .to_string();
            assert!(err.contains("bad.sh:1:10: `then` must be"), "{err}");
        }
    }
}
