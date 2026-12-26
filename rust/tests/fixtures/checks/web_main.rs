use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[must_use]
pub fn greeting() -> String {
    "hello browser".to_owned()
}

fn main() {}
