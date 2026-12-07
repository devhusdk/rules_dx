//! Parser for shellcheck output.

use quality_adapter::ToolSeverity;
use quality_adapter::parsers::common::{
    FileFinding, ParseError, columned, finding, lines, located, missing, require_findings,
};
use quality_adapter::{ColumnEncoding, TextPosition};

/// Parses shellcheck.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_shellcheck(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "shellcheck";
    let mut findings = Vec::new();
    for line in lines(TOOL, stdout)? {
        let (file, rest) = located(TOOL, line, files)?;
        let (line_no, column, tail) = columned(TOOL, line, rest)?;
        let (level, detail) = tail
            .split_once(':')
            .ok_or_else(|| missing(TOOL, "level", line))?;
        let severity = match level.trim() {
            "error" => ToolSeverity::Error,
            "warning" | "info" | "note" | "style" => ToolSeverity::Warning,
            _ => return Err(missing(TOOL, "level", line)),
        };
        let text = detail.trim();
        let (message, rule_id) = match text.rsplit_once('[').and_then(|(message, rule)| {
            rule.strip_suffix(']')
                .map(|rule| (message.trim().to_owned(), rule.trim().to_owned()))
        }) {
            Some((message, rule)) if !message.is_empty() && !rule.is_empty() => (message, rule),
            _ => (text.to_owned(), String::new()),
        };
        if message.is_empty() {
            return Err(missing(TOOL, "message", line));
        }
        findings.push(finding(
            TOOL,
            file,
            rule_id,
            message,
            severity,
            TextPosition {
                line: line_no,
                column,
            },
            ColumnEncoding::Scalars,
        ));
    }
    require_findings(TOOL, &findings, code)?;
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DIRTY: &str = "run.sh:3:1: warning: Double quote to prevent globbing [SC2086]\n";
    #[test]
    fn shellcheck_reports_gcc_lines() {
        let findings = parse_shellcheck(DIRTY.as_bytes(), Some(1i32), &["run.sh"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "SC2086");
        let clean = parse_shellcheck(b"", Some(0i32), &["run.sh"]).expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_shellcheck(b"", Some(1i32), &["run.sh"])
                .err()
                .is_some()
        );
        assert!(
            parse_shellcheck(DIRTY.as_bytes(), Some(1i32), &["other.sh"])
                .err()
                .is_some()
        );
        assert!(
            parse_shellcheck(&[0xff], Some(1i32), &["x"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn shellcheck_reads_drive_rooted_paths() {
        let file = "C:\\tmp\\a.sh";
        let findings = parse_shellcheck(
            "C:\\tmp\\a.sh:3:1: warning: Double quote to prevent globbing [SC2086]\n".as_bytes(),
            Some(1i32),
            &[file],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, file);
        assert_eq!(findings[0].finding.start.line, 3);
        assert_eq!(findings[0].finding.start.column, 1);
    }

    #[test]
    fn shellcheck_info_and_style_are_warnings() {
        let text = "a.sh:1:1: info: Use x [SC2001]\na.sh:2:1: style: Use y [SC2250]\na.sh:3:1: error: Bad [SC1000]\n";
        let findings = parse_shellcheck(text.as_bytes(), Some(1i32), &["a.sh"]).expect("parsed");
        let levels: Vec<_> = findings
            .iter()
            .map(|entry| entry.finding.severity)
            .collect();
        assert_eq!(
            levels,
            [
                ToolSeverity::Warning,
                ToolSeverity::Warning,
                ToolSeverity::Error
            ]
        );
    }
}
