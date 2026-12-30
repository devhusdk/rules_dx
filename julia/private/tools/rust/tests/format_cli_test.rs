#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::assert_exit_code;
    use dx_testing::env_file;
    use dx_testing::serve::{Answer, ToolServer};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    const DIRTY: &str = "function f(a)\n        return a + 1\nend\n";
    const CLEAN: &str = "function f(a)\n    return a + 1\nend\n";
    const BROKEN: &str = "function f(\n    x = 1 +\n";

    fn source(dir: &Path, name: &str, text: &str) -> PathBuf {
        let file = dir.join(format!("{name}.jl"));
        fs::write(&file, text).unwrap_or_else(|error| panic!("write: {error}"));
        file
    }

    fn run(mode: &str, files: &[&Path]) -> Output {
        let bin = env_file("JULIA_FORMAT");
        Command::new(bin)
            .arg(mode)
            .args(files)
            .run_output()
            .unwrap_or_else(|error| panic!("spawn: {error}"))
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8(bytes.to_vec()).unwrap_or_else(|error| panic!("utf8: {error}"))
    }

    #[test]
    fn clean_file_passes() {
        let scratch = dx_test_scratch::tempdir("julia-format");
        let file = source(scratch.path(), "clean", CLEAN);
        let out = run("--check", &[&file]);
        assert_exit_code(&out, 0);
        assert_eq!(out.stdout, Vec::<u8>::new(), "stdout is empty");
    }

    #[test]
    fn dirty_file_is_listed_then_fixed() {
        let scratch = dx_test_scratch::tempdir("julia-format");
        let file = source(scratch.path(), "dirty", DIRTY);
        let out = run("--check", &[&file]);
        assert_exit_code(&out, 1);
        assert_eq!(text(&out.stdout), format!("{}\n", file.display()));
        assert_eq!(fs::read_to_string(&file).unwrap(), DIRTY);
        let fixed = run("--apply", &[&file]);
        assert_exit_code(&fixed, 0);
        assert_eq!(fs::read_to_string(&file).unwrap(), CLEAN);
        assert_exit_code(&run("--check", &[&file]), 0);
    }

    #[test]
    fn syntax_error_reports_position_and_is_never_written() {
        let scratch = dx_test_scratch::tempdir("julia-format");
        let file = source(scratch.path(), "broken", BROKEN);
        for mode in ["--check", "--apply"] {
            let out = run(mode, &[&file]);
            assert_exit_code(&out, 1);
            assert_eq!(out.stdout, Vec::<u8>::new(), "stdout is empty");
            let stderr = text(&out.stderr);
            assert!(
                stderr.starts_with(&format!("{}:2:13: error: ", file.display())),
                "{stderr}"
            );
            assert_eq!(fs::read_to_string(&file).unwrap(), BROKEN);
        }
    }

    #[test]
    fn one_server_answers_as_fresh_runs_do() {
        let scratch = dx_test_scratch::tempdir("julia-format-serve");
        let dir = scratch.path().join("ünï 'code'");
        fs::create_dir_all(&dir).unwrap();
        let mut server = ToolServer::start(&mut Command::new(env_file("JULIA_FORMAT")));
        let cases = [
            (source(&dir, "clean", CLEAN), Some(CLEAN)),
            (source(&dir, "dirty", DIRTY), Some(DIRTY)),
            (source(&dir, "broken", BROKEN), Some(BROKEN)),
            (dir.join("missing.jl"), None),
        ];
        for (file, written) in &cases {
            for mode in ["--check", "--apply"] {
                let restore = || {
                    if let Some(text) = written {
                        fs::write(file, text).unwrap();
                    }
                };
                restore();
                let out = run(mode, &[file]);
                let fresh = (
                    Answer {
                        code: out.status.code().unwrap(),
                        stdout: text(&out.stdout),
                        stderr: text(&out.stderr),
                    },
                    fs::read_to_string(file).ok(),
                );
                restore();
                let answer = server.ask(&dir, &[mode, file.to_str().unwrap()]).unwrap();
                let reused = (answer, fs::read_to_string(file).ok());
                assert_eq!(reused, fresh, "{mode} {}", file.display());
            }
        }
    }

    #[test]
    fn a_server_reads_every_escape_in_a_request() {
        let scratch = dx_test_scratch::tempdir("julia-format-escape");
        let missing = scratch.path().join("a \"b\" \\c\td\ne\u{1}ø.jl");
        let missing = missing.to_str().unwrap();
        let mut server = ToolServer::start(&mut Command::new(env_file("JULIA_FORMAT")));
        let answer = server.ask(scratch.path(), &["--check", missing]).unwrap();
        assert_eq!(answer.code, 2);
        assert!(
            answer.stderr.starts_with(&format!("{missing}: error: ")),
            "{}",
            answer.stderr
        );
    }

    #[test]
    fn missing_file_is_a_tool_failure() {
        let out = run("--check", &[Path::new("/nonexistent/missing.jl")]);
        assert_exit_code(&out, 2);
        assert_eq!(out.stdout, Vec::<u8>::new(), "stdout is empty");
    }
}
