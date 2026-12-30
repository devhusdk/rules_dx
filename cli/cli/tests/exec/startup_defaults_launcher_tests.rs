use dx_adopt::MODULE_VERSION;
use dx_error::EXIT_INFRA;
use dx_plan::args::{ArgsError, parse_with};
use std::fs;
use std::path::Path;
use std::process::ExitStatus;

#[test]
fn the_dx_process_reads_verbose_and_rejects_flag_values() {
    let scratch = sample_workspace("dx-defaults-process-");
    let root = scratch.path();
    let (status, _, err) = run_dx(root, &["status", "--output=json", "--verbose"], &[]);
    assert_eq!(status.code(), Some(0i32), "{status}: {err}");
    assert_eq!(
        log_records(&err),
        ["INFO dx: dx invocation parsed command=\"status\" verbose=true quiet=false"]
    );
    let (status_16, _, err_13) = run_dx(root, &["status", "--output=json"], &[]);
    assert_eq!(status_16.code(), Some(0i32), "{status_16}: {err_13}");
    assert_eq!(err_13, "");
    let (status_14, _, err_11) = run_dx(root, &["status", "--verbose=false"], &[]);
    assert_eq!(status_14.code(), Some(2i32), "{status_14}: {err_11}");
    assert_eq!(
        (err_11.lines().next(), err_11.lines().last()),
        (
            Some(
                "dx: error: unexpected value 'false' for '--verbose' found; no more were expected"
            ),
            Some("Usage: dx status [--all] [--capabilities] [--files]")
        ),
        "{err_11}"
    );
    let rejected = parse_with(&["status", "--quiet=maybe"], &|_: &str| None);
    assert!(rejected.is_err(), "--quiet=maybe is not a flag value");
    scratch.close().expect("cleanup");
}

fn log_records(err: &str) -> Vec<&str> {
    err.lines()
        .map(|line| {
            let (stamp, record) = line.split_once(' ').unwrap_or_default();
            assert!(
                stamp.ends_with('Z') && stamp.contains('T'),
                "a log record starts with its UTC time: {line}"
            );
            record.trim_start()
        })
        .collect()
}

fn sample_module() -> String {
    format!(
        "module(name = \"sample\", version = \"0.0.0\")\nbazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"
    )
}

fn run_dx(dir: &Path, words: &[&str], envs: &[(&str, &str)]) -> (ExitStatus, String, String) {
    let mut command = assert_cmd::Command::new(dx_testing::dx_binary());
    let _unused = command
        .current_dir(dir)
        .env("BAZEL_SH", "bash")
        .env("GIT_CEILING_DIRECTORIES", dir)
        .env("PATH", dx_test_git::path_with_git([]))
        .env(dx_env_vars::DISK_WARN_BELOW_BYTES, "0")
        .env("DX_RELEASE_BASE_URL", dx_testing::http::release_base());
    for entry in envs {
        let (name, value) = (&entry.0, &entry.1);
        let _unused_2 = command.env(name, value);
    }
    let output = command.args(words).output().expect("dx runs");
    (
        output.status,
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn assert_startup_outcome(out: &str, command: Option<&str>, code: &str, exit: i32) -> String {
    let mut lines = out.lines();
    if let Some(command) = command {
        let started: serde_json::Value =
            serde_json::from_str(lines.next().expect("a started event"))
                .expect("every stdout line is json");
        assert_eq!(started["event"], "command_started", "{out}");
        assert_eq!(started["command"], command, "{out}");
    }
    let first: serde_json::Value = serde_json::from_str(lines.next().expect("an error event"))
        .expect("every stdout line is json");
    assert_eq!(first["event"], "error", "{out}");
    assert_eq!(first["code"], code, "{out}");
    let message = first["message"].as_str().unwrap_or_default().to_owned();
    assert!(!message.is_empty(), "{out}");
    let second: serde_json::Value = serde_json::from_str(lines.next().expect("a finished event"))
        .expect("every stdout line is json");
    assert_eq!(second["event"], "command_finished", "{out}");
    assert_eq!(second["exit_code"], exit, "{out}");
    assert_eq!(second["results_complete"], false, "{out}");
    assert!(
        lines.next().is_none(),
        "the terminal event ends the stream: {out}"
    );
    message
}

fn sample_workspace(name: &str) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir(name);
    fs::write(scratch.path().join("MODULE.bazel"), sample_module()).expect("module");
    scratch
}

type StartupCase = (
    &'static [&'static str],
    &'static [(&'static str, &'static str)],
    &'static str,
);

#[test]
fn startup_argument_failures_report_structured_json() {
    let scratch = dx_test_scratch::tempdir("dx-startup-json-usage-");
    fs::write(scratch.path().join("MODULE.bazel"), sample_module()).expect("module");
    let root = scratch.path();
    let cases: [StartupCase; 2] = [
        (&["lint", ":oops", "--output=json"], &[], "json flag"),
        (
            &["lint", ":oops"],
            &[(dx_env_vars::OUTPUT, "json")],
            "json environment",
        ),
    ];
    for (args, env, context) in cases {
        let (status, out, err) = run_dx(root, args, env);
        assert_eq!(status.code(), Some(2i32), "{status}: {context}: {err}");
        let _message = assert_startup_outcome(&out, Some("lint"), "invalid_arguments", 2);
    }
    scratch.close().expect("cleanup");
}

#[test]
fn a_completion_request_is_answered_before_the_arguments_are_parsed() {
    let scratch = dx_test_scratch::tempdir("dx-completion-request-");
    let root = scratch.path();
    let (status, out, err) = run_dx(
        root,
        &["--", "dx", "lin"],
        &[("COMPLETE", "bash"), ("_CLAP_COMPLETE_INDEX", "1")],
    );
    assert_eq!(status.code(), Some(0i32), "{status}: {err}");
    assert_eq!(out.lines().collect::<Vec<_>>(), ["lint"]);
    let (unknown_status, unknown_out, unknown_err) = run_dx(
        root,
        &["lint", "--output=json"],
        &[("COMPLETE", "nosuchshell")],
    );
    assert_eq!(
        unknown_status.code(),
        Some(2i32),
        "{unknown_status}: {unknown_err}"
    );
    let message = assert_startup_outcome(&unknown_out, None, "completion_failed", 2);
    assert!(message.contains("unknown shell `nosuchshell`"), "{message}");
    scratch.close().expect("cleanup");
}

#[test]
fn text_mode_argument_failures_are_rejected_by_the_parser() {
    let no_env = |_: &str| None;
    let json_env = |name: &str| (name == dx_env_vars::OUTPUT).then(|| "json".to_owned());
    assert!(matches!(
        parse_with(&["lint", ":oops"], &no_env),
        Err(ArgsError::RelativeLabel { scope }) if scope == ":oops"
    ));
    assert!(matches!(
        parse_with(&["lint", ":oops", "--output=xml"], &no_env),
        Err(ArgsError::BadOutput { value }) if value == "xml"
    ));
    assert!(matches!(
        parse_with(&["lint", ":oops", "-o", "text"], &json_env),
        Err(ArgsError::RelativeLabel { scope }) if scope == ":oops"
    ));
}

type FailingStart<'a> = (&'a str, i32, &'a [&'a str], &'a [(&'a str, &'a str)]);

#[test]
fn a_startup_failure_names_its_code_and_next_step_in_text_and_json() {
    let scratch = sample_workspace("dx-startup-codes-");
    let root = scratch.path();
    let unreadable = root.join("unreadable");
    fs::create_dir_all(unreadable.join("MODULE.bazel")).expect("a directory as the marker");
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let home = text(root);
    let missing = text(&root.join("no-such-dir"));
    let below_a_file = text(&root.join("MODULE.bazel").join("profiles"));
    let unreadable = text(&unreadable);
    let broken_include = root.join("broken-include");
    fs::create_dir_all(broken_include.join("dx.MODULE.bazel")).expect("a directory as the include");
    fs::write(
        broken_include.join("MODULE.bazel"),
        "include(\"//:dx.MODULE.bazel\")\n",
    )
    .expect("a module file that includes a directory");
    let broken_include = text(&broken_include);
    let temp = ["TMPDIR", "TMP", "TEMP"].map(|name| (name, missing.as_str()));
    let cases: [FailingStart<'_>; 6] = [
        (
            "unresolved_workspace",
            2,
            &["status", "--workspace", &missing],
            &[],
        ),
        (
            "unreadable_workspace",
            2,
            &["status", "--workspace", &unreadable],
            &[],
        ),
        (
            "unreadable_workspace",
            2,
            &["status", "--workspace", &broken_include],
            &[],
        ),
        (
            "unwritable_temporary_directory",
            EXIT_INFRA,
            &["status"],
            &temp,
        ),
        (
            "unwritable_profile_dir",
            EXIT_INFRA,
            &["status"],
            &[
                ("BAZEL_TEST", ""),
                ("HOME", &home),
                ("USERPROFILE", &home),
                ("DX_PROFILE_DIR", &below_a_file),
            ],
        ),
        (
            "completion_failed",
            2,
            &["lint"],
            &[("COMPLETE", "nosuchshell")],
        ),
    ];
    for (code, exit, words, envs) in cases {
        let json_words = [words, &["--output=json"]].concat();
        let (json_status, json_out, json_err) = run_dx(root, &json_words, envs);
        assert_eq!(json_status.code(), Some(exit), "{code}: {json_err}");
        let command = (code != "completion_failed").then_some("status");
        let message = assert_startup_outcome(&json_out, command, code, exit);
        assert_eq!(
            dx_testing::cli::stderr_diagnostics(&json_err),
            [(code, message.as_str())]
        );
        let event: serde_json::Value = serde_json::from_str(
            json_out
                .lines()
                .nth(usize::from(command.is_some()))
                .unwrap_or_default(),
        )
        .expect("json");
        let next = event["next"].as_str().expect("a next step");
        let (status, out, err) = run_dx(root, words, envs);
        assert_eq!(status.code(), Some(exit), "{code}: {err}");
        assert_eq!(out, "", "{code}");
        assert!(err.starts_with(&format!("dx: {code}: ")), "{err}");
        assert_eq!(dx_testing::cli::next_steps(&err), [next], "{code}");
    }
    scratch.close().expect("cleanup");
}

#[test]
fn bazel_run_start_selects_the_workspace_root() {
    let arg = dx_test_scratch::tempdir("dx-startup-bwd-a-");
    let second = sample_workspace("dx-startup-bwd-b-");
    let b_dir = second.path().to_string_lossy().into_owned();
    let (status, _, err) = run_dx(
        arg.path(),
        &["status"],
        &[("BUILD_WORKSPACE_DIRECTORY", &b_dir)],
    );
    assert_eq!(
        status.code(),
        Some(0i32),
        "{status}: the Bazel start selects the workspace: {err}"
    );
}

#[test]
fn bazel_run_here_uses_the_working_directory() {
    let ws = sample_workspace("dx-startup-bwd-here-ws-");
    let runfiles = dx_test_scratch::tempdir("dx-startup-bwd-here-runfiles-");
    let outside = dx_test_scratch::tempdir("dx-startup-bwd-here-outside-");
    let ws_dir = ws.path().to_string_lossy().into_owned();
    let outside_dir = outside.path().to_string_lossy().into_owned();
    let canonical_ws = ws.path().canonicalize().expect("canonical workspace");
    let outside_ws = |cwd: &Path| {
        format!(
            "current directory {} is outside workspace {}: --here needs a directory under the workspace",
            cwd.canonicalize().expect("canonical cwd").display(),
            canonical_ws.display()
        )
    };
    let (status, out, err) = run_dx(
        runfiles.path(),
        &["lint", "--here", "--output=json"],
        &[
            ("BUILD_WORKSPACE_DIRECTORY", &ws_dir),
            ("BUILD_WORKING_DIRECTORY", &outside_dir),
        ],
    );
    assert_eq!(status.code(), Some(2i32), "{status}: {err}");
    assert_eq!(
        assert_startup_outcome(&out, Some("lint"), "invalid_scope", 2),
        outside_ws(outside.path()),
        "names the working directory, not the runfiles cwd"
    );
    let (status_6, out_4, err_6) = run_dx(
        runfiles.path(),
        &["lint", "--here", "--output=json"],
        &[
            ("BUILD_WORKSPACE_DIRECTORY", &ws_dir),
            ("BUILD_WORKING_DIRECTORY", "relative/dir"),
        ],
    );
    assert_eq!(status_6.code(), Some(2i32), "{status_6}: {err_6}");
    assert_eq!(
        assert_startup_outcome(&out_4, Some("lint"), "invalid_scope", 2),
        outside_ws(runfiles.path()),
        "a relative value falls back to the cwd"
    );
}

#[test]
fn bazel_run_relative_workspace_uses_the_working_directory() {
    let arg = dx_test_scratch::tempdir("dx-startup-bwd-rel-a-");
    let second = sample_workspace("dx-startup-bwd-rel-b-");
    let runfiles = dx_test_scratch::tempdir("dx-startup-bwd-rel-runfiles-");
    let a_dir = arg.path().to_string_lossy().into_owned();
    let b_parent = second
        .path()
        .parent()
        .expect("b parent")
        .to_string_lossy()
        .into_owned();
    let b_name = second
        .path()
        .file_name()
        .expect("b name")
        .to_string_lossy()
        .into_owned();
    let bazel_env = [
        ("BUILD_WORKSPACE_DIRECTORY", a_dir.as_str()),
        ("BUILD_WORKING_DIRECTORY", b_parent.as_str()),
    ];
    let flag = format!("--workspace={b_name}");
    let (status, _, err) = run_dx(runfiles.path(), &["status", &flag], &bazel_env);
    assert_eq!(
        status.code(),
        Some(0i32),
        "{status}: the flag starts from the working directory: {err}"
    );
}

#[test]
fn init_and_completion_run_without_a_workspace() {
    let scratch = dx_test_scratch::tempdir("dx-startup-outside-");
    let root = scratch.path();
    let start = root.to_string_lossy();
    let tools = root.join("fake-bin");
    fs::create_dir_all(&tools).expect("fake bin");
    let bazel = tools.join(dx_path::host::host_filename("bazel"));
    dx_testing::copy_executable(&dx_testing::process_probe(), &bazel);
    fs::write(tools.join("stop"), "").expect("fake bazel stop file");
    let path = tools.to_string_lossy();
    let mut demo = vec!["init", "--workspace", start.as_ref(), "--apply", "demo"];
    demo.extend(dx_testing::cli::host_license_args());
    let (status, out, err) = run_dx(
        root,
        &demo,
        &[
            ("PATH", path.as_ref()),
            ("PROCESS_PROBE_BAZEL_DIR", path.as_ref()),
        ],
    );
    assert_eq!(
        status.code(),
        Some(1i32),
        "{status}: init ends with generate, which the fake bazel leaves without a result manifest: {err}"
    );
    assert_eq!(
        dx_testing::cli::stderr_diagnostics(&err),
        [(
            "invalid_result",
            "generate completed without a result manifest"
        )]
    );
    assert_wrote_scaffold(root, &out, "demo");
    assert_eq!(
        dx_testing::cli::plan_summaries(&out),
        [("generate", "//...")]
    );
    assert!(root.join("demo/MODULE.bazel").is_file());
    let mut bare = vec![
        "init",
        "--workspace",
        start.as_ref(),
        "--apply",
        "--no-generate",
        "bare",
    ];
    bare.extend(dx_testing::cli::host_license_args());
    let (status_5, out_3, err_5) = run_dx(
        root,
        &bare,
        &[("PATH", path.as_ref())],
    );
    assert_eq!(
        status_5.code(),
        Some(0i32),
        "{status_5}: --no-generate stops after the scaffold: {err_5}"
    );
    assert_eq!(dx_testing::cli::stderr_diagnostics(&err_5), []);
    assert_wrote_scaffold(root, &out_3, "bare");
    assert_eq!(dx_testing::cli::plan_summaries(&out_3), []);
    let (status_4, out_2, err_4) = run_dx(root, &["completion", "bash"], &[]);
    assert_eq!(
        status_4.code(),
        Some(0i32),
        "{status_4}: completion works outside a workspace: {err_4}"
    );
    assert!(out_2.contains("COMPLETE"), "{out_2}");
    scratch.close().expect("cleanup");
}

fn assert_wrote_scaffold(root: &Path, out: &str, project: &str) {
    let wrote: Vec<&str> = out
        .lines()
        .filter_map(|line| line.strip_prefix("wrote "))
        .collect();
    assert_eq!(
        wrote.first().copied(),
        Some(format!("{project}/MODULE.bazel").as_str()),
        "{out}"
    );
    let absent: Vec<&&str> = wrote
        .iter()
        .filter(|path| !root.join(path).is_file())
        .collect();
    assert!(absent.is_empty(), "reported but not written: {absent:?}");
}

#[test]
fn log_level_flag_exits_two_before_running() {
    let scratch = sample_workspace("dx-log-level-flag-");
    let (status, out, err) = run_dx(scratch.path(), &["lint", "--log-level=debug"], &[]);
    assert_eq!(status.code(), Some(2i32), "{status}: {err}");
    assert!(out.is_empty(), "{out}");
    assert_eq!(
        err.lines().next(),
        Some("dx: error: unexpected argument '--log-level' found"),
        "{err}"
    );
    scratch.close().expect("cleanup");
}

fn rust_log_does_not_change_dx_diagnostics(filter: &str) {
    let scratch = dx_test_scratch::tempdir("dx-rust-log-");
    let root = scratch.path();
    let (status, _, err) = run_dx(root, &["completion", "bash"], &[("RUST_LOG", filter)]);
    assert_eq!(
        status.code(),
        Some(0i32),
        "{status}: RUST_LOG={filter}: {err}"
    );
    assert_eq!(err, "", "default ignores RUST_LOG={filter}");
    let (status_3, _, err_3) = run_dx(
        root,
        &["completion", "bash", "--verbose"],
        &[("RUST_LOG", filter)],
    );
    assert_eq!(
        status_3.code(),
        Some(0i32),
        "{status_3}: RUST_LOG={filter}: {err_3}"
    );
    assert_eq!(
        log_records(&err_3),
        ["INFO dx: dx invocation parsed command=\"completion\" verbose=true quiet=false"],
        "verbose ignores RUST_LOG={filter}"
    );
    scratch.close().expect("cleanup");
}

macro_rules! rust_log_tests {
    ($($name:ident: $filter:expr;)*) => {
        $(
            #[test]
            fn $name() {
                rust_log_does_not_change_dx_diagnostics($filter);
            }
        )*
    };
}

rust_log_tests! {
    rust_log_trace_does_not_change_dx_diagnostics: "trace";
    rust_log_info_does_not_change_dx_diagnostics: "info";
    rust_log_dx_trace_does_not_change_dx_diagnostics: "dx=trace";
    rust_log_off_does_not_change_dx_diagnostics: "off";
    rust_log_invalid_filter_does_not_change_dx_diagnostics: "not a filter [";
    rust_log_empty_does_not_change_dx_diagnostics: "";
}

fn no_color_controls_auto_color_and_explicit_modes_win(
    no_color: Option<&str>,
    color: &str,
    ansi: bool,
) {
    let scratch = dx_test_scratch::tempdir("dx-no-color-");
    let root = scratch.path();
    let verbose = ["completion", "bash", "--verbose"];
    let escape = '\u{1b}';
    let color_arg = format!("--color={color}");
    let mut words = verbose.to_vec();
    words.push(&color_arg);
    let mut envs = Vec::new();
    if let Some(value) = no_color {
        envs.push(("NO_COLOR", value));
    }
    let (status, out, err) = run_dx(root, &words, &envs);
    assert_eq!(
        status.code(),
        Some(0i32),
        "{status}: {no_color:?} {color}: {err}"
    );
    assert_eq!(
        err.contains(escape),
        ansi,
        "NO_COLOR={no_color:?} --color={color}: {err:?}"
    );
    assert!(!out.contains(escape), "stdout stays plain: {out:?}");
    scratch.close().expect("cleanup");
}

macro_rules! no_color_tests {
    ($($name:ident: $no_color:expr, $color:expr, $ansi:expr;)*) => {
        $(
            #[test]
            fn $name() {
                no_color_controls_auto_color_and_explicit_modes_win($no_color, $color, $ansi);
            }
        )*
    };
}

no_color_tests! {
    no_color_set_leaves_auto_color_plain: Some("1"), "auto", false;
    no_color_set_leaves_never_color_plain: Some("1"), "never", false;
    no_color_set_yields_to_always_color: Some("1"), "always", true;
}

#[test]
fn worktree_release_relative_path_uses_the_working_directory() {
    let ws = sample_workspace("dx-startup-wt-release-ws-");
    dx_test_git::init_main(ws.path(), ws.path());
    let runfiles = dx_test_scratch::tempdir("dx-startup-wt-release-runfiles-");
    let outside = dx_test_scratch::tempdir("dx-startup-wt-release-outside-");
    let cache = dx_test_scratch::tempdir("dx-startup-wt-release-cache-");
    fs::create_dir_all(outside.path().join("slots/4")).expect("outside slot");
    let ws_dir = ws.path().to_string_lossy().into_owned();
    let outside_dir = outside.path().to_string_lossy().into_owned();
    let cache_dir = cache.path().to_string_lossy().into_owned();
    let expected = outside
        .path()
        .canonicalize()
        .expect("canonical outside")
        .join("slots/4")
        .display()
        .to_string();
    let (_, out, err) = run_dx(
        runfiles.path(),
        &["worktree", "release", "slots/4"],
        &[
            ("BUILD_WORKSPACE_DIRECTORY", &ws_dir),
            ("BUILD_WORKING_DIRECTORY", &outside_dir),
            ("XDG_CACHE_HOME", &cache_dir),
        ],
    );
    assert_eq!(
        (out.as_str(), err.lines().next()),
        (
            "",
            Some(
                format!(
                    "dx: not_a_slot: {expected} is not a dx worktree slot or a worktree of this repository; pass a path from dx worktree list"
                )
                .as_str()
            )
        ),
        "release reaches the slot lookup with the path read from the working directory"
    );
    assert_eq!(dx_testing::cli::next_steps(&err).len(), 1usize, "{err}");
}
