use std::path::{Path, PathBuf};
use std::str::Chars;

fn after_nested_comment(comment: &str) -> &str {
    let mut depth = 1usize;
    let mut rest = comment;
    while depth > 0 {
        let Some((inside, after)) = rest.split_once("+/") else {
            return "";
        };
        rest = match rest.split_once("/+") {
            Some((before, nested)) if before.len() < inside.len() => {
                depth = depth.saturating_add(1);
                nested
            }
            _ => {
                depth = depth.saturating_sub(1);
                after
            }
        };
    }
    rest
}

fn code(text: &str) -> &str {
    let mut rest = text.trim_start();
    loop {
        rest = if let Some(comment) = rest.strip_prefix("//") {
            comment.split_once('\n').map_or("", |(_, after)| after)
        } else if let Some(comment) = rest.strip_prefix("/*") {
            comment.split_once("*/").map_or("", |(_, after)| after)
        } else if let Some(comment) = rest.strip_prefix("/+") {
            after_nested_comment(comment)
        } else {
            return rest;
        }
        .trim_start();
    }
}

fn split_word(text: &str) -> (&str, &str) {
    let end = text
        .find(|letter: char| !letter.is_alphanumeric() && letter != '_')
        .unwrap_or(text.len());
    text.split_at(end)
}

fn skip_string(letters: &mut Chars<'_>, quote: char) {
    while let Some(letter) = letters.next() {
        if letter == quote {
            return;
        }
        if letter == '\\' && quote != '`' {
            let _escaped = letters.next();
        }
    }
}

fn after_parentheses(text: &str) -> &str {
    let mut depth = 0usize;
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '(' => depth = depth.saturating_add(1),
            ')' if depth == 1 => return letters.as_str(),
            ')' => depth = depth.saturating_sub(1),
            '"' | '\'' | '`' => skip_string(&mut letters, letter),
            _ => {}
        }
    }
    ""
}

fn after_attribute(text: &str) -> &str {
    let mut rest = code(text);
    loop {
        rest = if rest.starts_with('(') {
            code(after_parentheses(rest))
        } else if let Some(name) = rest.strip_prefix(['.', '!']) {
            code(split_word(code(name)).1)
        } else {
            return rest;
        };
    }
}

fn declared_path(text: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    let mut rest = code(text);
    loop {
        let (name, after) = split_word(rest);
        if name.is_empty() {
            return None;
        }
        path.push(name);
        rest = code(after);
        match rest.strip_prefix('.') {
            Some(next) => rest = code(next),
            None => return rest.starts_with(';').then_some(path),
        }
    }
}

fn declaration(source: &str) -> Option<PathBuf> {
    let text = source.trim_start_matches('\u{feff}');
    let mut rest = code(if text.starts_with("#!") {
        text.split_once('\n').map_or("", |(_, after)| after)
    } else {
        text
    });
    loop {
        rest = match split_word(rest) {
            ("module", after) => return declared_path(after),
            ("deprecated", after) => after_attribute(after),
            _ => after_attribute(split_word(code(rest.strip_prefix('@')?)).1),
        };
    }
}

pub(crate) fn module_path(file: &Path, source: &str) -> Option<PathBuf> {
    let stem = file.file_stem()?;
    let mut path = declaration(source).unwrap_or_else(|| PathBuf::from(stem));
    if stem == "package" {
        path.push(stem);
    }
    path.as_mut_os_string().push(".");
    path.as_mut_os_string().push(file.extension()?);
    Some(path)
}
