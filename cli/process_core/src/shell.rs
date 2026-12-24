#[inline]
#[must_use]
pub fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

#[inline]
#[must_use]
pub fn word(word: &str) -> String {
    let safe = !word.is_empty()
        && word
            .chars()
            .all(|cell| cell.is_ascii_alphanumeric() || "_@%+=:,./-".contains(cell));
    if safe { word.to_owned() } else { quote(word) }
}

#[inline]
#[must_use]
pub fn powershell_only(word: &str) -> bool {
    word.contains(['%', '$', '`', '\u{201c}', '\u{201d}', '\u{201e}'])
}

// Why: cmd.exe and PowerShell share only double quotes, and a backslash before the closing quote would escape it.
// Why: PowerShell expands inside double quotes, reads curly quotes as straight ones, and no quotes stop cmd.exe from expanding %NAME%.
#[inline]
#[must_use]
pub fn windows_word(word: &str) -> String {
    let safe = !word.is_empty()
        && word
            .chars()
            .all(|cell| cell.is_ascii_alphanumeric() || "_+=:./\\-".contains(cell));
    if safe {
        return word.to_owned();
    }
    let ending = "\\".repeat(word.len() - word.trim_end_matches('\\').len());
    if !powershell_only(word) {
        return format!("\"{word}{ending}\"");
    }
    let mut text = String::with_capacity(word.len());
    for cell in word.chars() {
        text.push(cell);
        if matches!(cell, '\'' | '\u{2018}'..='\u{201b}') {
            text.push(cell);
        }
    }
    format!("'{text}{ending}'")
}

#[inline]
#[must_use]
pub fn word_for(text: &str, windows: bool) -> String {
    if windows {
        windows_word(text)
    } else {
        word(text)
    }
}

// Why: clap takes a separate value that starts with a dash for another flag.
#[inline]
#[must_use]
pub fn workspace_flag(workspace: &str, windows: bool) -> String {
    format!("--workspace={}", word_for(workspace, windows))
}

#[inline]
#[must_use]
pub fn shell_note(words: &[&str], windows: bool) -> &'static str {
    if windows && words.iter().any(|text| powershell_only(text)) {
        " in PowerShell"
    } else {
        ""
    }
}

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
