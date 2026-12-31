use alloc::collections::BTreeMap;

use super::common::{FileFinding, ParseError, as_text, finding, lines, require_error};
use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

const SEVERITIES: [(&str, Option<ToolSeverity>); 5] = [
    ("fatal error", Some(ToolSeverity::Error)),
    ("error", Some(ToolSeverity::Error)),
    ("warning", Some(ToolSeverity::Warning)),
    ("note", None),
    ("remark", None),
];

pub(super) fn diagnostic(line: &str) -> Option<(&str, u64, u64, Option<ToolSeverity>, &str)> {
    let (at, word, severity) = SEVERITIES
        .iter()
        .filter_map(|pair| {
            let word = &pair.0;
            let severity = &pair.1;
            let marker = format!(": {word}: ");
            line.find(&marker).map(|at| (at, marker.len(), *severity))
        })
        .min_by_key(|pair| pair.0)?;
    let mut parts = line.get(..at)?.rsplitn(3, ':');
    let column = parts.next()?.parse().ok()?;
    let line_no = parts.next()?.parse().ok()?;
    let file = parts.next()?;
    Some((
        file,
        line_no,
        column,
        severity,
        line.get(at.saturating_add(word)..)?,
    ))
}

#[derive(Default)]
pub(super) struct Includes<'input> {
    known: BTreeMap<&'input str, Vec<(&'input str, u64)>>,
    pending: Vec<(&'input str, u64)>,
}

impl<'input> Includes<'input> {
    pub(super) fn read(&mut self, line: &'input str) -> bool {
        let entry = include_entry(line);
        self.pending.extend(entry);
        entry.is_some()
    }

    pub(super) fn of(&mut self, file: &'input str) -> &[(&'input str, u64)] {
        if !self.pending.is_empty() {
            drop(self.known.insert(file, core::mem::take(&mut self.pending)));
        }
        self.known.get(file).map(Vec::as_slice).unwrap_or_default()
    }
}

pub(super) fn include_entry(line: &str) -> Option<(&str, u64)> {
    let raw = line
        .strip_prefix("In file included from ")
        .or_else(|| line.trim_start().strip_prefix("from "))?;
    let rest = raw.trim_end().trim_end_matches([':', ',']);
    let (path, line_no) = rest.rsplit_once(':')?;
    Some((path, line_no.parse().ok()?))
}

pub(super) fn locate<'input>(
    file: &'input str,
    line_no: u64,
    column: u64,
    message: &str,
    included_from: &[(&'input str, u64)],
    files: &[&'input str],
) -> Option<(&'input str, u64, u64, String)> {
    let relative = strip_current_dir(file);
    if let Some(owned) = files
        .iter()
        .copied()
        .find(|candidate| *candidate == relative)
    {
        return Some((owned, line_no, column, message.to_owned()));
    }
    let (outer, outer_line) = included_from.iter().find_map(|pair| {
        let path = &pair.0;
        let at = &pair.1;
        let rel = strip_current_dir(path);
        files
            .iter()
            .copied()
            .find(|candidate| *candidate == rel)
            .map(|candidate| (candidate, *at))
    })?;
    Some((
        outer,
        outer_line,
        1,
        format!(
            "{}: {message}",
            TextPosition {
                column,
                line: line_no
            }
            .shown_in(relative)
        ),
    ))
}

pub(super) fn strip_current_dir(path: &str) -> &str {
    path.strip_prefix("./")
        .or_else(|| path.strip_prefix(".\\"))
        .unwrap_or(path)
}

pub(super) fn split_rule(message: &str) -> (String, String) {
    match message
        .strip_suffix(']')
        .and_then(|inner| inner.rsplit_once(" ["))
    {
        Some((head, flag)) => (head.trim_end().to_owned(), flag.to_owned()),
        None => (message.trim().to_owned(), String::new()),
    }
}

#[inline]
pub fn parse_clang_syntax(
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "clang_syntax";
    let mut findings = Vec::new();
    let mut includes = Includes::default();
    for line in lines(TOOL, stderr)? {
        if includes.read(line) {
            continue;
        }
        let Some((raw_file, raw_line_no, raw_column, raw_severity, raw_message)) = diagnostic(line)
        else {
            continue;
        };
        let included_from = includes.of(raw_file);
        let Some(severity) = raw_severity else {
            continue;
        };
        let Some((file, line_no, column, message)) = locate(
            raw_file,
            raw_line_no,
            raw_column,
            raw_message,
            included_from,
            files,
        ) else {
            continue;
        };
        let (split_message, rule_id) = split_rule(&message);
        findings.push(finding(
            TOOL,
            file,
            rule_id,
            split_message,
            severity,
            TextPosition {
                line: line_no,
                column,
            },
            ColumnEncoding::Utf8,
        ));
    }
    require_error(TOOL, &findings, code, as_text(TOOL, stderr)?)?;
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "cc/a.c";

    #[test]
    fn reports_errors_and_warnings_and_skips_notes() {
        let text = "In file included from cc/a.c:1:\ncc/a.c:4:3: error: use of undeclared identifier 'x'\ncc/a.c:2:1: note: declared here\ncc/a.c:5:7: warning: unused variable 'y' [-Wunused-variable]\n2 errors generated.\n";
        let found = parse_clang_syntax(text.as_bytes(), Some(1i32), &[FILE]).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].finding.message, "use of undeclared identifier 'x'");
        assert_eq!(found[0].finding.start.line, 4);
        assert_eq!(found[1].finding.rule_id, "-Wunused-variable");
    }

    #[test]
    fn fatal_include_not_found_is_an_error() {
        let text = "cc/a.c:1:10: fatal error: 'missing.h' file not found\n";
        let found = parse_clang_syntax(text.as_bytes(), Some(1i32), &[FILE]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert!(matches!(found[0].finding.severity, ToolSeverity::Error));
    }

    #[test]
    fn failing_exit_without_a_located_error_shows_the_output() {
        let driver = "clang: error: no such file or directory: 'x.c'";
        let warning = "cc/a.c:5:7: warning: unused variable 'y' [-Wunused-variable]";
        let foreign = "other/b.h:1:1: error: boom";
        for (text, shown) in [
            (String::new(), "exit 1"),
            (format!("{driver}\n"), driver),
            (format!("{warning}\n{driver}\n"), driver),
            (
                format!("{warning}\n{foreign}\n1 warning and 1 error generated.\n"),
                foreign,
            ),
        ] {
            let message = parse_clang_syntax(text.as_bytes(), Some(1i32), &[FILE])
                .expect_err("a failed run")
                .to_string();
            assert!(message.contains(shown), "{message}");
        }
        let actual = parse_clang_syntax(b"", Some(0i32), &[FILE]).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn a_diagnostic_in_an_unchecked_file_without_includer_is_an_error() {
        let text = "other/b.h:1:1: error: boom\n";
        assert!(
            parse_clang_syntax(text.as_bytes(), Some(1i32), &[FILE])
                .err()
                .is_some()
        );
        assert!(
            parse_clang_syntax(&[0xff], Some(1i32), &[FILE])
                .err()
                .is_some()
        );
    }

    #[test]
    fn reads_drive_rooted_paths() {
        let file = "C:\\tmp\\a.c";
        let text = "C:\\tmp\\a.c:3:1: error: boom\n";
        let found = parse_clang_syntax(text.as_bytes(), Some(1i32), &[file]).expect("parsed");
        assert_eq!(found[0].file, file);
    }

    #[test]
    fn a_leading_current_directory_names_the_checked_file() {
        for prefix in ["./", ".\\"] {
            let text = format!("{prefix}cc/a.c:3:1: error: boom\n");
            let found = parse_clang_syntax(text.as_bytes(), Some(1i32), &[FILE]).expect("parsed");
            assert_eq!(found[0].file, FILE, "{prefix}");
        }
    }

    #[test]
    fn header_diagnostics_map_to_the_including_unit() {
        let text = "In file included from cc/a.c:7:\n./dep/b.h:2:5: error: boom\n";
        let found = parse_clang_syntax(text.as_bytes(), Some(1i32), &[FILE]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, FILE);
        assert_eq!(found[0].finding.start.line, 7);
        assert!(found[0].finding.message.starts_with("dep/b.h:2:5: "));
        let gcc = "In file included from dep/b.h:1,\n                 from cc/a.c:7:\ndep/c.h:2:5: warning: w [-Wx]\n";
        let found_gcc = parse_clang_syntax(gcc.as_bytes(), Some(0i32), &[FILE]).expect("parsed");
        assert_eq!(found_gcc[0].finding.start.line, 7);
    }

    #[test]
    fn a_later_diagnostic_in_the_same_header_keeps_the_including_unit() {
        let text = "In file included from cc/a.c:7:\ndep/b.h:2:5: warning: w [-Wx]\ndep/b.h:9:1: error: boom\ncc/a.c:8:1: error: main\ndep/b.h:12:1: error: again\n";
        let found = parse_clang_syntax(text.as_bytes(), Some(1i32), &[FILE]).expect("parsed");
        let lines: Vec<u64> = found.iter().map(|entry| entry.finding.start.line).collect();
        assert_eq!(lines, [7, 7, 8, 7]);
        assert_eq!(found[1].finding.message, "dep/b.h:9:1: boom");
    }

    #[test]
    fn columns_are_utf8_bytes() {
        let line = "const char *s = \"\u{e9}\"; int b = 1;\n";
        let text = format!("{line}\t{line}");
        let log = format!(
            "{FILE}:1:27: warning: unused variable 'b' [-Wunused-variable]\n{FILE}:2:28: warning: unused variable 'b' [-Wunused-variable]\n"
        );
        let found = parse_clang_syntax(log.as_bytes(), Some(0i32), &[FILE]).expect("parsed");
        assert_eq!(found.len(), 2);
        let offsets = [text.find("b = 1"), text.rfind("b = 1")];
        for (item, offset) in found.iter().zip(offsets) {
            let at = item.finding.start;
            assert_eq!(item.finding.encoding, ColumnEncoding::Utf8);
            assert_eq!(
                crate::line_col_to_byte(&text, at.line, at.column, item.finding.encoding),
                offset.map(|i| i as u64)
            );
        }
    }
}
