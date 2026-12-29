use super::*;
use alloc::collections::BTreeMap;
use dx_test_wait::time_left;
use std::fs;

fn probe(flags: &[&str]) -> Command {
    let mut command = Command::new(dx_testing::process_probe());
    let _: &mut Command = command.args(flags);
    command
}

#[test]
fn captures_both_streams_and_the_exit_code() {
    let _fork = dx_testing::forking();
    let captured = run_captured(
        &mut probe(&["--stdout-text=out", "--stderr-text=err", "--exit-code=3"]),
        time_left(),
    )
    .expect("runs");
    assert_eq!(captured.code, Some(3i32));
    assert!(!captured.success());
    assert_eq!(captured.stdout_text(), "out");
    assert_eq!(captured.stderr_text(), "err");
}

#[test]
fn checked_run_reports_stderr_of_a_failure() {
    let _fork = dx_testing::forking();
    let error = run_checked(
        &mut probe(&["--stderr-text=  boom\n", "--exit-code=2"]),
        time_left(),
    )
    .expect_err("non-zero exit fails");
    assert_eq!(error.stderr(), "boom");
    let text = error.to_string();
    assert!(text.ends_with("failed with exit 2: boom"), "{text}");
}

#[test]
fn a_failure_without_stderr_names_the_exit_code() {
    let _fork = dx_testing::forking();
    let error =
        run_checked(&mut probe(&["--exit-code=4"]), time_left()).expect_err("non-zero exit fails");
    assert!(error.to_string().ends_with("failed with exit 4"), "{error}");
}

#[test]
fn checked_run_returns_output_of_a_success() {
    let _fork = dx_testing::forking();
    let captured =
        run_checked(&mut probe(&["--stdout-text=ok"]), time_left()).expect("zero exit passes");
    assert_eq!(captured.stdout_text(), "ok");
}

#[cfg(unix)]
#[test]
fn a_killed_child_keeps_its_signal_and_is_no_success() {
    let _fork = dx_testing::forking();
    let captured = run_captured(&mut probe(&["--raise-signal=9"]), time_left()).expect("runs");
    assert_eq!((captured.code, captured.signal), (None, Some(9i32)));
    assert_eq!(captured.shell_code(), 137i32);
    let error = captured.into_success().expect_err("a killed child failed");
    assert!(
        error.to_string().ends_with("was killed by signal 9"),
        "{error}"
    );
}

#[test]
fn a_killed_child_that_warned_is_still_named_as_killed() {
    let mut captured = Captured::new(None, "tool".to_owned(), b"warning".to_vec(), Vec::new());
    captured.signal = Some(9i32);
    let error = captured.into_success().expect_err("a killed child failed");
    assert_eq!(error.to_string(), "tool was killed by signal 9: warning");
}

#[test]
fn a_sleeping_child_times_out_and_is_stopped() {
    let _fork = dx_testing::forking();
    let error = run_captured(&mut probe(&["--hold"]), Duration::from_millis(50))
        .expect_err("a sleeping child must time out");
    assert!(
        matches!(error, RunError::TimedOut { command: ref _command, output: ref _output, timeout: ref _timeout }),
        "{error}"
    );
    assert!(
        error.to_string().contains("timed out after 50ms"),
        "{error}"
    );
}

#[test]
fn a_spawn_error_names_what_is_missing() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-capture-spawn-");
    let missing_dir = scratch.path().join("missing");
    let program = "/nonexistent-dx-program";
    let not_found = Command::new(program).spawn().expect_err("no such program");
    let mut in_missing_dir = probe(&["--exit-code=0"]);
    let _: &mut Command = in_missing_dir.current_dir(&missing_dir);
    let probe_name = dx_testing::process_probe()
        .file_name()
        .expect("probe file name")
        .to_string_lossy()
        .into_owned();
    for (mut command, expected) in [
        (
            Command::new(program),
            format!("cannot run nonexistent-dx-program: {not_found}"),
        ),
        (
            in_missing_dir,
            format!(
                "cannot run {probe_name} --exit-code=0: working directory {} does not exist",
                missing_dir.display()
            ),
        ),
    ] {
        let error = run_captured(&mut command, time_left()).expect_err("cannot spawn");
        assert!(
            matches!(error, RunError::Spawn { command: ref _command, source: ref _source }),
            "{error}"
        );
        assert_eq!(error.to_string(), expected);
        assert!(Error::source(&error).is_some());
    }
}

#[test]
fn git_isolated_drops_repository_selection_and_sets_nothing_else() {
    let command = git_isolated(Path::new("/"));
    let env: BTreeMap<_, _> = command
        .get_envs()
        .map(|(key, value)| (key.to_string_lossy().into_owned(), value.is_some()))
        .collect();
    for name in GIT_ENV {
        assert_eq!(env.get(name), Some(&false), "{name}");
    }
    assert_eq!(env.len(), GIT_ENV.len());
    assert_eq!(command.get_current_dir(), Some(Path::new("/")));
}

#[test]
fn plain_git_leaves_the_environment_alone() {
    let command = git(Path::new("/"));
    assert_eq!(command.get_envs().count(), 0);
    assert_eq!(command.get_current_dir(), Some(Path::new("/")));
}

#[test]
fn git_runs_the_chosen_program_in_the_given_directory() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-process-git-");
    let program = dx_testing::process_probe();
    let mut command = git_with(&program, scratch.path());
    let _: &mut Command = command.args(["--print-cwd", "--print-exe"]);
    let ran = run_checked(&mut command, time_left()).expect("the probe is no git");
    let lines: Vec<_> = ran
        .stdout_text()
        .lines()
        .map(|line| fs::canonicalize(line).expect("path"))
        .collect();
    assert_eq!(
        lines,
        [scratch.path(), program.as_path()].map(|path| fs::canonicalize(path).expect("path"))
    );
}

#[test]
fn input_reaches_stdin_of_the_child() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-process-input-");
    let mut init = git_with(dx_test_git::git_program(), scratch.path());
    let _: &mut Command = init.args(["init", "-q"]);
    let _: &mut Command = dx_test_git::isolate_git(&mut init, scratch.path());
    let _unused: Captured = run_checked(&mut init, DEFAULT_TIMEOUT).expect("init");
    let mut hash = git_with(dx_test_git::git_program(), scratch.path());
    let _: &mut Command = hash.args(["hash-object", "--stdin"]);
    let _: &mut Command = dx_test_git::isolate_git(&mut hash, scratch.path());
    let captured = run_captured_with_input(&mut hash, Some(b"hello\n"), DEFAULT_TIMEOUT)
        .expect("hash")
        .into_success()
        .expect("zero exit");
    assert_eq!(
        captured.stdout_text().trim(),
        "ce013625030ba8dba906f756967f9e9ca394464a"
    );
}

#[test]
fn a_foreground_child_still_times_out_and_is_stopped() {
    let _fork = dx_testing::forking();
    let error = run_captured_with(
        &mut probe(&["--hold"]),
        None,
        Duration::from_millis(50),
        RunOptions::default().with_foreground(),
    )
    .expect_err("a sleeping child must time out");
    assert!(
        matches!(error, RunError::TimedOut { command: ref _command, output: ref _output, timeout: ref _timeout }),
        "{error}"
    );
}

#[test]
fn captured_output_is_unbounded() {
    let _fork = dx_testing::forking();
    let captured = run_captured(&mut probe(&["--stdout-bytes=70000"]), time_left()).expect("runs");
    assert_eq!(captured.stdout.len(), 70_000);
}

#[test]
fn git_program_is_a_path_lookup_until_one_is_chosen() {
    assert_eq!(git_program(), Path::new("git"));
    assert_eq!(git(Path::new("/")).get_program(), "git");
}

#[test]
fn durations_print_like_their_debug_form() {
    for duration in [
        Duration::from_secs(1),
        Duration::from_millis(300),
        Duration::from_millis(1500),
        Duration::from_secs(120),
        Duration::from_micros(15),
        Duration::from_nanos(7),
        Duration::from_nanos(1_000_000_001),
        Duration::ZERO,
    ] {
        assert_eq!(format_duration(&duration), format!("{duration:?}"));
    }
    assert_eq!(format_duration(&Duration::from_millis(1500)), "1.5s");
    assert_eq!(format_duration(&Duration::from_millis(300)), "300ms");
}

#[test]
fn a_successful_git_capture_yields_its_stdout() {
    let captured = Captured::new(Some(0), "git".to_owned(), b"warn".to_vec(), b"out".to_vec());
    assert_eq!(captured.into_git_stdout().unwrap(), b"out");
}

#[test]
fn a_failed_git_capture_says_how_git_ended() {
    let mut captured = Captured::new(
        Some(128),
        "git".to_owned(),
        b"fatal: nope\n".to_vec(),
        Vec::new(),
    );
    let error = captured.clone().into_git_stdout().unwrap_err();
    assert_eq!(error.stderr_text(), "fatal: nope");
    assert_eq!(error.to_string(), "git failed with exit 128: fatal: nope");

    captured.code = None;
    captured.signal = Some(9);
    assert_eq!(
        captured.into_git_stdout().unwrap_err().to_string(),
        "git was killed by signal 9: fatal: nope"
    );
}

#[test]
fn shell_code_maps_a_signal_to_128_plus_the_signal() {
    let mut captured = Captured::new(Some(3), String::new(), Vec::new(), Vec::new());
    assert_eq!(captured.shell_code(), 3);
    captured.code = None;
    assert_eq!(captured.shell_code(), 1);
    captured.signal = Some(9);
    assert_eq!(captured.shell_code(), 137);
}

#[test]
fn combined_text_joins_stdout_then_stderr() {
    let captured = Captured::new(Some(0), "x".to_owned(), b"err".to_vec(), b"out".to_vec());
    assert_eq!(captured.combined_text(), "outerr");
}

#[test]
fn a_directory_is_outside_a_repository_until_one_surrounds_it() {
    let scratch = dx_test_scratch::tempdir("dx-capture-outside-");
    let base = scratch.path().canonicalize().expect("scratch");
    let repo = base.join("repo");
    let dir = repo.join("sub");
    dx_testing::write(&dir.join("kept"), "");
    // Why: Bazel links the checkout's .git into the execroot, and without a sandbox the scratch directory is below it.
    let around = repository_above(&base, &[]).expect("above the scratch directory");
    assert!(
        around
            .as_ref()
            .is_none_or(|found| !found.starts_with(&base)),
        "{around:?}"
    );
    assert_eq!(repository_above(&dir, &[]).expect("before init"), around);
    assert_eq!(outside_repository(&dir), around.is_none());
    dx_test_git::init_main(&scratch.path().join("repo"), scratch.path());
    assert_eq!(repository_above(&dir, &[]).expect("after init"), Some(repo));
    assert!(!outside_repository(&dir));
    assert_eq!(
        repository_above(&base, &[]).expect("beside the repository"),
        around
    );
    assert!(!outside_repository(&base.join("absent")));
    let top = base.ancestors().last().expect("a file system root");
    assert!(outside_repository(top));
}

#[test]
fn a_failure_shows_the_status_and_both_streams() {
    let mut captured = Captured::new(
        Some(2),
        "tool build".to_owned(),
        b"bad flag\n".to_vec(),
        b"step one\n\n".to_vec(),
    );
    assert_eq!(
        captured.failure(),
        "tool build failed with exit 2\nstep one\nbad flag"
    );
    captured.code = None;
    captured.signal = Some(9);
    captured.stderr.clear();
    captured.stdout.clear();
    assert_eq!(captured.failure(), "tool build was killed by signal 9");
}

#[test]
fn an_output_tail_keeps_the_last_lines_within_the_limit() {
    let many = output_tail(&format!("{}last\n", "line\n".repeat(TAIL_LINES * 3)));
    assert_eq!(many.lines().count(), TAIL_LINES);
    assert!(many.ends_with("last"), "{many}");
    let wide = output_tail(&format!("{}last", "\u{e9}".repeat(TAIL_BYTES)));
    assert!(wide.starts_with("..."), "{wide}");
    assert!(wide.ends_with("last"), "{wide}");
    assert!(wide.len() <= TAIL_BYTES + 3, "{wide}");
}

#[test]
fn a_timeout_shows_what_the_command_printed() {
    let error = RunError::TimedOut {
        command: "tool build".to_owned(),
        output: "step one".to_owned(),
        timeout: Duration::from_secs(2),
    };
    assert_eq!(error.to_string(), "tool build timed out after 2s\nstep one");
}

#[test]
fn a_ceiling_ends_the_search_for_a_repository_where_git_ends_it() {
    let scratch = dx_test_scratch::tempdir("dx-capture-ceiling-");
    let repo = scratch.path().join("repo");
    let dir = repo.join("sub/dir");
    dx_testing::write(&dir.join("kept"), "");
    dx_test_git::init_main(&repo, scratch.path());
    for (ceiling, hidden) in [
        (scratch.path().to_path_buf(), false),
        (repo.clone(), true),
        (repo.join("sub"), true),
        (dir.clone(), false),
        (PathBuf::from("sub"), false),
    ] {
        let mut command = Command::new(dx_test_git::git_program());
        let _: &mut Command = command
            .args(["rev-parse", "--git-dir"])
            .current_dir(&dir)
            .env(GIT_CEILINGS, &ceiling);
        let context = ceiling.display().to_string();
        assert_eq!(finds_no_repository(&command), hidden, "{context}");
        let answer = run_captured(&mut command, time_left()).expect("git");
        assert_eq!(answer.success(), !hidden, "{context}");
    }
}

#[test]
fn a_given_git_dir_is_a_repository_anywhere() {
    let scratch = dx_test_scratch::tempdir("dx-capture-git-dir-");
    let mut command = git_isolated(scratch.path());
    let _: &mut Command = command.env(GIT_CEILINGS, scratch.path().parent().expect("parent"));
    assert!(finds_no_repository(&command));
    let _: &mut Command = command.env("GIT_DIR", "elsewhere");
    assert!(!finds_no_repository(&command));
}
