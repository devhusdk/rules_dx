#![deny(clippy::indexing_slicing, clippy::string_slice)]
use wasm_bindgen::prelude::wasm_bindgen;

/// Returns the greeting exported to the browser.
#[wasm_bindgen]
#[must_use]
pub fn greeting() -> String {
    "Hello from a Wasm consumer".to_owned()
}

fn main() {
    println!("{}", greeting());
}
