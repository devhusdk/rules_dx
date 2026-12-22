#[cfg(test)]
mod tests {
    #[test]
    fn diagnostics_point_at_the_source_by_its_execroot_relative_path() {
        let raw = dx_testing::read(&dx_testing::env_file("DX_FSC_LOG"));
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

    #[test]
    fn a_nullable_target_gets_nullness_warnings() {
        let text = dx_testing::read(&dx_testing::env_file("DX_FSC_NULLNESS_LOG"));
        assert!(
            text.contains("Nullness.fs(4,") && text.contains("FS3261"),
            "{text:?}"
        );
    }
}
