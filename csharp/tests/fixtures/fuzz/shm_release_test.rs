#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::exit_codes::{stderr, text};
    use std::fs;
    use std::path::Path;
    use std::process::{Command, Output};
    use std::thread;

    const CRASH_STATUS: i32 = 77;
    const RUNS: usize = 5;
    const FUZZERS: usize = 8;
    const LARGE_INPUT: usize = 100_000;

    fn fuzzer(log: &Path, input: &Path) -> Command {
        let mut command = Command::new(dx_testing::env_file("LIBFUZZER_DOTNET"));
        let target = dx_testing::env_file("SHM_TARGET");
        let _command = command
            .arg(format!("--target_path={}", target.display()))
            .arg(input)
            .env("SHM_ID_LOG", log);
        command
    }

    fn assert_crashed(run: &str, output: &Output) {
        assert_eq!(
            output.status.code(),
            Some(CRASH_STATUS),
            "{run} exit, want {CRASH_STATUS}:\n{}\n{}",
            text(&output.stdout),
            stderr(output)
        );
    }

    #[cfg(target_os = "linux")]
    fn segment_table() -> String {
        fs::read_to_string("/proc/sysvipc/shm").expect("shared memory table")
    }

    #[cfg(target_os = "macos")]
    fn segment_table() -> String {
        let listing = Command::new("/usr/bin/ipcs")
            .args(["-m", "-o"])
            .run_output()
            .expect("ipcs starts");
        assert!(
            listing.status.success(),
            "ipcs -m -o failed:\n{}",
            stderr(&listing)
        );
        text(&listing.stdout)
    }

    fn segments_without_a_process() -> Vec<String> {
        segment_table()
            .lines()
            .filter_map(|line| {
                let mut columns = line.split_whitespace().skip(1);
                let id = columns.next()?;
                let attached = columns.nth(4)?;
                (attached == "0").then(|| id.to_owned())
            })
            .collect()
    }

    #[test]
    fn crashing_runs_leave_no_shared_memory_segment() {
        let scratch = dx_test_scratch::tempdir("shm-release");
        let log = scratch.path().join("shm_ids");
        let crash = dx_testing::env_file("CRASH_INPUT");
        for run in 0..RUNS {
            let output = fuzzer(&log, &crash)
                .run_output()
                .expect("libfuzzer-dotnet starts");
            assert_crashed(&format!("run {run}"), &output);
        }
        let ids = fs::read_to_string(&log).expect("harness logged its segment ids");
        let ids: Vec<&str> = ids.lines().collect();
        assert_eq!(ids.len(), RUNS, "logged segment ids: {ids:?}");
        let abandoned = segments_without_a_process();
        let leaked: Vec<&&str> = ids
            .iter()
            .filter(|id| abandoned.iter().any(|segment| segment == **id))
            .collect();
        assert!(
            leaked.is_empty(),
            "segments left after crashing runs: {leaked:?}"
        );
    }

    #[test]
    fn eight_fuzzers_run_at_once() {
        let scratch = dx_test_scratch::tempdir("shm-many");
        let log = scratch.path().join("shm_ids");
        let crash = dx_testing::env_file("CRASH_INPUT");
        thread::scope(|scope| {
            for index in 0..FUZZERS {
                let (log, crash) = (&log, &crash);
                let _handle = scope.spawn(move || {
                    let output = fuzzer(log, crash)
                        .run_output()
                        .expect("libfuzzer-dotnet starts");
                    assert_crashed(&format!("fuzzer {index}"), &output);
                });
            }
        });
    }

    #[test]
    fn a_large_input_reaches_the_target_as_a_file_and_from_a_corpus() {
        let scratch = dx_test_scratch::tempdir("shm-large");
        let log = scratch.path().join("shm_ids");
        let corpus = scratch.path().join("corpus");
        let input = corpus.join("nested/large");
        fs::create_dir_all(corpus.join("nested")).expect("corpus directory");
        fs::write(&input, "F".repeat(LARGE_INPUT)).expect("large input");
        for path in [&input, &corpus] {
            let output = fuzzer(&log, path)
                .current_dir(scratch.path())
                .run_output()
                .expect("libfuzzer-dotnet starts");
            assert_crashed(&path.display().to_string(), &output);
        }
    }
}
