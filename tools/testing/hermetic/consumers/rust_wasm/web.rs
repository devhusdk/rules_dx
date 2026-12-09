use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[must_use]
pub fn greeting() -> String {
    "Hello from a Wasm consumer".to_owned()
}

fn main() {
    println!("{}", greeting());
}
