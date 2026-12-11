#[cfg(test)]
mod tests {
    use dx_testing::assert_exit_code;
    use dx_testing::assert_success;
    use dx_testing::{env_file, path_text, run};

    fn selene(source: &str) -> dx_testing::Run {
        let config = path_text(&env_file("SELENE_CONFIG"));
        let source_path = path_text(&env_file(source));
        run(
            &env_file("SELENE"),
            &[
                "--config",
                &config,
                "--display-style",
                "json2",
                "--color",
                "Never",
                "--no-exclude",
                "--num-threads",
                "1",
                &source_path,
            ],
            &[],
        )
        .expect("selene runs")
    }

    #[test]
    fn version_is_reported() {
        let out = run(&env_file("SELENE"), &["--version"], &[]).expect("selene runs");
        assert_success(&out);
        let version = out
            .stdout
            .trim()
            .strip_prefix("selene ")
            .unwrap_or_else(|| panic!("unexpected version output: {}", out.stdout));
        let parts: Vec<&str> = version.split('.').collect();
        assert!(
            parts.len() >= 3usize
                && parts
                    .iter()
                    .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit())),
            "not a version: {version}"
        );
    }

    #[test]
    fn lua54_source_is_clean() {
        let out = selene("LUA54_VALID");
        assert!(
            out.status.success(),
            "lua54 fixture rejected:\n{}",
            out.combined()
        );
        assert!(
            out.stdout
                .contains(r#""type":"Summary","errors":0,"warnings":0,"parse_errors":0"#),
            "lua54 fixture not clean:\n{}",
            out.combined()
        );
    }

    #[test]
    fn undefined_variable_is_reported() {
        let out = selene("UNDEFINED_VARIABLE");
        assert_exit_code(&out, 1);
        assert!(
            out.stdout.contains(r#""code":"undefined_variable""#),
            "undefined_variable not reported:\n{}",
            out.combined()
        );
    }
}
