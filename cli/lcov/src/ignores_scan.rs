use regex::Regex;
use std::sync::LazyLock;

use crate::lang::{LineComment, has_suffix, line_comment_syntax};

pub(crate) fn comment_text(path: &str, line: &str) -> String {
    match line_comment_syntax(path) {
        Some(LineComment::SlashSlash) if has_suffix(path, ".rs") => {
            rust_comment(line).unwrap_or_default().to_owned()
        }
        Some(LineComment::SlashSlash) => slash_comment(line).unwrap_or_default().to_owned(),
        Some(LineComment::Hash) => hash_comment(line).unwrap_or_default().to_owned(),
        Some(LineComment::Percent) => percent_comment(line).unwrap_or_default().to_owned(),
        Some(LineComment::DashDash) => dash_comment(line).unwrap_or_default().to_owned(),
        Some(LineComment::ParenStar) => paren_comment(line).unwrap_or_default().to_owned(),
        Some(LineComment::Bang) => bang_comment(line).unwrap_or_default().to_owned(),
        None => String::new(),
    }
}

fn bang_comment(line: &str) -> Option<&str> {
    let end = scan_with(line, bang_scan())?;
    line.get(end..)
}

fn bang_scan() -> Option<&'static Regex> {
    static SCAN: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r#""[^"]*"|'[^']*'|(?P<marker>!)"#).ok());
    SCAN.as_ref()
}

fn dash_comment(line: &str) -> Option<&str> {
    let end = scan_with(line, dash_scan())?;
    line.get(end..)
}

fn dash_scan() -> Option<&'static Regex> {
    static SCAN: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r#""(?:\\.|[^"\\])*"|(?P<marker>--)"#).ok());
    SCAN.as_ref()
}

fn hash_comment(line: &str) -> Option<&str> {
    let end = scan_with(line, hash_scan())?;
    line.get(end..)
}

fn hash_scan() -> Option<&'static Regex> {
    static SCAN: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r#""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|(?P<marker>#)"#).ok());
    SCAN.as_ref()
}

fn paren_comment(line: &str) -> Option<&str> {
    let end = scan_with(line, paren_scan())?;
    line.get(end..)
}

fn paren_scan() -> Option<&'static Regex> {
    static SCAN: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r#""(?:\\.|[^"\\])*"|(?P<marker>\(\*)"#).ok());
    SCAN.as_ref()
}

fn percent_comment(line: &str) -> Option<&str> {
    let end = scan_with(line, percent_scan())?;
    line.get(end..)
}

fn percent_scan() -> Option<&'static Regex> {
    static SCAN: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r#""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|\$(?:\\.|.)|(?P<marker>%)"#).ok()
    });
    SCAN.as_ref()
}

fn rust_comment(line: &str) -> Option<&str> {
    let end = scan_with(line, rust_scan())?;
    line.get(end..)
}

fn rust_scan() -> Option<&'static Regex> {
    static SCAN: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r#""(?:\\.|[^"\\])*"|'(?:\\.[^']*|[^'\\])'|(?P<marker>//)"#).ok()
    });
    SCAN.as_ref()
}

fn scan_with(line: &str, compiled: Option<&Regex>) -> Option<usize> {
    let re = compiled?;
    for captures in re.captures_iter(line) {
        if let Some(marker) = captures.name("marker") {
            return Some(marker.start() + marker.as_str().len());
        }
    }
    None
}

fn slash_comment(line: &str) -> Option<&str> {
    let end = scan_with(line, slash_scan())?;
    line.get(end..)
}

fn slash_scan() -> Option<&'static Regex> {
    static SCAN: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r#""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|(?P<marker>//)"#).ok());
    SCAN.as_ref()
}

pub(crate) fn take_word(rest: &str, word: &str) -> bool {
    rest.strip_prefix(word)
        .is_some_and(|tail| !tail.starts_with(|ch: char| ch == '_' || ch.is_alphanumeric()))
}
