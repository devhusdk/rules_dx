include!(env!("DX_BINDGEN_BINDINGS"));

#[cfg(test)]
mod tests {
    #[test]
    fn a_header_constant_reaches_rust() {
        assert_eq!(super::BINDGEN_SCALE, 3);
    }
}
