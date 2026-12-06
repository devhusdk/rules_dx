//! Greeting library of the `wasm_bindgen` fixture.

use wasm_bindgen::prelude::*;

/// Greeting for the given name.
#[must_use]
pub fn greeting(name: &str) -> String {
    format!("Hello from wasm, {name}!")
}

/// `wasm_bindgen` export of `greeting`.
#[wasm_bindgen]
#[must_use]
pub fn greet(name: &str) -> String {
    greeting(name)
}

/// Sums two numbers.
#[wasm_bindgen]
#[must_use]
pub fn add(left: u32, right: u32) -> u32 {
    left + right
}

#[wasm_bindgen(inline_js = "export function snippet_add(left, right) { return left + right; }")]
unsafe extern "C" {
    fn snippet_add(left: u32, right: u32) -> u32;
}

/// Sums two numbers through the inline JavaScript snippet.
#[wasm_bindgen]
#[must_use]
pub fn add_via_snippet(left: u32, right: u32) -> u32 {
    snippet_add(left, right)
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
