//! Runs a crashing SharpFuzz target under libfuzzer-dotnet and checks that `ipcs` lists none of its shared memory segments afterwards.

#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::exit_codes::{stderr, text};
    use std::fs;
    use std::process::Command;

    const CRASH_STATUS: i32 = 77;
    const RUNS: usize = 5;

    fn listed_segments() -> Vec<String> {
        let listing = Command::new("ipcs")
            .arg("-m")
            .run_output()
            .expect("ipcs starts");
        assert!(
            listing.status.success(),
            "ipcs -m failed:\n{}",
            stderr(&listing)
        );
        text(&listing.stdout)
            .lines()
            .filter_map(|line| line.split_whitespace().nth(1))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn crashing_runs_leave_no_shared_memory_segment() {
        let scratch = dx_test_scratch::tempdir("shm-release");
        let log = scratch.path().join("shm_ids");
        let libfuzzer = dx_testing::env_file("LIBFUZZER_DOTNET");
        let target = dx_testing::env_file("SHM_TARGET");
        let crash = dx_testing::env_file("CRASH_INPUT");
        for run in 0..RUNS {
            let output = Command::new(&libfuzzer)
                .arg(format!("--target_path={}", target.display()))
                .arg(&crash)
                .env("SHM_ID_LOG", &log)
                .run_output()
                .expect("libfuzzer-dotnet starts");
            assert_eq!(
                output.status.code(),
                Some(CRASH_STATUS),
                "run {run} exit, want {CRASH_STATUS}:\n{}\n{}",
                text(&output.stdout),
                stderr(&output)
            );
        }
        let ids = fs::read_to_string(&log).expect("harness logged its segment ids");
        let ids: Vec<&str> = ids.lines().collect();
        assert_eq!(ids.len(), RUNS, "logged segment ids: {ids:?}");
        let listed = listed_segments();
        let leaked: Vec<&&str> = ids
            .iter()
            .filter(|id| listed.iter().any(|segment| segment == **id))
            .collect();
        assert!(
            leaked.is_empty(),
            "segments left after crashing runs: {leaked:?}"
        );
    }
}
