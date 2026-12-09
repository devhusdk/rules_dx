"""Rust browser binaries and tests bundled with wasm-bindgen."""

load(
    "//rust/private:wasm_bindgen.bzl",
    _rust_wasm_bindgen_binary = "rust_wasm_bindgen_binary",
    _rust_wasm_bindgen_test = "rust_wasm_bindgen_test",
)

rust_wasm_bindgen_binary = _rust_wasm_bindgen_binary
rust_wasm_bindgen_test = _rust_wasm_bindgen_test
