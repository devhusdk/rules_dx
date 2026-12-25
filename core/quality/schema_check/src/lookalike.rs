use crate::node::{At, Problem, UNREAD};

const EDITOR: &str = "yaml-language-server";
const NAME: &str = "$schema";
const QUOTES: &[char] = &['"', '\''];

fn assigns(rest: &str) -> bool {
    rest.trim_start_matches(QUOTES)
        .trim_start()
        .starts_with([':', '='])
}

pub(crate) fn is_key(key: &str) -> bool {
    let key = key.trim().to_ascii_lowercase();
    key.strip_prefix(NAME)
        .is_some_and(|rest| rest.is_empty() || assigns(rest))
}

pub(crate) fn is_comment(comment: &str) -> bool {
    let text = comment
        .trim_start_matches(['#', '/', '*'])
        .trim_start()
        .to_ascii_lowercase();
    if let Some(directive) = text.strip_prefix(':') {
        let word = directive.trim_start();
        return word.strip_prefix('$').unwrap_or(word).starts_with("schema");
    }
    if let Some(settings) = text.strip_prefix(EDITOR) {
        return settings.contains(NAME)
            || settings
                .trim_start_matches([':', ' ', '\t'])
                .starts_with("schema");
    }
    text.split_once(NAME).is_some_and(|(before, rest)| {
        before
            .trim_end_matches(QUOTES)
            .split_whitespace()
            .nth(1)
            .is_none()
            && assigns(rest)
    })
}

pub(crate) fn may_name_a_schema(text: &str) -> bool {
    text.to_ascii_lowercase().contains(NAME) || text.split(['#', '/', '*']).skip(1).any(is_comment)
}

pub(crate) fn unread(at: At, found: &str, wanted: &str) -> Problem {
    Problem::new(
        at,
        UNREAD,
        format!("not validated: `{}` is not read; {wanted}", found.trim()),
    )
}
