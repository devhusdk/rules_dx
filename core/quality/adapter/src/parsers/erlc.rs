use super::common::{FileFinding, ParseError};
use super::gnu_diagnostics::{Dialect, Disposition, read};
use crate::ColumnEncoding;
use crate::ToolSeverity;

const DIALECT: Dialect = Dialect {
    bracket_rule: false,
    encoding: ColumnEncoding::Scalars,
    severity: |word| match word {
        "error" => Some(Disposition::Report(ToolSeverity::Error)),
        "warning" => Some(Disposition::Report(ToolSeverity::Warning)),
        _ => None,
    },
    tool: "erlc",
};

fn checked_path<'input>(name: &'input str, files: &[&'input str]) -> &'input str {
    if name.contains('/') {
        return name;
    }
    let mut matches = files
        .iter()
        .copied()
        .filter(|file| file.rsplit('/').next() == Some(name));
    match (matches.next(), matches.next()) {
        (Some(file), None) => file,
        _ => name,
    }
}

fn normalized(text: &str, files: &[&str]) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        match located(line).or_else(|| whole_file(line, files)) {
            Some((file, position, rest)) => {
                out.push_str(checked_path(file, files));
                out.push_str(position);
                if !rest.starts_with("Warning: ") {
                    out.push_str("Error: ");
                }
                out.push_str(rest);
            }
            None => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

fn whole_file<'input>(
    line: &'input str,
    files: &[&str],
) -> Option<(&'input str, &'input str, &'input str)> {
    let (file, text) = line.split_once(": ")?;
    files
        .contains(&checked_path(file, files))
        .then_some((file, ":1: ", text))
}

fn located(line: &str) -> Option<(&str, &str, &str)> {
    let (file, rest) = line.split_once(':')?;
    if file.is_empty() || file.contains(' ') {
        return None;
    }
    let (number, after_number) = rest.split_once(':')?;
    let _: u64 = number.parse::<u64>().ok()?;
    let after_column = match after_number.split_once(':') {
        Some((column, after)) if column.parse::<u64>().is_ok() => after,
        _ => after_number,
    };
    let text = after_column.strip_prefix(' ')?;
    let position = line.get(file.len()..)?.get(
        ..line
            .len()
            .checked_sub(text.len())?
            .checked_sub(file.len())?,
    )?;
    Some((file, position, text))
}

#[inline]
pub fn parse_erlc(
    output: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let Ok(text) = core::str::from_utf8(output) else {
        return read(&DIALECT, output, code, files);
    };
    read(&DIALECT, normalized(text, files).as_bytes(), code, files)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "src/a.erl";

    #[test]
    fn erlc_reports_unused_variables_and_functions() {
        let text = "src/a.erl:5:9: Warning: variable 'X' is unused\nsrc/a.erl:8:1: Warning: function helper/0 is unused\n";
        let found = parse_erlc(text.as_bytes(), Some(0i32), &[FILE]).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(found[0].finding.start.line, 5);
        assert_eq!(found[0].finding.start.column, 9);
        assert_eq!(found[0].finding.message, "variable 'X' is unused");
        assert_eq!(found[1].finding.message, "function helper/0 is unused");
    }

    #[test]
    fn erlc_reports_errors_without_a_severity_word() {
        let text =
            "src/a.erl:4:10: syntax error before: 'end'\nsrc/a.erl:6:3: function f/0 undefined\n";
        let found = parse_erlc(text.as_bytes(), Some(1i32), &[FILE]).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
        assert_eq!(found[0].finding.message, "syntax error before: 'end'");
        assert_eq!(found[1].finding.message, "function f/0 undefined");
    }

    #[test]
    fn erlc_maps_a_bare_file_name_to_the_checked_source() {
        let text = "a.erl:5:9: Warning: variable 'X' is unused\n";
        let found = parse_erlc(text.as_bytes(), Some(0i32), &[FILE, "src/b.erl"]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, FILE);
        let twice =
            parse_erlc(text.as_bytes(), Some(0i32), &["x/a.erl", "y/a.erl"]).expect("parsed");
        assert!(twice.is_empty(), "{twice:?}");
    }

    #[test]
    fn erlc_accepts_a_missing_column() {
        let text = "src/a.erl:7: Warning: variable 'Y' is unused\n";
        let found = parse_erlc(text.as_bytes(), Some(0i32), &[FILE]).expect("parsed");
        assert_eq!(found[0].finding.start.line, 7);
        assert_eq!(found[0].finding.start.column, 1);
    }

    #[test]
    fn erlc_shows_a_message_without_a_line_on_the_first_line() {
        for (text, code, severity, message) in [
            (
                "a.erl: undefined parse transform 'nope'\n",
                1i32,
                ToolSeverity::Error,
                "undefined parse transform 'nope'",
            ),
            (
                "src/a.erl: Warning: the file has a problem\n",
                0i32,
                ToolSeverity::Warning,
                "the file has a problem",
            ),
        ] {
            let found = parse_erlc(text.as_bytes(), Some(code), &[FILE]).expect("parsed");
            assert_eq!(found.len(), 1, "{text}");
            assert_eq!(found[0].file, FILE, "{text}");
            assert_eq!(found[0].finding.severity, severity, "{text}");
            assert_eq!(found[0].finding.message, message, "{text}");
            assert_eq!(
                (found[0].finding.start.line, found[0].finding.start.column),
                (1, 1),
                "{text}"
            );
        }
    }

    #[test]
    fn erlc_drops_foreign_warnings_and_fails_on_foreign_errors() {
        let warning = "include/b.hrl:1:1: Warning: function g/0 is unused\n";
        let actual = parse_erlc(warning.as_bytes(), Some(0i32), &[FILE]).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        let error = "include/b.hrl:1:1: syntax error before: '.'\n";
        assert!(
            parse_erlc(error.as_bytes(), Some(1i32), &[FILE])
                .err()
                .is_some()
        );
    }

    #[test]
    fn erlc_fails_closed() {
        let actual = parse_erlc(b"", Some(0i32), &[FILE]).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(parse_erlc(b"", Some(1i32), &[FILE]).err().is_some());
        assert!(parse_erlc(b"", None, &[FILE]).err().is_some());
        assert!(
            parse_erlc(b"compile failed\n", Some(1i32), &[FILE])
                .err()
                .is_some()
        );
        assert!(parse_erlc(&[0xff], Some(1i32), &[FILE]).err().is_some());
    }
}
