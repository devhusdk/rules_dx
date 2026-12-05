//! Validates the docs scope input and builds the dx lint arguments for it.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

/// Environment variable holding the space separated target patterns.
pub const SCOPE_ENV: &str = "DX_DOCS_SCOPE";

fn is_package_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || "_.+@=,/-".contains(ch)
}

fn is_pattern(pattern: &str) -> bool {
    let mut rest = pattern;
    if let Some(after_at) = rest.strip_prefix('@') {
        let repo = after_at.strip_prefix('@').unwrap_or(after_at);
        rest =
            repo.trim_start_matches(|ch: char| ch.is_ascii_alphanumeric() || "_.+-".contains(ch));
    }
    let Some(label) = rest.strip_prefix("//") else {
        return false;
    };
    let (package, name) = match label.split_once(':') {
        Some((package, name)) => (package, Some(name)),
        None => (label, None),
    };
    package.chars().all(is_package_char)
        && name.is_none_or(|name| !name.is_empty() && name.chars().all(is_package_char))
}

/// Builds the lint command line for `scope`, passing `config` before and after the dx arguments.
///
/// # Errors
///
/// Returns a message when `scope` is empty or holds something that is not a target pattern.
#[inline]
pub fn lint_argv(scope: &str, config: &[String]) -> Result<Vec<String>, String> {
    let patterns = parse_scope(scope)?;
    let mut argv: Vec<String> = vec!["run".to_owned()];
    argv.extend_from_slice(config);
    argv.extend(["@rules_dx//dx/launch:dx", "--", "lint"].map(str::to_owned));
    argv.extend(patterns);
    argv.push("--".to_owned());
    argv.extend_from_slice(config);
    Ok(argv)
}

/// Splits `text` into target patterns.
///
/// # Errors
///
/// Returns a message when `text` is empty or holds something that is not a target pattern.
#[inline]
pub fn parse_scope(text: &str) -> Result<Vec<String>, String> {
    if text.trim_matches(' ').is_empty() {
        return Err(format!(
            "{SCOPE_ENV} is empty. Write patterns such as //... separated by spaces."
        ));
    }
    let patterns: Vec<String> = text
        .split(' ')
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect();
    if let Some(bad) = patterns.iter().find(|pattern| !is_pattern(pattern)) {
        return Err(format!(
            "{SCOPE_ENV} holds {bad:?}, which is not a target pattern. Write patterns such as //... or //pkg:target separated by spaces."
        ));
    }
    Ok(patterns)
}
