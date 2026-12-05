/// Quotes `text` as one single-quoted shell word.
#[inline]
#[must_use]
pub fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Quotes `word` only when the shell would split or expand it.
#[inline]
#[must_use]
pub fn word(word: &str) -> String {
    let safe = !word.is_empty()
        && word
            .chars()
            .all(|cell| cell.is_ascii_alphanumeric() || "_@%+=:,./-".contains(cell));
    if safe { word.to_owned() } else { quote(word) }
}

/// Joins `words` into one shell line.
#[inline]
#[must_use]
pub fn join(words: &[String]) -> String {
    words
        .iter()
        .map(|item| word(item))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
#[path = "shell_tests.rs"]
mod shell_tests;
