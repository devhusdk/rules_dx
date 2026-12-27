fn main() {}

#[cfg(all(test, target_arch = "wasm32"))]
mod browser_tests {
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn greets_by_name() {
        assert_eq!(checks_library::greet("browser"), "hello browser");
    }
}
