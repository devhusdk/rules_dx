//! Validates the docs scope input and builds the dx lint arguments for it.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

/// Environment variable that holds the space separated docs scope patterns.
pub const SCOPE_ENV: &str = "DX_DOCS_SCOPE";

fn is_package_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || "_.+@=,/-".contains(ch)
}

fn is_pattern(pattern: &str) -> bool {
    let after_repo = match pattern.strip_prefix('@') {
        Some(named) => {
            let canonical = named.strip_prefix('@').unwrap_or(named);
            canonical
                .trim_start_matches(|ch: char| ch.is_ascii_alphanumeric() || "_.+-".contains(ch))
        }
        None => pattern,
    };
    let Some(rest) = after_repo.strip_prefix("//") else {
        return false;
    };
    let (package, name) = match rest.split_once(':') {
        Some((package, name)) => (package, Some(name)),
        None => (rest, None),
    };
    package.chars().all(is_package_char)
        && name.is_none_or(|label| !label.is_empty() && label.chars().all(is_package_char))
}

/// Split the scope text into target patterns.
///
/// # Errors
///
/// Returns a message when the text is empty or holds a token that is not a target pattern.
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

/// Build the argument vector that runs dx lint over the scope.
///
/// # Errors
///
/// Returns the message from [`parse_scope`] when the scope is invalid.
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
