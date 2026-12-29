#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::exit_codes::{stderr, text};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    const PLANTED_CRASH_STATUS: i32 = 77;

    const SET_BY_BAZEL_TEST: [&str; 3] = ["RUNFILES_DIR", "RUNFILES_MANIFEST_FILE", "TEST_SRCDIR"];

    fn runner(words: &[&str]) -> Command {
        let mut command = Command::new(dx_testing::env_file("FUZZ_RUN"));
        let _args = command.args(words);
        for name in SET_BY_BAZEL_TEST {
            let _unset = command.env_remove(name);
        }
        command
    }

    fn describe(run: &Output) -> String {
        format!("{}\n{}", text(&run.stdout), stderr(run))
    }

    fn crash_file(out: &Path) -> PathBuf {
        fs::read_dir(out)
            .unwrap_or_else(|error| panic!("no output directory {}: {error}", out.display()))
            .map(|entry| entry.expect("output entry").path())
            .find(|path| {
                path.is_file()
                    && path
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().starts_with("crash-"))
            })
            .unwrap_or_else(|| panic!("no crash file in {}", out.display()))
    }

    #[test]
    fn finds_and_reproduces_the_planted_crash() {
        let scratch = dx_test_scratch::tempdir("fuzz-run");
        let seeds = std::env::var("FUZZ_SEED").ok().map(|rel| {
            dx_testing::resolve_runfiles(&rel)
                .parent()
                .expect("seed directory")
                .to_path_buf()
        });
        let commands = dx_testing::env_text("FUZZ_COMMANDS");
        let options = dx_testing::env_text("FUZZ_OPTIONS");
        let reproducible = std::env::var_os("FUZZ_REPRODUCIBLE").is_some();
        for (index, line) in commands.split(';').enumerate() {
            let words: Vec<&str> = line.split_whitespace().collect();
            let find_crash = |out: PathBuf| {
                let mut find = runner(&words);
                let _options = find.args(options.split_whitespace());
                if let Some(corpus) = &seeds {
                    let _corpus = find.arg("--corpus").arg(corpus);
                }
                let found = find
                    .arg("--out")
                    .arg(&out)
                    .run_output()
                    .expect("runner starts");
                assert_eq!(
                    found.status.code(),
                    Some(PLANTED_CRASH_STATUS),
                    "runner exit for {line}, want {PLANTED_CRASH_STATUS}:\n{}",
                    describe(&found)
                );
                crash_file(&out)
            };
            let crash = find_crash(scratch.path().join(format!("out-{index}")));
            if reproducible {
                let again = find_crash(scratch.path().join(format!("again-{index}")));
                assert_eq!(
                    crash.file_name(),
                    again.file_name(),
                    "two runs of {line} from one seed found different inputs"
                );
            }
            let repro = runner(&words)
                .arg("--repro")
                .arg(&crash)
                .run_output()
                .expect("repro starts");
            assert!(
                !repro.status.success(),
                "repro of {line} did not fail:\n{}",
                describe(&repro)
            );
            let missing = scratch.path().join("no-such-input");
            let unread = runner(&words)
                .arg("--repro")
                .arg(&missing)
                .run_output()
                .expect("repro starts");
            assert!(
                !unread.status.success() && describe(&unread).contains("no-such-input"),
                "repro of a missing file with {line} passed or ran something else:\n{}",
                describe(&unread)
            );
        }
    }
}
