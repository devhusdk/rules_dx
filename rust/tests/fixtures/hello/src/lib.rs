//! Hello fixture library.

use anyhow::{Context as _, Result};

/// Greets a name.
///
/// # Errors
///
/// Returns an error when the name is empty.
#[inline]
pub fn greet(name: &str) -> Result<String> {
    if name.is_empty() {
        anyhow::bail!("name must not be empty");
    }
    Ok(format!("Hello, {name}!"))
}

/// Adds two numbers, wrapping on overflow.
#[inline]
#[must_use]
pub const fn add(left: u64, right: u64) -> u64 {
    left.wrapping_add(right)
}

/// Parses a count.
///
/// # Errors
///
/// Returns an error when the text is not an unsigned integer.
#[inline]
pub fn parse_count(text: &str) -> Result<u64> {
    text.parse::<u64>()
        .with_context(|| format!("failed to parse count from {text:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greets_by_name() {
        assert_eq!(greet("world").unwrap(), "Hello, world!");
    }

    #[test]
    fn rejects_empty_name() {
        assert_eq!(greet("").unwrap_err().to_string(), "name must not be empty");
    }

    #[test]
    fn adds_numbers() {
        assert_eq!(add(2, 3), 5);
        assert_eq!(add(u64::MAX, 1), 0);
    }

    #[test]
    fn parses_counts() {
        assert_eq!(parse_count("42").unwrap(), 42);
        assert_eq!(
            parse_count("nope").unwrap_err().to_string(),
            "failed to parse count from \"nope\""
        );
    }
}
