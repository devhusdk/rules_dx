use crate::rustc_stderr::ActionDiagnostic;
use dx_tool_sys::text::plain_stderr;
use std::collections::HashSet;

#[inline]
#[must_use]
pub fn parse(stderr: &[u8]) -> Vec<ActionDiagnostic> {
    let mut seen = HashSet::new();
    plain_stderr(stderr)
        .lines()
        .filter_map(|line| colon_form(line).or_else(|| paren_form(line)))
        .filter(|found| {
            seen.insert((
                found.severity,
                found.file.clone(),
                found.line,
                found.column,
                found.code.clone(),
                found.message.clone(),
            ))
        })
        .collect()
}

fn severity_of(word: &str) -> Option<&'static str> {
    match word.to_ascii_lowercase().as_str() {
        "error" | "fatal error" => Some("error"),
        "warning" => Some("warning"),
        "note" => Some("note"),
        _ => None,
    }
}

fn diagnostic(
    severity: &'static str,
    file: &str,
    line: u64,
    column: Option<u64>,
    code: Option<String>,
    message: &str,
) -> ActionDiagnostic {
    ActionDiagnostic {
        severity,
        code,
        message: message.trim().to_owned(),
        file: Some(file.to_owned()),
        line: Some(line).filter(|line| *line > 0),
        column: column.filter(|column| *column > 0),
        related: Vec::new(),
    }
}

fn colon_form(line: &str) -> Option<ActionDiagnostic> {
    let skip = if dx_path::drive_rooted(line) { 2 } else { 0 };
    let mut from = skip;
    while let Some(at) = line.get(from..)?.find(':') {
        let colon = from + at;
        from = colon + 1;
        let (file, after_file) = line.split_at_checked(colon)?;
        let mut rest = after_file.strip_prefix(':')?;
        let Some((number, after)) = rest.split_once(':') else {
            continue;
        };
        let Ok(line_no) = number.parse::<u64>() else {
            continue;
        };
        rest = after;
        let mut column = None;
        if let Some((column_number, column_after)) = rest.split_once(':')
            && let Ok(value) = column_number.parse::<u64>()
        {
            column = Some(value);
            rest = column_after;
        }
        let text = rest.strip_prefix(' ')?;
        if let Some((word, message)) = text.split_once(": ")
            && let Some(severity) = severity_of(word)
        {
            if severity == "note" {
                return None;
            }
            let (message, code) = split_rule(message);
            return Some(diagnostic(severity, file, line_no, column, code, message));
        }
        if column.is_some() && !text.trim().is_empty() {
            return Some(diagnostic("error", file, line_no, column, None, text));
        }
        return None;
    }
    None
}

fn split_rule(raw: &str) -> (&str, Option<String>) {
    let message = raw.trim();
    match message
        .rsplit_once(" [")
        .and_then(|(head, tail)| Some((head, tail.strip_suffix(']')?)))
    {
        Some((head, code)) => (head.trim_end(), Some(code.to_owned())),
        None => (message, None),
    }
}

fn paren_form(line: &str) -> Option<ActionDiagnostic> {
    let (head, after) = line.split_once('(')?;
    let (position, rest) = after.split_once("): ")?;
    let (line_text, column_text) = position.split_once(',')?;
    let line_no = line_text.trim().parse::<u64>().ok()?;
    let column = column_text.trim().parse::<u64>().ok();
    let (word, message) = rest.split_once(' ')?;
    let severity = severity_of(word)?;
    if severity == "note" {
        return None;
    }
    let (code, message) = message.split_once(": ")?;
    Some(diagnostic(
        severity,
        head,
        line_no,
        column,
        Some(code.to_owned()),
        message,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> ActionDiagnostic {
        let found = parse(text.as_bytes());
        assert_eq!(found.len(), 1, "{found:?}");
        found.into_iter().next().expect("one")
    }

    #[test]
    fn gcc_error_has_path_line_column_and_message() {
        let found = one("src/a.c:3:5: error: 'x' undeclared (first use in this function)\n");
        assert_eq!(found.severity, "error");
        assert_eq!(found.file.as_deref(), Some("src/a.c"));
        assert_eq!((found.line, found.column), (Some(3), Some(5)));
        assert_eq!(found.message, "'x' undeclared (first use in this function)");
    }

    #[test]
    fn a_coloured_clang_error_reads_like_a_plain_one() {
        let coloured = "\u{1b}[1msrc/a.c:3:5: \u{1b}[0m\u{1b}[0;1;31merror: \u{1b}[0m\u{1b}[1muse of undeclared identifier 'x'\u{1b}[0m\n";
        assert_eq!(
            one(coloured),
            one("src/a.c:3:5: error: use of undeclared identifier 'x'\n")
        );
    }

    #[test]
    fn clang_warning_flag_becomes_the_code() {
        let found = one("a.cc:7:9: warning: unused variable 'y' [-Wunused-variable]");
        assert_eq!(found.severity, "warning");
        assert_eq!(found.code.as_deref(), Some("-Wunused-variable"));
        assert_eq!(found.message, "unused variable 'y'");
    }

    #[test]
    fn javac_has_a_line_but_no_column() {
        let text = "app/Main.java:4: error: cannot find symbol\n    foo();\n    ^\n  symbol: method foo()\n";
        let found = one(text);
        assert_eq!(found.file.as_deref(), Some("app/Main.java"));
        assert_eq!((found.line, found.column), (Some(4), None));
        assert_eq!(found.message, "cannot find symbol");
    }

    #[test]
    fn go_errors_have_no_severity_word() {
        let found = one("# example.com/app\n./main.go:9:2: undefined: foo\n");
        assert_eq!(found.severity, "error");
        assert_eq!(found.file.as_deref(), Some("./main.go"));
        assert_eq!((found.line, found.column), (Some(9), Some(2)));
        assert_eq!(found.message, "undefined: foo");
    }

    #[test]
    fn tsc_and_csc_use_parentheses_and_a_code() {
        let found = one("src/a.ts(3,5): error TS2322: Type 'string' is not assignable.");
        assert_eq!(found.code.as_deref(), Some("TS2322"));
        assert_eq!(found.file.as_deref(), Some("src/a.ts"));
        assert_eq!((found.line, found.column), (Some(3), Some(5)));
        let csharp = one("Program.cs(1,2): error CS0103: The name 'x' does not exist");
        assert_eq!(csharp.code.as_deref(), Some("CS0103"));
    }

    #[test]
    fn notes_and_plain_text_are_skipped() {
        let text = "In file included from a.c:1:\na.c:2:3: note: declared here\nmake failed: 2\n";
        assert!(
            parse(text.as_bytes()).is_empty(),
            "{:?}",
            parse(text.as_bytes())
        );
    }

    #[test]
    fn an_error_a_compiler_prints_twice_is_listed_once() {
        let text = "a/B.kt:3:18: error: mismatch\nSEVERE: compile phase failed:\na/B.kt:3:18: error: mismatch\na/B.kt:4:1: error: mismatch\n";
        let found = parse(text.as_bytes());
        let lines: Vec<Option<u64>> = found.iter().map(|one| one.line).collect();
        assert_eq!(lines, [Some(3), Some(4)]);
    }

    #[test]
    fn a_windows_drive_path_is_kept_whole() {
        let found = one("C:\\src\\a.c(3,5): error C2065: 'x': undeclared identifier");
        assert_eq!(found.file.as_deref(), Some("C:\\src\\a.c"));
        let colon = one("C:\\src\\a.c:3:5: error: bad");
        assert_eq!(colon.file.as_deref(), Some("C:\\src\\a.c"));
    }
}
