//! Parser for tinymist output.

use quality_finding::common::{
    FileFinding, ParseError, as_text, code_name, finding, known_spelled,
};
use quality_finding::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "tinymist";
const RULE_ID: &str = "tinymist/lint";

struct Diagnostic<'input> {
    column: u64,
    line: u64,
    message: &'input str,
    path: &'input str,
    severity: ToolSeverity,
}

/// Parses tinymist.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_tinymist(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let stdout_text = as_text(TOOL, stdout)?;
    let stderr_text = as_text(TOOL, stderr)?;
    if stdout_text.contains('\u{1b}') || stderr_text.contains('\u{1b}') {
        return Err(ParseError::shape(TOOL, "unexpected ANSI escape in output"));
    }
    let mut findings: Vec<FileFinding> = Vec::new();
    let mut lines = 0usize;
    for raw in stdout_text.lines().chain(stderr_text.lines()) {
        let line = raw.trim_end();
        if line.is_empty() {
            continue;
        }
        lines += 1usize;
        let diagnostic = split_diagnostic(line).ok_or_else(|| {
            ParseError::shape(TOOL, format!("line outside the short format: {line}"))
        })?;
        let Ok(file) = known_spelled(TOOL, files, diagnostic.path) else {
            continue;
        };
        let found = finding(
            TOOL,
            file,
            RULE_ID.to_owned(),
            diagnostic.message.to_owned(),
            diagnostic.severity,
            TextPosition {
                line: diagnostic.line,
                column: diagnostic.column,
            },
            ColumnEncoding::Scalars,
        );
        if !findings.contains(&found) {
            findings.push(found);
        }
    }
    match (code, lines) {
        (Some(0), 0) | (Some(1), 1..) => Ok(findings),
        (Some(0), _) => Err(ParseError::shape(TOOL, "exit 0 with diagnostics")),
        (Some(1), 0) => Err(ParseError::shape(TOOL, "exit 1 without diagnostics")),
        _ => Err(ParseError::shape(
            TOOL,
            format!("unexpected exit {} (want 0 or 1)", code_name(code)),
        )),
    }
}

fn split_diagnostic(text: &str) -> Option<Diagnostic<'_>> {
    text.match_indices(':').find_map(|(at, _)| {
        let rest = text.get(at + 1..)?;
        let (line_text, after_line) = rest.split_once(':')?;
        let (column_text, after_column) = after_line.split_once(": ")?;
        let (severity_text, message) = after_column.split_once(": ")?;
        let severity = match severity_text {
            "error" => ToolSeverity::Error,
            "warning" => ToolSeverity::Warning,
            "hint" | "info" | "note" => ToolSeverity::Info,
            _ => return None,
        };
        let line: u64 = line_text.parse().ok().filter(|value| *value > 0)?;
        let column: u64 = column_text.parse::<u64>().ok()?.checked_add(1)?;
        Some(Diagnostic {
            column,
            line,
            message,
            path: text.get(..at)?,
            severity,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 1] = ["/s/a.typ"];

    fn parse(stderr: &str, code: i32) -> Result<Vec<FileFinding>, ParseError> {
        parse_tinymist(b"", stderr.as_bytes(), Some(code), &FILES)
    }

    #[test]
    fn tinymist_clean_is_empty() {
        let actual = parse("", 0).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn tinymist_reports_errors_and_warnings_once() {
        let findings = parse(
            "/s/a.typ:2:0: error: unknown variable: x\n/s/a.typ:6:16: warning: unknown font family: nope\n/s/a.typ:6:16: warning: unknown font family: nope\n",
            1,
        )
        .expect("parsed");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, "/s/a.typ");
        assert_eq!(findings[0].finding.rule_id, "tinymist/lint");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(findings[0].finding.message, "unknown variable: x");
        assert_eq!(
            findings[0].finding.start,
            TextPosition { line: 2, column: 1 }
        );
        assert_eq!(findings[1].finding.severity, ToolSeverity::Warning);
    }

    #[test]
    fn tinymist_accepts_windows_paths() {
        let files = ["C:\\s\\a.typ"];
        let out = parse_tinymist(
            b"",
            b"C:\\s\\a.typ:1:2: error: bad: thing\n",
            Some(1i32),
            &files,
        )
        .expect("parsed");
        assert_eq!(out[0].finding.message, "bad: thing");
    }

    #[test]
    fn tinymist_drops_files_that_were_not_passed() {
        let out = parse("/s/lib.typ:1:1: error: bad\n", 1).expect("parsed");
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn tinymist_fails_closed() {
        assert!(parse("", 1).err().is_some());
        assert!(parse("/s/a.typ:1:1: error: bad\n", 0).err().is_some());
        assert!(parse("", 2).err().is_some());
        assert!(parse_tinymist(b"", b"", None, &FILES).err().is_some());
        assert!(
            parse("error: file not found (searched at /s/b.typ)\n", 1)
                .err()
                .is_some()
        );
        assert!(parse("/s/a.typ:0:0: error: bad\n", 1).err().is_some());
        assert!(
            parse("\u{1b}[31m/s/a.typ:1:1: error: bad\n", 1)
                .err()
                .is_some()
        );
    }
}
