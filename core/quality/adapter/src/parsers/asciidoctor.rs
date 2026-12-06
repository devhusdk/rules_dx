//! Parser for asciidoctor diagnostics.

use super::common::{FileFinding, ParseError, as_text, code_name, finding};
use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

const TOOL: &str = "asciidoctor";

const PREFIX: &str = "asciidoctor: ";

/// Parses asciidoctor.
///
/// # Errors
///
/// Returns an error when the exit code and the diagnostics disagree or the input is not text.
#[inline]
pub fn parse_asciidoctor(
    stderr: &[u8],
    code: Option<i32>,
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, stderr)?;
    let findings: Vec<FileFinding> = text
        .lines()
        .filter_map(|line| line.strip_prefix(PREFIX))
        .map(|line| diagnostic(line, file))
        .collect::<Result<_, _>>()?;
    match (code, findings.is_empty()) {
        (Some(0), true) => Ok(findings),
        (Some(1), false) => Ok(findings),
        _ => Err(ParseError::shape(
            TOOL,
            format!(
                "exit {} with {} diagnostics",
                code_name(code),
                findings.len()
            ),
        )),
    }
}

fn diagnostic(line: &str, file: &str) -> Result<FileFinding, ParseError> {
    let (level, rest) = line
        .split_once(": ")
        .ok_or_else(|| ParseError::shape(TOOL, format!("malformed diagnostic: {line}")))?;
    let severity = match level {
        "INFO" => ToolSeverity::Info,
        "WARNING" => ToolSeverity::Warning,
        "ERROR" | "FATAL" => ToolSeverity::Error,
        _ => {
            return Err(ParseError::shape(
                TOOL,
                format!("unknown level {level}: {line}"),
            ));
        }
    };
    let (row, message) = located(rest).unwrap_or((1, rest.to_owned()));
    Ok(finding(
        TOOL,
        file,
        level.to_owned(),
        message,
        severity,
        TextPosition {
            line: row,
            column: 1,
        },
        ColumnEncoding::Utf8,
    ))
}

fn located(rest: &str) -> Option<(u64, String)> {
    let (origin, tail) = rest.split_once(": line ")?;
    let (number, message) = tail.split_once(": ")?;
    let row = number.parse().ok()?;
    Some((row, format!("{origin}: {message}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "/s/docs/guide.adoc";

    #[test]
    fn asciidoctor_is_clean_on_exit_zero_with_no_diagnostics() {
        let actual = parse_asciidoctor(b"", Some(0i32), FILE).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn asciidoctor_locates_each_diagnostic_on_the_document() {
        let stderr = b"asciidoctor: WARNING: guide.adoc: line 9: section title out of sequence\nasciidoctor: ERROR: guide.adoc: line 13: dropping cells\nasciidoctor: INFO: possible invalid reference: missing\n";
        let findings = parse_asciidoctor(stderr, Some(1i32), FILE).expect("parsed");
        assert_eq!(findings.len(), 3);
        assert!(findings.iter().all(|found| found.file == FILE));
        assert_eq!(findings[0].finding.start.line, 9);
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(
            findings[0].finding.message,
            "guide.adoc: section title out of sequence"
        );
        assert_eq!(findings[1].finding.start.line, 13);
        assert_eq!(findings[1].finding.severity, ToolSeverity::Error);
        assert_eq!(findings[2].finding.start.line, 1);
        assert_eq!(findings[2].finding.severity, ToolSeverity::Info);
        assert_eq!(findings[2].finding.message, "possible invalid reference: missing");
    }

    #[test]
    fn asciidoctor_ignores_lines_that_are_not_diagnostics() {
        let stderr = b"converting file guide.adoc\nasciidoctor: WARNING: guide.adoc: line 2: x\n";
        let findings = parse_asciidoctor(stderr, Some(1i32), FILE).expect("parsed");
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn asciidoctor_fails_closed() {
        let warning = b"asciidoctor: WARNING: guide.adoc: line 2: x\n";
        assert!(parse_asciidoctor(warning, Some(0i32), FILE).is_err());
        assert!(parse_asciidoctor(b"", Some(1i32), FILE).is_err());
        assert!(parse_asciidoctor(b"Error: ENOENT\n", Some(1i32), FILE).is_err());
        assert!(parse_asciidoctor(b"", None, FILE).is_err());
        assert!(parse_asciidoctor(b"asciidoctor: NOTICE: x\n", Some(1i32), FILE).is_err());
        assert!(parse_asciidoctor(b"\xff", Some(0i32), FILE).is_err());
    }
}
