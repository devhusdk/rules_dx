#[cfg(test)]
mod tests {
    use dx_testing::{env_file as file, env_text as text};

    fn compile(source: &str) -> dx_testing::Run {
        let clang = file("DX_CLANG");
        let std_flag = text("DX_STD");
        let path = file(source).to_string_lossy().into_owned();
        dx_testing::run(
            &clang,
            &[
                "-fsyntax-only",
                "-Wall",
                "-Wextra",
                "-Werror",
                std_flag.as_str(),
                path.as_str(),
            ],
            &[],
        )
        .expect("clang runs")
    }

    fn tidy(source: &str) -> dx_testing::Run {
        let tool = file("DX_CLANG_TIDY");
        let std_flag = text("DX_STD");
        let path = file(source).to_string_lossy().into_owned();
        dx_testing::run(
            &tool,
            &[
                "--checks=-*,readability-braces-around-statements",
                "--warnings-as-errors=*",
                path.as_str(),
                "--",
                std_flag.as_str(),
            ],
            &[],
        )
        .expect("clang-tidy runs")
    }

    #[test]
    fn clean_source_compiles_and_lints() {
        let built = compile("DX_CLEAN");
        assert!(built.status.success(), "{}", built.combined());
        let linted = tidy("DX_CLEAN");
        assert!(linted.status.success(), "{}", linted.combined());
    }

    #[test]
    fn syntax_error_is_rejected() {
        let run = compile("DX_SYNTAX");
        assert!(!run.status.success());
        assert!(run.stderr.contains("expected"), "{}", run.stderr);
    }

    #[test]
    fn type_error_is_rejected() {
        let run = compile("DX_TYPE");
        assert!(!run.status.success());
        assert!(run.stderr.contains("error:"), "{}", run.stderr);
    }

    #[test]
    fn lint_finding_is_an_error() {
        let run = tidy("DX_LINT");
        assert!(!run.status.success());
        assert!(
            run.combined()
                .contains("readability-braces-around-statements"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn config_reports_unused_function_and_parameter() {
        let tool = file("DX_CLANG_TIDY");
        let policy = file("DX_TIDY_CONFIG").to_string_lossy().into_owned();
        let config = format!("--config-file={policy}");
        let std_flag = text("DX_STD");
        let path = file("DX_UNUSED").to_string_lossy().into_owned();
        let run = dx_testing::run(
            &tool,
            &[
                config.as_str(),
                path.as_str(),
                "--",
                "-Wall",
                std_flag.as_str(),
            ],
            &[],
        )
        .expect("clang-tidy runs");
        let out = run.combined();
        assert!(out.contains("misc-unused-parameters"), "{out}");
        assert!(out.contains("clang-diagnostic-unused-function"), "{out}");
    }

    fn config_output(source: &str) -> String {
        let tool = file("DX_CLANG_TIDY");
        let policy = file("DX_TIDY_CONFIG").to_string_lossy().into_owned();
        let config = format!("--config-file={policy}");
        let std_flag = text("DX_STD");
        let path = file(source).to_string_lossy().into_owned();
        dx_testing::run(
            &tool,
            &[config.as_str(), path.as_str(), "--", std_flag.as_str()],
            &[],
        )
        .expect("clang-tidy runs")
        .combined()
    }

    #[test]
    fn config_fails_on_bug_and_style_checks() {
        for (source, check) in [
            ("DX_MODERNIZE", "modernize-use-using"),
            ("DX_MODERNIZE", "misc-unused-parameters"),
            ("DX_FINDINGS", "cert-err34-c"),
            ("DX_FINDINGS", "readability-magic-numbers"),
            ("DX_FINDINGS", "misc-use-internal-linkage"),
        ] {
            let out = config_output(source);
            assert!(
                out.split(['[', ',', ']']).any(|tag| tag == check),
                "{source} {check}: {out}"
            );
        }
    }
}
