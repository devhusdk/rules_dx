//! Parser for ty output.

use quality_adapter::ToolSeverity;
use quality_adapter::parsers::common::{
    FileFinding, ParseError, finding, lines, located, missing, require_findings,
};
use quality_adapter::{ColumnEncoding, TextPosition};

fn ty_diagnostic<'input>(
    line: &'input str,
    files: &[&'input str],
) -> Result<(&'input str, u64, u64, ToolSeverity, &'input str, String), ParseError> {
    const TOOL: &str = "ty";
    let (path, rest) = located(TOOL, line, files)?;
    let mut parts = rest.splitn(3, ':');
    let (line_text, column_text, tail) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    if path.is_empty() || tail.is_empty() {
        return Err(missing(TOOL, "diagnostic", line));
    }
    let (line_no, column) = (line_text.parse::<u64>(), column_text.parse::<u64>());
    let after_space = tail
        .strip_prefix(' ')
        .ok_or_else(|| missing(TOOL, "diagnostic", line))?;
    let (severity_text, after_severity) = after_space
        .split_once('[')
        .ok_or_else(|| missing(TOOL, "diagnostic", line))?;
    let (rule, message) = after_severity
        .split_once(']')
        .ok_or_else(|| missing(TOOL, "diagnostic", line))?;
    let severity = match severity_text {
        "error" => ToolSeverity::Error,
        "warning" => ToolSeverity::Warning,
        _ => {
            return Err(ParseError::Shape {
                detail: format!("unknown severity in {line:?}"),
                tool: TOOL,
            });
        }
    };
    let text = message.strip_prefix(' ').unwrap_or(message);
    match (
        path.is_empty(),
        line_no,
        column,
        rule.is_empty(),
        text.is_empty(),
    ) {
        (false, Ok(row), Ok(col), false, false) if row >= 1 && col >= 1 => {
            Ok((path, row, col, severity, rule, text.to_owned()))
        }
        _ => Err(ParseError::Shape {
            detail: format!("malformed diagnostic: {line:?}"),
            tool: TOOL,
        }),
    }
}

/// Parses ty.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_ty(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "ty";
    let mut findings = Vec::new();
    for line in lines(TOOL, stdout)? {
        if line == "All checks passed!" {
            continue;
        }
        if line.starts_with("Found ")
            && (line.ends_with("diagnostic") || line.ends_with("diagnostics"))
        {
            continue;
        }
        let (path, line_no, column, severity, rule, message) = ty_diagnostic(line, files)?;
        findings.push(finding(
            TOOL,
            path,
            rule.to_owned(),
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
    use quality_adapter::TextPosition;

    #[test]
    fn ty_reports_concise_diagnostics() {
        let stdout = concat!(
            "/s/dirty.py:1:10: error[invalid-assignment] Object of type `Literal[\"hello\"]` is not assignable to `int`\n",
            "Found 1 diagnostic\n",
        );
        let findings = parse_ty(stdout.as_bytes(), Some(1i32), &["/s/dirty.py"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/dirty.py");
        assert_eq!(findings[0].finding.tool_id, "ty");
        assert_eq!(findings[0].finding.rule_id, "invalid-assignment");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(
            (findings[0].finding.start, findings[0].finding.end),
            (
                TextPosition {
                    line: 1,
                    column: 10
                },
                None
            )
        );
        let suggestions = &findings[0].finding.suggestions;
        assert!(suggestions.is_empty(), "{suggestions:?}");
        let clean =
            parse_ty(b"All checks passed!\n", Some(0i32), &["/s/dirty.py"]).expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_ty(b"All checks passed!\n", Some(1i32), &["/s/dirty.py"])
                .err()
                .is_some()
        );
        assert!(
            parse_ty(b"garbage\n", Some(1i32), &["/s/dirty.py"])
                .err()
                .is_some()
        );
        assert!(
            parse_ty(stdout.as_bytes(), Some(1i32), &["/s/other.py"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn ty_survives_colons_inside_the_message() {
        let stdout = concat!(
            "core/quality/testdata/real_dirty.py:22:18: error[invalid-argument-type] Argument to function `add` is incorrect: Expected `int`, found `Literal[\"two\"]`\n",
            "Found 1 diagnostic\n",
        );
        let findings = parse_ty(
            stdout.as_bytes(),
            Some(1i32),
            &["core/quality/testdata/real_dirty.py"],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "invalid-argument-type");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(
            (findings[0].finding.start, findings[0].finding.end),
            (
                TextPosition {
                    line: 22,
                    column: 18
                },
                None
            )
        );
    }

    #[test]
    fn ty_grammar_mismatches_are_fail_closed() {
        assert!(
            parse_ty(b"/s/a.py:1:1: info[rule] msg\n", Some(1i32), &["/s/a.py"])
                .err()
                .is_some()
        );
        assert!(
            parse_ty(b"/s/a.py:0:1: error[rule] msg\n", Some(1i32), &["/s/a.py"])
                .err()
                .is_some()
        );
        assert!(parse_ty(&[0xff], Some(1i32), &["/s/a.py"]).err().is_some());
    }

    #[test]
    fn ty_reads_drive_rooted_paths() {
        let file = "C:\\tmp\\a.py";
        let findings = parse_ty(
            "C:\\tmp\\a.py:3:1: error[invalid-assignment] bad\n".as_bytes(),
            Some(1i32),
            &[file],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, file);
        assert_eq!(findings[0].finding.start.line, 3);
        assert_eq!(findings[0].finding.start.column, 1);
    }
}
