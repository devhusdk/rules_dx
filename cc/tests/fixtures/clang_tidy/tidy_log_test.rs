//! Checks the clang-tidy log names files relative to the execution root.

#[cfg(test)]
mod tests {
    use std::env;

    #[test]
    fn diagnostics_point_at_the_source_by_its_execroot_relative_path() {
        let rel = env::var("DX_DIRTY_LOG").expect("DX_DIRTY_LOG must name the log");
        let text = dx_testing::read(&dx_testing::resolve_runfiles(&rel));
        let diagnostics: Vec<&str> = text
            .lines()
            .filter(|line| {
                line.contains(": error:") || line.contains(": warning:") || line.contains(": note:")
            })
            .collect();
        assert!(!diagnostics.is_empty(), "no diagnostics in {text}");
        for line in diagnostics {
            assert!(
                line.starts_with("cc/tests/fixtures/clang_tidy/Dirty.c:"),
                "not a relative path: {line}"
            );
        }
        assert!(
            text.contains("Dirty.c:5:5: error: do not use 'else' after 'return'"),
            "{text}"
        );
    }
}
