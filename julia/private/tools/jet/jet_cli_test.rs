#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::assert_exit_code;
    use dx_testing::env_file;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    fn run(dir: &Path, source: &str) -> (Output, PathBuf) {
        fs::write(dir.join("source.jl"), source).unwrap_or_else(|error| panic!("source: {error}"));
        let config = dir.join("config.toml");
        fs::write(&config, "includes = []\nroots = [\"source.jl\"]\n")
            .unwrap_or_else(|error| panic!("config: {error}"));
        let report = dir.join("report.json");
        let bin = env_file("JULIA_JET");
        let out = Command::new(bin)
            .arg("--config")
            .arg(&config)
            .arg("--scratch")
            .arg(dir)
            .arg("--report")
            .arg(&report)
            .env("TMPDIR", dir)
            .run_output()
            .unwrap_or_else(|error| panic!("spawn: {error}"));
        (out, report)
    }

    #[test]
    fn clean_file_gives_an_empty_report() {
        let scratch = dx_test_scratch::tempdir("julia-jet");
        let (out, report) = run(scratch.path(), "module Clean\nadd(a, b) = a + b\nend\n");
        assert_exit_code(&out, 0);
        assert_eq!(fs::read_to_string(report).unwrap(), "");
    }

    #[test]
    fn undefined_global_is_reported_at_its_line() {
        let scratch = dx_test_scratch::tempdir("julia-jet");
        let (out, report) = run(
            scratch.path(),
            "module Buggy\nfunction total(x)\n    return x + missing_global\nend\nend\n",
        );
        assert_exit_code(&out, 0);
        let body = fs::read_to_string(report).unwrap();
        assert!(body.contains("\"v\":1"), "{body}");
        assert!(body.contains("\"kind\":\"UndefVarError\""), "{body}");
        assert!(body.contains("source.jl\",\"line\":3"), "{body}");
    }

    #[test]
    fn syntax_error_is_reported_in_one_line_without_the_source() {
        let scratch = dx_test_scratch::tempdir("julia-jet");
        let (out, report) = run(scratch.path(), "module Broken\nadd(a, b) = (a + b\nend\n");
        assert_exit_code(&out, 0);
        let body = fs::read_to_string(report).unwrap();
        assert!(body.contains("\"kind\":\"ParseError\""), "{body}");
        assert!(body.contains("\"message\":\"Syntax error: "), "{body}");
        assert!(!body.contains("module Broken"), "{body}");
    }

    #[test]
    fn branch_on_a_possibly_missing_comparison_is_reported() {
        let scratch = dx_test_scratch::tempdir("julia-jet");
        let (out, report) = run(
            scratch.path(),
            "module Maybe\npick(x::Union{Int,Missing}) = x == 1 ? 1 : 2\nend\n",
        );
        assert_exit_code(&out, 0);
        let body = fs::read_to_string(report).unwrap();
        assert!(body.contains("\"kind\":\"NonBooleanCondError\""), "{body}");
    }

    #[test]
    fn code_that_jet_only_approximates_is_reported() {
        let scratch = dx_test_scratch::tempdir("julia-jet");
        fs::write(scratch.path().join("part.jl"), "part() = 1\n").unwrap();
        let (out, report) = run(
            scratch.path(),
            "module Mapped\ninclude(identity, \"part.jl\")\nend\n",
        );
        assert_exit_code(&out, 0);
        let body = fs::read_to_string(report).unwrap();
        assert!(body.contains("\"kind\":\"UnsupportedFeature\""), "{body}");
    }

    #[test]
    fn missing_arguments_are_a_tool_failure() {
        let bin = env_file("JULIA_JET");
        let out = Command::new(bin).run_output().unwrap();
        assert_exit_code(&out, 2);
    }
}
