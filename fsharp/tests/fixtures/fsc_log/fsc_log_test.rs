//! Checks the fsc log names files relative to the execution root.

#[cfg(test)]
mod tests {
    use std::env;

    #[test]
    fn diagnostics_point_at_the_source_by_its_execroot_relative_path() {
        let rel = env::var("DX_FSC_LOG").expect("DX_FSC_LOG must name the log");
        let raw = dx_testing::read(&dx_testing::resolve_runfiles(&rel));
        let text = raw.trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}');
        assert!(
            text.starts_with("fsharp/tests/fixtures/fsc_log/Unused.fs(4,9): warning FS1182"),
            "{text:?}"
        );
        assert!(
            !text.contains("execroot") && !text.contains("sandbox"),
            "{text:?}"
        );
    }
}
