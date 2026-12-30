use quality_finding::common::{
    DiffExit, FileFinding, ParseError, code_name, diff_format, excerpt, finding, known_native,
};
use quality_finding::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "shfmt";

#[inline]
pub fn parse_shfmt(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let errors = String::from_utf8_lossy(stderr);
    if errors.trim().is_empty() {
        return diff_format(TOOL, stdout, code, files, DiffExit::ZeroOrOne);
    }
    let unexpected = || {
        ParseError::shape(
            TOOL,
            format!("exit {}: {}", code_name(code), excerpt(&errors)),
        )
    };
    if code != Some(1) {
        return Err(unexpected());
    }
    let mut findings = if stdout.is_empty() {
        Vec::new()
    } else {
        diff_format(TOOL, stdout, code, files, DiffExit::ZeroOrOne)?
    };
    for line in errors.lines().filter(|line| !line.trim().is_empty()) {
        let (path, position, message) = syntax_error(line).ok_or_else(unexpected)?;
        findings.push(finding(
            TOOL,
            known_native(TOOL, files, path)?,
            "parse_error".to_owned(),
            message.to_owned(),
            ToolSeverity::Error,
            position,
            ColumnEncoding::Utf8,
        ));
    }
    Ok(findings)
}

fn syntax_error(line: &str) -> Option<(&str, TextPosition, &str)> {
    line.match_indices(": ").find_map(|(at, separator)| {
        let mut head = line.get(..at)?.rsplitn(3, ':');
        let column = head.next()?.parse().ok()?;
        let row = head.next()?.parse().ok()?;
        let path = head.next()?;
        let message = line.get(at + separator.len()..)?;
        Some((path, TextPosition { line: row, column }, message))
    })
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
    fn shfmt_reports_a_syntax_error_beside_the_diff_of_another_file() {
        let stderr = b"bad.sh:1:10: `then` must be followed by: a statement list\n";
        let findings = parse_shfmt(DIRTY.as_bytes(), stderr, Some(1i32), &["bad.sh", "run.sh"])
            .expect("parsed");
        let seen: Vec<_> = findings
            .iter()
            .map(|found| (found.file.as_str(), found.finding.severity))
            .collect();
        assert_eq!(
            seen,
            [
                ("run.sh", ToolSeverity::Warning),
                ("bad.sh", ToolSeverity::Error)
            ]
        );
        assert_eq!(findings[1].finding.start.column, 10);
        assert_eq!(
            findings[1].finding.message,
            "`then` must be followed by: a statement list"
        );
    }

    #[test]
    fn shfmt_rejects_stderr_that_is_not_a_located_syntax_error() {
        for (stderr, code) in [
            (&b"open bad.sh: permission denied\n"[..], Some(1i32)),
            (&b"bad.sh:1:10: broken\n"[..], Some(2i32)),
            (&b"other.sh:1:10: broken\n"[..], Some(1i32)),
        ] {
            drop(parse_shfmt(b"", stderr, code, &["bad.sh"]).expect_err("not a syntax error"));
        }
    }
}
