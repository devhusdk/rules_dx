fn main() {}

#[cfg(all(test, target_arch = "wasm32"))]
mod browser_tests {
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn reads_through_a_pointer() {
        let value = 7_u8;
        // SAFETY: the pointer comes from a live, initialized and aligned `u8`.
        let read = unsafe { core::ptr::from_ref(&value).read() };
        assert_eq!(read, 7);
    }
}
