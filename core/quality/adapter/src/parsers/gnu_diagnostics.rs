use dx_host::Os;

use super::common::{FileFinding, ParseError, as_text, finding, known_native_for, require_error};
use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Disposition {
    Report(ToolSeverity),
    Skip,
}

pub(super) struct Dialect {
    pub bracket_rule: bool,
    pub encoding: ColumnEncoding,
    pub severity: fn(&str) -> Option<Disposition>,
    pub tool: &'static str,
}

struct Header<'input> {
    column: u64,
    file: &'input str,
    line: u64,
    message: &'input str,
    severity: &'input str,
}

fn header(line: &str) -> Option<Header<'_>> {
    let skip = if dx_path_core::drive_rooted(line) {
        2
    } else {
        0
    };
    let mut from = skip;
    while let Some(at) = line.get(from..).and_then(|tail| tail.find(':')) {
        let colon = from + at;
        from = colon + 1;
        let after_colon = line.get(colon + 1..)?;
        let (line_text, after_line) = after_colon.split_once(':')?;
        let Ok(line_no) = line_text.parse::<u64>() else {
            continue;
        };
        let (column, after_column) = match after_line.split_once(':') {
            Some((col, after)) if col.parse::<u64>().is_ok() => (col.parse().ok()?, after),
            _ => (1, after_line),
        };
        let spaced = after_column.strip_prefix(' ')?;
        let (severity, message) = spaced.split_once(':')?;
        if severity.is_empty()
            || !severity
                .chars()
                .all(|ch| ch.is_ascii_alphabetic() || ch == ' ')
            || severity.starts_with(' ')
            || severity.ends_with(' ')
        {
            continue;
        }
        return Some(Header {
            column,
            file: line.get(..colon)?,
            line: line_no,
            message: message.trim(),
            severity,
        });
    }
    None
}

pub(super) fn read(
    dialect: &Dialect,
    output: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    read_for(dialect, output, code, files, Os::host())
}

pub(super) fn read_for(
    dialect: &Dialect,
    output: &[u8],
    code: Option<i32>,
    files: &[&str],
    os: Os,
) -> Result<Vec<FileFinding>, ParseError> {
    let tool = dialect.tool;
    let text = as_text(tool, output)?;
    let mut findings = Vec::new();
    for raw in text.lines() {
        let Some(head) = header(raw.trim()) else {
            continue;
        };
        let Some(disposition) = (dialect.severity)(head.severity.to_ascii_lowercase().as_str())
        else {
            continue;
        };
        let Disposition::Report(severity) = disposition else {
            continue;
        };
        if head.message.is_empty() {
            return Err(ParseError::shape(tool, format!("malformed message: {raw}")));
        }
        let name = head.file.strip_prefix("./").unwrap_or(head.file);
        let file = match known_native_for(tool, files, name, os) {
            Ok(file) => file,
            Err(err) if severity == ToolSeverity::Error => return Err(err),
            Err(_) => continue,
        };
        let bracketed = head.message.strip_suffix(']').and_then(|inner| {
            let start = inner.rfind(" [")?;
            inner.get(..start).zip(inner.get(start + 2..))
        });
        let (message, rule_id) = match bracketed {
            Some((before, rule)) if dialect.bracket_rule => (before.trim_end(), rule.to_owned()),
            _ => (head.message, String::new()),
        };
        findings.push(finding(
            tool,
            file,
            rule_id,
            message.to_owned(),
            severity,
            TextPosition {
                line: head.line,
                column: head.column,
            },
            dialect.encoding,
        ));
    }
    require_error(tool, &findings, code, text)?;
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "src/a.c";

    const DIALECT: Dialect = Dialect {
        bracket_rule: true,
        encoding: ColumnEncoding::Utf8,
        severity: word,
        tool: "gnu",
    };

    fn word(word: &str) -> Option<Disposition> {
        match word {
            "error" => Some(Disposition::Report(ToolSeverity::Error)),
            "warning" => Some(Disposition::Report(ToolSeverity::Warning)),
            "note" => Some(Disposition::Skip),
            _ => None,
        }
    }

    fn run(text: &str, code: i32) -> Result<Vec<FileFinding>, ParseError> {
        read(&DIALECT, text.as_bytes(), Some(code), &[FILE])
    }

    #[test]
    fn header_reads_file_line_column_severity_and_message() {
        let head = header("src/a.c:3:7: error: bad thing").expect("header");
        assert_eq!(head.file, "src/a.c");
        assert_eq!(head.line, 3);
        assert_eq!(head.column, 7);
        assert_eq!(head.severity, "error");
        assert_eq!(head.message, "bad thing");
    }

    #[test]
    fn header_defaults_a_missing_column_to_one() {
        let head = header("src/a.c:3: warning: odd").expect("header");
        assert_eq!(head.line, 3);
        assert_eq!(head.column, 1);
    }

    #[test]
    fn windows_separators_name_the_checked_file() {
        let text = b"src\\a.c:3:7: error: bad";
        let parse = |os| read_for(&DIALECT, text, Some(1i32), &[FILE], os);
        let found = parse(Os::Windows).expect("parsed");
        assert_eq!(found[0].file, FILE);
        assert!(parse(Os::Linux).err().is_some());
    }

    #[test]
    fn header_keeps_a_drive_letter_in_the_file() {
        let head = header("C:\\src\\a.c:3:7: error: bad").expect("header");
        assert_eq!(head.file, "C:\\src\\a.c");
        assert_eq!(head.line, 3);
    }

    #[test]
    fn header_rejects_lines_that_are_not_diagnostics() {
        assert!(header("    int x = ;").is_none());
        assert!(header("        ^").is_none());
        assert!(header("src/a.c:x:y: error: bad").is_none());
        assert!(header("src/a.c:3:7: 12: bad").is_none());
    }

    #[test]
    fn read_reports_errors_and_warnings_with_their_positions() {
        let text = "src/a.c:3:7: error: bad\nsrc/a.c:4:1: warning: odd\n";
        let found = run(text, 1).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
        assert_eq!(found[0].finding.start.line, 3);
        assert_eq!(found[0].finding.start.column, 7);
        assert_eq!(found[1].finding.severity, ToolSeverity::Warning);
    }

    #[test]
    fn read_splits_a_trailing_bracket_into_the_rule() {
        let found = run("src/a.c:1:1: warning: unused [-Wunused]\n", 0).expect("parsed");
        assert_eq!(found[0].finding.rule_id, "-Wunused");
        assert_eq!(found[0].finding.message, "unused");
        let plain = Dialect {
            bracket_rule: false,
            ..DIALECT
        };
        let text = "src/a.c:1:1: warning: unused [-Wunused]\n";
        let found_plain = read(&plain, text.as_bytes(), Some(0i32), &[FILE]).expect("parsed");
        assert_eq!(found_plain[0].finding.rule_id, "");
        assert_eq!(found_plain[0].finding.message, "unused [-Wunused]");
    }

    #[test]
    fn read_skips_notes_unknown_words_and_strips_dot_slash() {
        let text =
            "./src/a.c:2:1: error: bad\nsrc/a.c:2:1: note: see here\nsrc/a.c:2:1: remark: hm\n";
        let found = run(text, 1).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, FILE);
    }

    #[test]
    fn read_drops_foreign_warnings_but_fails_on_foreign_errors() {
        let text = "dep/b.c:1:1: warning: noise\nsrc/a.c:1:1: error: bad\n";
        assert_eq!(run(text, 1).expect("parsed").len(), 1);
        let dep = "dep/b.c:1:1: error: broken\n";
        assert!(matches!(run(dep, 1), Err(ParseError::UnknownFile { .. })));
    }

    #[test]
    fn read_fails_closed() {
        let actual = run("", 0).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(run("", 1).err().is_some());
        assert!(read(&DIALECT, b"", None, &[FILE]).err().is_some());
        let unlocated = "src/a.c:1:1: warning: odd\nerror: no such module\n";
        let message = run(unlocated, 1).expect_err("a failed run").to_string();
        assert!(message.contains("error: no such module"), "{message}");
        assert!(run("src/a.c:1:1: error: \n", 1).err().is_some());
        assert!(read(&DIALECT, &[0xff], Some(1i32), &[FILE]).err().is_some());
    }
}
