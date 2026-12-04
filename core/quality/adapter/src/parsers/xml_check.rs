//! Parser for xml check output.

use super::common::{FileFinding, ParseError, check_output_size, code_name, known, point};
use crate::xml_check::{RULES, XmlFinding};
use crate::{ColumnEncoding, Finding, ToolSeverity};

const TOOL: &str = "xml_check";

/// Parses xml check.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_xml_check(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    check_output_size(TOOL, stdout)?;
    if code != Some(0_i32) {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {}: findings exist only on exit 0", code_name(code)),
        ));
    }
    let text = std::str::from_utf8(stdout)
        .map_err(|err| ParseError::shape(TOOL, format!("stdout is not UTF-8: {err}")))?;
    let mut findings = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let parsed: XmlFinding = serde_json::from_str(line).map_err(|err| ParseError::Json {
            tool: TOOL,
            detail: err.to_string(),
        })?;
        if !RULES.contains(&parsed.rule.as_str()) {
            return Err(ParseError::shape(
                TOOL,
                format!("unknown rule {:?}", parsed.rule),
            ));
        }
        if parsed.line == 0 || parsed.column == 0 || parsed.message.is_empty() {
            return Err(ParseError::shape(
                TOOL,
                format!("malformed finding: {line}"),
            ));
        }
        let checked = known(TOOL, files, &parsed.path)?;
        let (start, end) = point(parsed.line, parsed.column);
        findings.push(FileFinding {
            file: checked.to_owned(),
            finding: Finding {
                tool_id: TOOL.to_owned(),
                rule_id: parsed.rule,
                message: parsed.message,
                severity: ToolSeverity::Error,
                start,
                end,
                suggestions: Vec::new(),
                encoding: ColumnEncoding::Scalars,
                related: Vec::new(),
            },
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextPosition;

    const FILES: [&str; 3] = ["/s/xml/a.xml", "/s/xml/b.xml", "C:\\s\\xml\\c.xml"];

    #[test]
    fn xml_check_is_clean_on_exit_zero_and_empty_stdout() {
        let actual = parse_xml_check(b"", Some(0_i32), &FILES).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn xml_check_reads_each_finding_line() {
        let stdout = concat!(
            "{\"path\":\"/s/xml/a.xml\",\"line\":3,\"column\":1,\"rule\":\"syntax\",\"message\":\"m\"}\n",
            "{\"path\":\"C:\\\\s\\\\xml\\\\c.xml\",\"line\":1,\"column\":4,\"rule\":\"namespace\",\"message\":\"n\"}\r\n",
        );
        let found = parse_xml_check(stdout.as_bytes(), Some(0_i32), &FILES).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].file, "/s/xml/a.xml");
        assert_eq!(found[0].finding.tool_id, "xml_check");
        assert_eq!(found[0].finding.rule_id, "syntax");
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
        assert_eq!(found[0].finding.start, TextPosition { line: 3, column: 1 });
        assert_eq!(found[1].file, "C:\\s\\xml\\c.xml");
        assert_eq!(found[1].finding.start, TextPosition { line: 1, column: 4 });
    }

    #[test]
    fn xml_check_fails_closed() {
        let good = "{\"path\":\"/s/xml/a.xml\",\"line\":1,\"column\":1,\"rule\":\"syntax\",\"message\":\"m\"}";
        assert!(
            parse_xml_check(good.as_bytes(), Some(0_i32), &FILES)
                .ok()
                .is_some()
        );
        for code in [None, Some(1_i32), Some(2_i32)] {
            assert!(
                parse_xml_check(good.as_bytes(), code, &FILES)
                    .err()
                    .is_some()
            );
            assert!(parse_xml_check(b"", code, &FILES).err().is_some());
        }
        for line in [
            "{nope",
            "{\"path\":\"/s/other.xml\",\"line\":1,\"column\":1,\"rule\":\"syntax\",\"message\":\"m\"}",
            "{\"path\":\"/s/xml/a.xml\",\"line\":1,\"column\":1,\"rule\":\"parser\",\"message\":\"m\"}",
            "{\"path\":\"/s/xml/a.xml\",\"line\":0,\"column\":1,\"rule\":\"syntax\",\"message\":\"m\"}",
            "{\"path\":\"/s/xml/a.xml\",\"line\":1,\"column\":0,\"rule\":\"syntax\",\"message\":\"m\"}",
            "{\"path\":\"/s/xml/a.xml\",\"line\":1,\"column\":1,\"rule\":\"syntax\",\"message\":\"\"}",
            "{\"path\":\"/s/xml/a.xml\",\"line\":1,\"column\":1,\"rule\":\"syntax\"}",
            "{\"path\":\"/s/xml/a.xml\",\"line\":1,\"column\":1,\"rule\":\"syntax\",\"message\":\"m\",\"x\":1}",
        ] {
            assert!(
                parse_xml_check(line.as_bytes(), Some(0_i32), &FILES)
                    .err()
                    .is_some(),
                "{line}"
            );
        }
        assert!(
            parse_xml_check(&[0xff, 0xfe], Some(0_i32), &FILES)
                .err()
                .is_some()
        );
    }
}
