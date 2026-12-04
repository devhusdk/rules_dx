//! Parser for scalafmt output.

use std::path::Path;

use super::common::{FileFinding, ParseError, Spelling, code_name, listed_paths};

/// Parses scalafmt.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_scalafmt(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
    cwd: &Path,
) -> Result<Vec<FileFinding>, ParseError> {
    match code {
        Some(0 | 1) => listed_paths("scalafmt", stdout, code, files, &[], Spelling::Below(cwd))
            .and_then(|findings| {
                if code == Some(0_i32) && !findings.is_empty() {
                    Err(ParseError::Shape {
                        tool: "scalafmt",
                        detail: "exit 0 with listed files".to_owned(),
                    })
                } else {
                    Ok(findings)
                }
            }),
        other => {
            let text = String::from_utf8_lossy(stderr);
            let lines: Vec<&str> = text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .take(5)
                .collect();
            let mut detail = format!("exit {} (a parse, file or config error)", code_name(other));
            if !lines.is_empty() {
                detail.push_str(": ");
                detail.push_str(&lines.join("; "));
            }
            Err(ParseError::Shape {
                tool: "scalafmt",
                detail,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> &'static Path {
        Path::new("/tmp/dx-scratch")
    }

    fn files() -> [&'static str; 2] {
        [
            "/tmp/dx-scratch/app/Dirty.scala",
            "/tmp/dx-scratch/app/Other.scala",
        ]
    }

    #[test]
    fn scalafmt_lists_dirty_files_below_its_working_directory() {
        let findings = parse_scalafmt(
            b"app/Dirty.scala\napp/Other.scala\n",
            b"",
            Some(1_i32),
            &files(),
            scratch(),
        )
        .expect("parsed");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, "/tmp/dx-scratch/app/Dirty.scala");
        assert_eq!(findings[1].file, "/tmp/dx-scratch/app/Other.scala");
        assert_eq!(findings[0].finding.message, "file is not formatted");
    }

    #[test]
    fn scalafmt_clean_run_lists_nothing() {
        let clean = parse_scalafmt(b"", b"", Some(0_i32), &files(), scratch()).expect("clean");
        assert!(clean.is_empty(), "{clean:?}");
    }

    #[test]
    fn scalafmt_parse_error_exit_is_never_clean() {
        let err =
            parse_scalafmt(b"", b"", Some(2_i32), &files(), scratch()).expect_err("parse error");
        assert!(err.to_string().contains("exit 2"));
        assert!(
            parse_scalafmt(b"app/Dirty.scala\n", b"", Some(3_i32), &files(), scratch())
                .err()
                .is_some()
        );
    }

    #[test]
    fn scalafmt_failure_carries_stderr() {
        let err = parse_scalafmt(
            b"",
            b"E.scala:3: error: illegal start of simple expression\n",
            Some(2_i32),
            &files(),
            scratch(),
        )
        .expect_err("parse error");
        assert!(err.to_string().contains("E.scala:3: error: illegal start"));
        let err = parse_scalafmt(
            b"",
            b"add version = 3.11.5\n",
            Some(16_i32),
            &files(),
            scratch(),
        )
        .expect_err("config error");
        assert!(err.to_string().contains("add version = 3.11.5"));
    }

    #[test]
    fn scalafmt_config_and_missing_file_exits_are_errors() {
        assert!(
            parse_scalafmt(b"", b"", Some(16_i32), &files(), scratch())
                .err()
                .is_some()
        );
        assert!(
            parse_scalafmt(b"", b"", Some(8_i32), &files(), scratch())
                .err()
                .is_some()
        );
        assert!(
            parse_scalafmt(b"", b"", None, &files(), scratch())
                .err()
                .is_some()
        );
    }

    #[test]
    fn scalafmt_rejects_inconsistent_output() {
        assert!(
            parse_scalafmt(b"", b"", Some(1_i32), &files(), scratch())
                .err()
                .is_some()
        );
        assert!(
            parse_scalafmt(b"app/Dirty.scala\n", b"", Some(0_i32), &files(), scratch())
                .err()
                .is_some()
        );
        assert!(
            parse_scalafmt(
                b"app/Unknown.scala\n",
                b"",
                Some(1_i32),
                &files(),
                scratch()
            )
            .err()
            .is_some()
        );
        assert!(
            parse_scalafmt(&[0xff], b"", Some(1_i32), &files(), scratch())
                .err()
                .is_some()
        );
    }
}
