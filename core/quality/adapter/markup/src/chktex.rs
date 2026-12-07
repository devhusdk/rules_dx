//! Parser for chktex output.

use quality_finding::ToolSeverity;
use quality_finding::{ColumnEncoding, TextPosition};

use quality_finding::common::{
    FileFinding, ParseError, as_text, code_name, finding, located, missing,
};

const TOOL: &str = "chktex";
const UNREADABLE: &str = "Unable to open the TeX file";
const FIELDS: usize = 6;

/// Parses chktex.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_chktex(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    if files.len() != 1 {
        return Err(ParseError::shape(
            TOOL,
            format!("expected one checked file, got {}", files.len()),
        ));
    }
    let diagnostics = as_text(TOOL, stderr)?;
    if let Some(line) = diagnostics
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
    {
        if line.contains(UNREADABLE) {
            return Err(ParseError::Incomplete {
                detail: line.to_owned(),
                tool: TOOL,
            });
        }
        return Err(ParseError::shape(
            TOOL,
            format!("unexpected stderr: {line}"),
        ));
    }
    let mut out = Vec::new();
    let mut worst = 0i32;
    for line in as_text(TOOL, stdout)?
        .lines()
        .filter(|line| !line.trim().is_empty())
    {
        let (found, level) = diagnostic(line, files)?;
        worst = worst.max(level);
        out.push(found);
    }
    if code == Some(worst) {
        Ok(out)
    } else {
        Err(ParseError::shape(
            TOOL,
            format!(
                "exit {} (want {worst} for the printed diagnostics)",
                code_name(code)
            ),
        ))
    }
}

fn diagnostic(line: &str, files: &[&str]) -> Result<(FileFinding, i32), ParseError> {
    let (file, rest) = located(TOOL, line, files)?;
    let fields: Vec<&str> = rest.splitn(FIELDS, ':').collect();
    let &[row_text, column_text, length_text, kind, rule, message_text] = fields.as_slice() else {
        return Err(missing(TOOL, "diagnostic", line));
    };
    let number = |text: &str, least: u64| match text.parse::<u64>() {
        Ok(value) if value >= least => Ok(value),
        _ => Err(missing(TOOL, "position", line)),
    };
    let row = number(row_text, 1)?;
    let column = number(column_text, 1)?;
    let length = number(length_text, 0)?;
    let (severity, level) = match kind {
        "Error" => (ToolSeverity::Error, 3i32),
        "Warning" => (ToolSeverity::Warning, 2i32),
        "Message" => (ToolSeverity::Warning, 0i32),
        _ => return Err(missing(TOOL, "kind", line)),
    };
    let message = message_text.trim();
    if rule.is_empty() || message.is_empty() {
        return Err(missing(TOOL, "diagnostic", line));
    }
    let mut found = finding(
        TOOL,
        file,
        rule.to_owned(),
        message.to_owned(),
        severity,
        TextPosition { line: row, column },
        ColumnEncoding::Utf8,
    );
    if length > 0 {
        found.finding.end = Some(TextPosition {
            line: row,
            column: column + length,
        });
    }
    Ok((found, level))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quality_commands::commands::CHKTEX_FORMAT;

    const FILES: [&str; 1] = ["/s/doc/a.tex"];
    const WARN: &str = "/s/doc/a.tex:3:5:2:Warning:24:Delete this space: it is odd.\n";
    const ERR: &str = "/s/doc/a.tex:1:1:0:Error:11:Bad thing\n";
    const NOTE: &str = "/s/doc/a.tex:2:1:0:Message:1:Note\n";

    fn run(stdout: &str, stderr: &str, code: Option<i32>) -> Result<Vec<FileFinding>, ParseError> {
        parse_chktex(stdout.as_bytes(), stderr.as_bytes(), code, &FILES)
    }

    #[test]
    fn the_format_matches_the_parser_grammar() {
        assert_eq!(CHKTEX_FORMAT.split(':').count(), FIELDS + 1);
        assert!(CHKTEX_FORMAT.ends_with('\n'));
        assert!(!CHKTEX_FORMAT.contains("\\n"));
    }

    #[test]
    fn chktex_clean_run() {
        let actual = run("", "", Some(0i32)).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn chktex_warning_keeps_rule_position_end_and_colons() {
        let found = run(WARN, "", Some(2i32)).expect("parsed");
        assert_eq!(found.len(), 1);
        let item = &found[0].finding;
        assert_eq!(found[0].file, "/s/doc/a.tex");
        assert_eq!(item.rule_id, "24");
        assert_eq!(item.severity, ToolSeverity::Warning);
        assert_eq!((item.start.line, item.start.column), (3, 5));
        assert_eq!(item.end, Some(TextPosition { line: 3, column: 7 }));
        assert_eq!(item.encoding, ColumnEncoding::Utf8);
        assert_eq!(item.message, "Delete this space: it is odd.");
    }

    #[test]
    fn chktex_error_at_exit_three() {
        let found = run(&format!("{WARN}{ERR}"), "", Some(3i32)).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].finding.severity, ToolSeverity::Error);
        assert_eq!(found[1].finding.end, None);
    }

    #[test]
    fn chktex_message_only_output_is_exit_zero() {
        assert_eq!(run(NOTE, "", Some(0i32)).expect("parsed").len(), 1);
        assert!(run(NOTE, "", Some(2i32)).err().is_some());
    }

    #[test]
    fn chktex_unreadable_file_is_incomplete() {
        let error = run(
            "",
            "ChkTeX: Unable to open the TeX file `a.tex'.\n",
            Some(0i32),
        )
        .expect_err("unreadable");
        assert!(matches!(error, ParseError::Incomplete { .. }), "{error}");
        assert!(matches!(
            run("", "other\n", Some(0i32)),
            Err(ParseError::Shape { .. })
        ));
    }

    #[test]
    fn chktex_unknown_exits_are_never_clean() {
        for code in [Some(1i32), Some(4i32), None] {
            assert!(run("", "", code).err().is_some());
            assert!(run(WARN, "", code).err().is_some());
        }
    }

    #[test]
    fn chktex_exit_must_match_the_printed_level() {
        assert!(run("", "", Some(2i32)).err().is_some());
        assert!(run(ERR, "", Some(2i32)).err().is_some());
        assert!(run(WARN, "", Some(0i32)).err().is_some());
    }

    #[test]
    fn chktex_rejects_malformed_lines() {
        assert!(run("junk\n", "", Some(2i32)).err().is_some());
        assert!(
            run("/other.tex:1:1:0:Warning:1:m\n", "", Some(2i32))
                .err()
                .is_some()
        );
        assert!(
            run("/s/doc/a.tex:1:1:0:Fatal:1:m\n", "", Some(2i32))
                .err()
                .is_some()
        );
        assert!(
            run("/s/doc/a.tex:0:1:0:Warning:1:m\n", "", Some(2i32))
                .err()
                .is_some()
        );
        assert!(
            run("/s/doc/a.tex:1:1:0:Warning::m\n", "", Some(2i32))
                .err()
                .is_some()
        );
    }

    #[test]
    fn chktex_checks_exactly_one_file() {
        assert!(parse_chktex(b"", b"", Some(0i32), &[]).err().is_some());
        assert!(
            parse_chktex(b"", b"", Some(0i32), &["a.tex", "b.tex"])
                .err()
                .is_some()
        );
    }
}
