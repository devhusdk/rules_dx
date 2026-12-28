"""The wasm-bindgen outputs that Rust binaries hand to JavaScript rules."""

visibility("//...")

DxWasmBindgenInfo = provider(
    doc = "Outputs of one wasm-bindgen bundle.",
    fields = {
        "js": "Depset of the JavaScript files.",
        "snippets": "The snippets directory, or None.",
        "ts": "Depset of the TypeScript declarations.",
        "wasm": "The .wasm file, or None.",
    },
)
