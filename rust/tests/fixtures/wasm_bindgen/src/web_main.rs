//! Prints the greeting of the `wasm_bindgen` fixture for the browser build, which links `wasm_bindgen` implicitly.

use wasm_bindgen as _;

fn main() {
    println!("{}", wasm_hello::greeting("wasm"));
}

#[cfg(test)]
mod browser_tests;
