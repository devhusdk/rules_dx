use wasm_bindgen::prelude::*;

#[must_use]
#[inline]
pub fn greeting(name: &str) -> String {
    format!("Hello from wasm, {name}!")
}

#[wasm_bindgen]
#[must_use]
#[inline]
pub fn greet(name: &str) -> String {
    greeting(name)
}

#[wasm_bindgen]
#[must_use]
#[inline]
pub fn add(left: u32, right: u32) -> u32 {
    left + right
}

#[wasm_bindgen(inline_js = "export function snippet_add(left, right) { return left + right; }")]
unsafe extern "C" {
    fn snippet_add(left: u32, right: u32) -> u32;
}

#[wasm_bindgen]
#[must_use]
#[inline]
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
