//! Web-target `wasm_bindgen` module of the fixture.

use wasm_bindgen::prelude::wasm_bindgen;

/// Greeting of the fixture that gets `wasm_bindgen` implicitly.
#[must_use]
#[wasm_bindgen]
pub fn implicit_greeting() -> String {
    "Hello from an implicit wasm_bindgen dep".to_owned()
}

fn main() {
    println!("{}", implicit_greeting());
}
