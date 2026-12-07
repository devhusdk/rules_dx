//! Prints the greeting of the `wasm_bindgen` fixture.

fn main() {
    println!("{}", wasm_hello::greeting("wasm"));
}

#[cfg(test)]
mod browser_tests;
