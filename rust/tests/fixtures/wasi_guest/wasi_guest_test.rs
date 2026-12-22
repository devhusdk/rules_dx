#[cfg(test)]
mod tests {
    #[test]
    fn ambient_environment_is_denied() {
        assert!(std::env::var_os("TEST_TMPDIR").is_none());
    }

    #[test]
    fn declared_environment_arrives() {
        assert_eq!(std::env::var("DX_WASI_DECLARED").as_deref(), Ok("declared"));
    }

    #[test]
    fn data_file_reads_back() {
        let input = std::env::var("DX_WASI_INPUT").unwrap();
        assert_eq!(
            std::fs::read_to_string(format!("/{input}")).unwrap(),
            "staged input\n"
        );
    }
}
