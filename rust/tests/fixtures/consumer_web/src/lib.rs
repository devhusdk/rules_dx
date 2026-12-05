//! Web consumer fixture library.

use wasm_bindgen::prelude::*;

/// Builds the greeting text.
#[inline]
#[must_use]
pub fn greeting(name: &str) -> String {
    format!("Hello from {name}!")
}

/// Greets from the browser.
#[wasm_bindgen]
#[inline]
#[must_use]
pub fn greet(name: &str) -> String {
    greeting(name)
}

/// Adds two numbers.
#[wasm_bindgen]
#[inline]
#[must_use]
pub const fn add(left: u32, right: u32) -> u32 {
    left.wrapping_add(right)
}

#[cfg(test)]
mod tests {
    use super::{add, greeting};

    #[test]
    fn greeting_mentions_name() {
        assert!(greeting("dx").contains("dx"));
    }

    #[test]
    fn add_sums() {
        assert_eq!(add(40, 2), 42);
    }
}
