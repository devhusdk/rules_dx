//! Prints the greeting of the `wasm_bindgen` fixture for the browser build, which gets `wasm_bindgen` through `wasm_hello`.

fn main() {
    println!("{}", wasm_hello::greeting("wasm"));
}

#[cfg(test)]
mod browser_tests;
