use core::num::NonZeroU64;
use quality_finding::common::{FileFinding, ParseError, as_text, code_name, finding};
use quality_finding::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "asciidoctor";
const RULE_ID: &str = "asciidoctor/lint";

#[inline]
pub fn parse_asciidoctor(
    stderr: &[u8],
    code: Option<i32>,
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    let findings: Vec<FileFinding> = as_text(TOOL, stderr)?
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| diagnostic(line, file))
        .collect::<Result<_, _>>()?;
    match (code, findings.len()) {
        (Some(0), 0) | (Some(1), 1..) => Ok(findings),
        (_, count) => Err(ParseError::shape(
            TOOL,
            format!("exit {} with {count} diagnostics", code_name(code)),
        )),
    }
}

fn diagnostic(line: &str, file: &str) -> Result<FileFinding, ParseError> {
    let (severity, text) = line
        .strip_prefix("asciidoctor: ")
        .and_then(|rest| rest.split_once(": "))
        .and_then(|(level, text)| Some((severity(level)?, text)))
        .ok_or_else(|| ParseError::shape(TOOL, format!("not a diagnostic: {line}")))?;
    let (row, message) = located(text, file).unwrap_or((1, text));
    Ok(finding(
        TOOL,
        file,
        RULE_ID.to_owned(),
        message.to_owned(),
        severity,
        TextPosition {
            line: row,
            column: 1,
        },
        ColumnEncoding::Scalars,
    ))
}

fn severity(level: &str) -> Option<ToolSeverity> {
    match level {
        "WARNING" => Some(ToolSeverity::Warning),
        "ERROR" | "FAILED" => Some(ToolSeverity::Error),
        _ => None,
    }
}

fn located<'text>(text: &'text str, file: &str) -> Option<(u64, &'text str)> {
    let name = file.rsplit(['/', '\\']).next()?;
    let (row, message) = text
        .strip_prefix(name)?
        .strip_prefix(": line ")?
        .split_once(": ")?;
    let row: NonZeroU64 = row.parse().ok()?;
    Some((row.get(), message))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "/s/docs/guide.adoc";

    fn parse(stderr: &str, code: i32) -> Result<Vec<FileFinding>, ParseError> {
        parse_asciidoctor(stderr.as_bytes(), Some(code), FILE)
    }

    #[test]
    fn asciidoctor_clean_is_empty() {
        let actual = parse("", 0).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn asciidoctor_reports_the_line_and_severity_of_each_diagnostic() {
        for (file, stderr, severity, line, message) in [
            (
                FILE,
                "asciidoctor: WARNING: guide.adoc: line 5: section title out of sequence: expected level 2, got level 3\n",
                ToolSeverity::Warning,
                5,
                "section title out of sequence: expected level 2, got level 3",
            ),
            (
                "C:\\s\\guide.adoc",
                "asciidoctor: ERROR: guide.adoc: line 10: dropping cells from incomplete row detected end of table\r\n",
                ToolSeverity::Error,
                10,
                "dropping cells from incomplete row detected end of table",
            ),
            (
                FILE,
                "asciidoctor: FAILED: guide.adoc: line 2: boom\n",
                ToolSeverity::Error,
                2,
                "boom",
            ),
            (
                FILE,
                "asciidoctor: WARNING: invalid footnote reference: nope\n",
                ToolSeverity::Warning,
                1,
                "invalid footnote reference: nope",
            ),
            (
                FILE,
                "asciidoctor: WARNING: part.adoc: line 4: unterminated listing block\n",
                ToolSeverity::Warning,
                1,
                "part.adoc: line 4: unterminated listing block",
            ),
        ] {
            let found = parse_asciidoctor(stderr.as_bytes(), Some(1i32), file).expect("parsed");
            assert_eq!(found.len(), 1, "{stderr}");
            assert_eq!(found[0].file, file);
            assert_eq!(found[0].finding.rule_id, "asciidoctor/lint");
            assert_eq!(found[0].finding.severity, severity, "{stderr}");
            assert_eq!(found[0].finding.start, TextPosition { line, column: 1 });
            assert_eq!(found[0].finding.message, message);
        }
    }

    #[test]
    fn asciidoctor_fails_closed() {
        let warning = "asciidoctor: WARNING: guide.adoc: line 3: unterminated listing block\n";
        for (stderr, code) in [
            (String::new(), Some(1i32)),
            (String::new(), Some(2i32)),
            (String::new(), None),
            (warning.to_owned(), Some(0i32)),
            (warning.to_owned(), None),
            (format!("{warning}Error: boom\n"), Some(1i32)),
            ("asciidoctor: NOTICE: hello\n".to_owned(), Some(1i32)),
        ] {
            let parsed = parse_asciidoctor(stderr.as_bytes(), code, FILE);
            assert!(parsed.err().is_some(), "{stderr:?} {code:?}");
        }
    }
}
