#[cfg(test)]
mod tests {
    use dx_testing::{contains_bytes, env_file, read_bytes};

    #[test]
    fn a_resource_file_can_include_a_header_and_use_its_macros() {
        let greeting: Vec<u8> = "hello from a macro"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(contains_bytes(
            &read_bytes(&env_file("GREETING_RES")),
            &greeting
        ));
    }
}
