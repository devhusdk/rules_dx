//! Greeting fixture library.

/// Returns the greeting for `name`.
#[inline]
#[must_use]
pub fn greet(name: &str) -> String {
    format!("hello {name}")
}
