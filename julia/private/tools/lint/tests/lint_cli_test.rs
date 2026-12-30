#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::assert_exit_code;
    use dx_testing::serve::{Answer, ToolServer};
    use dx_testing::{env_file, resolve_runfiles};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::sync::OnceLock;

    const FIXTURES: [&str; 3] = ["buggy.jl", "clean.jl", "unicode.jl"];

    fn lint(dir: &Path, report: &Path, config: &Path, files: &[PathBuf]) -> Output {
        Command::new(env_file("JULIA_LINT"))
            .arg("--root")
            .arg(dir)
            .arg("--scratch")
            .arg(dir.join("work"))
            .arg("--report")
            .arg(report)
            .arg("--config")
            .arg(config)
            .args(files)
            .env("TMPDIR", dir)
            .run_output()
            .unwrap_or_else(|error| panic!("spawn: {error}"))
    }

    fn lint_all() -> String {
        let scratch = dx_test_scratch::tempdir("julia-lint");
        let dir = scratch.path();
        let files: Vec<_> = FIXTURES
            .iter()
            .map(|fixture| {
                let source = resolve_runfiles(&format!(
                    "_main/julia/private/tools/lint/tests/testdata/{fixture}"
                ));
                let file = dir.join(fixture);
                let copied =
                    fs::copy(&source, &file).unwrap_or_else(|error| panic!("copy: {error}"));
                assert!(copied > 0u64);
                file
            })
            .collect();
        let report = dir.join("report.json");
        let config = dir.join("mine.toml");
        fs::write(&config, "").unwrap();
        let out = lint(dir, &report, &config, &files);
        assert_exit_code(&out, 0);
        fs::read_to_string(report).unwrap()
    }

    fn report_of(fixture: &str) -> String {
        static REPORT: OnceLock<String> = OnceLock::new();
        let file = format!("{fixture}\",");
        REPORT
            .get_or_init(lint_all)
            .lines()
            .filter(|line| line.contains(&file))
            .fold(String::new(), |mut acc, line| {
                acc.push_str(line);
                acc.push('\n');
                acc
            })
    }

    #[test]
    fn clean_file_gives_an_empty_report() {
        assert_eq!(report_of("clean.jl"), "");
    }

    #[test]
    fn findings_carry_rule_and_position() {
        let body = report_of("buggy.jl");
        assert!(body.contains("\"v\":1"), "{body}");
        assert!(body.contains("\"rule\":\"index_from_length\""), "{body}");
        assert!(body.contains("\"line\":3,\"col\":9"), "{body}");
        assert!(body.contains("\"rule\":\"const_if_condition\""), "{body}");
    }

    #[test]
    fn columns_count_characters_not_bytes() {
        let body = report_of("unicode.jl");
        assert!(body.contains("\"line\":3,\"col\":17"), "{body}");
    }

    fn lint_with_config(text: &str) -> (Output, String) {
        let scratch = dx_test_scratch::tempdir("julia-lint-config");
        let dir = scratch.path();
        let source = resolve_runfiles("_main/julia/private/tools/lint/tests/testdata/buggy.jl");
        let files = ["plain", "strict", "skipped"].map(|name| {
            let file = dir.join(name).join("buggy.jl");
            fs::create_dir_all(dir.join(name)).unwrap();
            assert!(fs::copy(&source, &file).unwrap() > 0u64);
            file
        });
        let config = dir.join("mine.toml");
        let report = dir.join("report.json");
        fs::write(&report, "").unwrap();
        fs::write(&config, text).unwrap();
        let out = lint(dir, &report, &config, &files);
        (out, fs::read_to_string(&report).unwrap())
    }

    #[test]
    fn the_config_applies_from_the_root() {
        let (out, body) = lint_with_config(concat!(
            "exclude = [\"skipped/**\"]\n",
            "[rules]\n",
            "index_from_length = \"off\"\n",
            "[[override]]\n",
            "paths = [\"strict/**\"]\n",
            "rules = { index_from_length = \"error\" }\n"
        ));
        assert_exit_code(&out, 0);
        let severity = "\"severity\":\"error\",\"rule\":\"index_from_length\"";
        for (dir, index_from_length, const_if_condition) in [
            ("plain", false, true),
            ("strict", true, true),
            ("skipped", false, false),
        ] {
            let found = |rule: &str| {
                body.lines()
                    .any(|line| line.contains(dir) && line.contains(rule))
            };
            assert_eq!(found("index_from_length"), index_from_length, "{body}");
            assert_eq!(found(severity), index_from_length, "{body}");
            assert_eq!(found("const_if_condition"), const_if_condition, "{body}");
        }
    }

    #[test]
    fn unknown_config_names_are_a_tool_failure() {
        let (out, body) = lint_with_config("no_such_key = 1\n[rules]\nno_such_rule = \"off\"\n");
        assert_exit_code(&out, 2);
        assert_eq!(body, "");
        let stderr = String::from_utf8_lossy(&out.stderr);
        for name in ["no_such_key", "no_such_rule"] {
            assert!(stderr.contains(name), "{name}: {stderr}");
        }
    }

    #[test]
    fn one_server_answers_as_fresh_runs_do() {
        let scratch = dx_test_scratch::tempdir("julia-lint-serve");
        let dir = scratch.path().join("ünï 'code'");
        fs::create_dir_all(&dir).unwrap();
        let config = dir.join("mine.toml");
        let report = dir.join("report.json");
        fs::write(&config, "").unwrap();
        let missing = dir.join("a \"b\" \\c\td\ne\u{1}ø.jl");
        let mut sources: Vec<PathBuf> = FIXTURES
            .iter()
            .map(|fixture| {
                let source = resolve_runfiles(&format!(
                    "_main/julia/private/tools/lint/tests/testdata/{fixture}"
                ));
                let file = dir.join(fixture);
                assert!(fs::copy(&source, &file).unwrap() > 0u64);
                file
            })
            .collect();
        sources.push(missing);
        let mut command = Command::new(env_file("JULIA_LINT"));
        let _command = command.env("TMPDIR", &dir);
        let mut server = ToolServer::start(&mut command);
        for source in &sources {
            fs::write(&report, "").unwrap();
            let out = lint(&dir, &report, &config, std::slice::from_ref(source));
            let fresh = (
                Answer {
                    code: out.status.code().unwrap(),
                    stdout: String::from_utf8(out.stdout).unwrap(),
                    stderr: String::from_utf8(out.stderr).unwrap(),
                },
                fs::read_to_string(&report).unwrap(),
            );
            fs::write(&report, "").unwrap();
            let work = dir.join("work");
            let argv = [
                "--root",
                dir.to_str().unwrap(),
                "--scratch",
                work.to_str().unwrap(),
                "--report",
                report.to_str().unwrap(),
                "--config",
                config.to_str().unwrap(),
                source.to_str().unwrap(),
            ];
            let answer = server.ask(&dir, &argv).unwrap();
            let reused = (answer, fs::read_to_string(&report).unwrap());
            assert_eq!(reused, fresh, "{}", source.display());
        }
    }

    #[test]
    fn missing_arguments_are_a_tool_failure() {
        let bin = env_file("JULIA_LINT");
        let out = Command::new(bin).run_output().unwrap();
        assert_exit_code(&out, 2);
    }
}
