#[cfg(test)]
mod tests {
    #[test]
    fn diagnostics_point_at_the_source_by_its_execroot_relative_path() {
        let raw = dx_testing::read(&dx_testing::env_file("DX_FSC_LOG"));
        let text = raw
            .trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
            .replace('\\', "/");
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

    #[test]
    fn every_declared_target_framework_is_checked() {
        let log = |name| dx_testing::read(&dx_testing::env_file_ending("DX_FSC_MATRIX_LOGS", name));
        let net8 = log("net8.0.log");
        let net10 = log("net10.0.log");
        assert!(net8.contains("Matrix.fs(7,9): warning FS1182"), "{net8:?}");
        assert!(!net10.contains("FS1182"), "{net10:?}");
    }

    #[test]
    fn a_signed_target_with_a_resource_has_no_diagnostics() {
        let text = dx_testing::read(&dx_testing::env_file("DX_FSC_SIGNED_LOG"));
        let text = text.trim_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}');
        assert!(text.is_empty(), "{text:?}");
    }
}
