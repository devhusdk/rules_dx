use dx_adopt::defaults::DX_OUTPUT_ENV;
use dx_adopt::{DX_VERSION, MODULE_VERSION};
use std::fs;
use std::path::Path;
use std::path::PathBuf;

#[test]
fn the_dx_process_reads_verbose_and_rejects_flag_values() {
    let scratch = dx_test_scratch::scratch("dx-defaults-process-").unwrap();
    let root = scratch.path().to_path_buf();
    fs::create_dir_all(root.join(".dx")).expect("dx");
    fs::write(root.join("MODULE.bazel"), sample_module()).expect("module");
    fs::write(root.join(".dx/pins"), format!("{DX_VERSION}\n")).expect("pin");
    let run = |words: &[&str]| {
        let output = assert_cmd::Command::new(dx_binary())
            .current_dir(&root)
            .args(words)
            .output()
            .expect("dx runs");
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };
    let (code, _, err) = run(&["status", "--output=json", "--verbose"]);
    assert_eq!(code, Some(0i32), "{err}");
    assert!(err.contains("dx invocation parsed"), "{err}");
    let (code_16, _, err_13) = run(&["status", "--output=json"]);
    assert_eq!(code_16, Some(0i32), "{err_13}");
    assert!(!err_13.contains("dx invocation parsed"), "{err_13}");
    let (code_15, out, err_12) = run(&["completion", "bash"]);
    assert_eq!(code_15, Some(0i32), "{err_12}");
    assert!(out.contains("COMPLETE"), "{out}");
    for flag in ["--verbose=false", "--quiet=maybe"] {
        let (code_14, _, err_11) = run(&["status", flag]);
        assert_eq!(code_14, Some(2i32), "{flag}: {err_11}");
        assert!(err_11.contains("Usage: dx"), "{flag}: {err_11}");
    }
    scratch.close().expect("cleanup");
}

fn sample_module() -> String {
    format!(
        "module(name = \"sample\", version = \"0.0.0\")\nbazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"
    )
}

fn dx_binary() -> PathBuf {
    dx_testing::runfiles_root().join("cli/cli/dx")
}

fn run_dx(dir: &Path, words: &[&str], envs: &[(&str, &str)]) -> (Option<i32>, String, String) {
    let mut command = assert_cmd::Command::new(dx_binary());
    let _unused = command.current_dir(dir).env("BAZEL_SH", "bash");
    for entry in envs {
        let (name, value) = (&entry.0, &entry.1);
        let _unused_2 = command.env(name, value);
    }
    let output = command.args(words).output().expect("dx runs");
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn assert_startup_outcome(out: &str, code: &str, exit: i32) {
    let mut lines = out.lines();
    let first: serde_json::Value = serde_json::from_str(lines.next().expect("an error event"))
        .expect("every stdout line is json");
    assert_eq!(first["event"], "error", "{out}");
    assert_eq!(first["code"], code, "{out}");
    assert!(
        !first["message"].as_str().unwrap_or_default().is_empty(),
        "{out}"
    );
    let second: serde_json::Value = serde_json::from_str(lines.next().expect("a finished event"))
        .expect("every stdout line is json");
    assert_eq!(second["event"], "command_finished", "{out}");
    assert_eq!(second["exit_code"], exit, "{out}");
    assert_eq!(second["results_complete"], false, "{out}");
    assert!(
        lines.next().is_none(),
        "the terminal event ends the stream: {out}"
    );
}

fn sample_workspace(name: &str) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::scratch(name).unwrap();
    fs::write(scratch.path().join("MODULE.bazel"), sample_module()).expect("module");
    fs::create_dir_all(scratch.path().join(".dx")).expect("dx");
    fs::write(scratch.path().join(".dx/pins"), format!("{DX_VERSION}\n")).expect("pin");
    scratch
}

#[test]
fn startup_argument_failures_report_structured_json() {
    let scratch = dx_test_scratch::scratch("dx-startup-json-usage-").unwrap();
    fs::write(scratch.path().join("MODULE.bazel"), sample_module()).expect("module");
    let root = scratch.path();
    let (code, out, err) = run_dx(root, &["lint", ":oops", "--output=json"], &[]);
    assert_eq!(code, Some(2i32), "{err}");
    assert_startup_outcome(&out, "invalid_arguments", 2);
    assert!(
        err.contains("Usage: dx"),
        "stderr keeps the usage line: {err}"
    );
    let (code_13, out_11, err_10) = run_dx(root, &["lint", ":oops"], &[(DX_OUTPUT_ENV, "json")]);
    assert_eq!(code_13, Some(2i32), "{err_10}");
    assert_startup_outcome(&out_11, "invalid_arguments", 2);
    let (code_12, out_10, _) = run_dx(root, &["lint", ":oops"], &[]);
    assert_eq!(code_12, Some(2i32));
    assert!(out_10.is_empty(), "text mode stays event-free: {out_10}");
    let (code_11, out_9, _) = run_dx(root, &["lint", ":oops", "--output=xml"], &[]);
    assert_eq!(code_11, Some(2i32));
    assert!(
        out_9.is_empty(),
        "a junk output value stays text-only: {out_9}"
    );
    for short in [
        &["lint", ":oops", "-o", "json"][..],
        &["lint", ":oops", "-ojson"],
        &["lint", ":oops", "-qojson"],
        &["lint", ":oops", "-vo", "json"],
    ] {
        let (code_10, out_8, err_9) = run_dx(root, short, &[]);
        assert_eq!(code_10, Some(2i32), "{err_9}");
        assert_startup_outcome(&out_8, "invalid_arguments", 2);
    }
    let (code_9, out_7, err_8) = run_dx(root, &["lint", ":oops", "-o", "json"], &[("CI", "true")]);
    assert_eq!(code_9, Some(2i32), "{err_8}");
    assert_startup_outcome(&out_7, "invalid_arguments", 2);
    let (code_8, out_6, err_7) = run_dx(root, &["lint", ":oops", "-qojson"], &[("CI", "true")]);
    assert_eq!(code_8, Some(2i32), "{err_7}");
    assert_startup_outcome(&out_6, "invalid_arguments", 2);
    let (code_7, out_5, _) = run_dx(
        root,
        &["lint", ":oops", "-o", "text"],
        &[(DX_OUTPUT_ENV, "json")],
    );
    assert_eq!(code_7, Some(2i32));
    assert!(
        out_5.is_empty(),
        "a short text flag beats the environment: {out_5}"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn startup_workspace_failures_report_structured_json() {
    let scratch = sample_workspace("dx-startup-json-ws-");
    let missing = scratch
        .path()
        .join("no-such-dir")
        .to_string_lossy()
        .into_owned();
    let (code, out, err) = run_dx(
        scratch.path(),
        &["status", "--output=json", "--workspace", &missing],
        &[],
    );
    assert_eq!(code, Some(2i32), "{err}");
    assert_startup_outcome(&out, "unresolved_workspace", 2);
    assert!(err.contains("cannot resolve workspace"), "{err}");
}

#[test]
fn bazel_run_start_selects_the_workspace_root() {
    let arg = dx_test_scratch::scratch("dx-startup-bwd-a-").unwrap();
    let second = sample_workspace("dx-startup-bwd-b-");
    let b_dir = second.path().to_string_lossy().into_owned();
    let (code, _, err) = run_dx(
        arg.path(),
        &["status"],
        &[("BUILD_WORKSPACE_DIRECTORY", &b_dir)],
    );
    assert_eq!(
        code,
        Some(0i32),
        "the Bazel start selects the workspace: {err}"
    );
}

#[test]
fn bazel_run_here_uses_the_working_directory() {
    let ws = sample_workspace("dx-startup-bwd-here-ws-");
    let runfiles = dx_test_scratch::scratch("dx-startup-bwd-here-runfiles-").unwrap();
    let outside = dx_test_scratch::scratch("dx-startup-bwd-here-outside-").unwrap();
    let ws_dir = ws.path().to_string_lossy().into_owned();
    let outside_dir = outside.path().to_string_lossy().into_owned();
    let canonical_outside = outside.path().canonicalize().expect("canonical outside");
    let canonical_runfiles = runfiles.path().canonicalize().expect("canonical runfiles");
    let (code, out, err) = run_dx(
        runfiles.path(),
        &["lint", "--here", "--output=json"],
        &[
            ("BUILD_WORKSPACE_DIRECTORY", &ws_dir),
            ("BUILD_WORKING_DIRECTORY", &outside_dir),
        ],
    );
    assert_eq!(code, Some(2i32), "{err}");
    assert_startup_outcome(&out, "invalid_scope", 2);
    let json_text = |path: PathBuf| {
        serde_json::to_string(&path.display().to_string())
            .expect("path")
            .trim_matches('"')
            .to_owned()
    };
    let canonical_outside_2 = json_text(canonical_outside);
    let canonical_runfiles_2 = json_text(canonical_runfiles);
    assert!(
        out.contains(&canonical_outside_2),
        "names the working directory: {out}"
    );
    assert!(
        !out.contains(&canonical_runfiles_2),
        "ignores the runfiles cwd: {out}"
    );
    let (code_6, out_4, err_6) = run_dx(
        runfiles.path(),
        &["lint", "--here", "--output=json"],
        &[
            ("BUILD_WORKSPACE_DIRECTORY", &ws_dir),
            ("BUILD_WORKING_DIRECTORY", "relative/dir"),
        ],
    );
    assert_eq!(code_6, Some(2i32), "{err_6}");
    assert_startup_outcome(&out_4, "invalid_scope", 2);
    assert!(
        out_4.contains(&canonical_runfiles_2),
        "a relative value falls back to the cwd: {out_4}"
    );
}

#[test]
fn bazel_run_relative_workspace_uses_the_working_directory() {
    let arg = dx_test_scratch::scratch("dx-startup-bwd-rel-a-").unwrap();
    let second = sample_workspace("dx-startup-bwd-rel-b-");
    let runfiles = dx_test_scratch::scratch("dx-startup-bwd-rel-runfiles-").unwrap();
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
    let (code, _, err) = run_dx(runfiles.path(), &["status", &flag], &bazel_env);
    assert_eq!(
        code,
        Some(0i32),
        "the flag starts from the working directory: {err}"
    );
}

#[test]
fn init_and_completion_run_without_a_workspace() {
    let scratch = dx_test_scratch::scratch("dx-startup-outside-").unwrap();
    let root = scratch.path();
    let start = root.to_string_lossy();
    let tools = root.join("fake-bin");
    fs::create_dir_all(&tools).expect("fake bin");
    let bazel = tools.join(dx_path::host::host_filename("bazel"));
    let _unused = fs::copy(dx_testing::process_probe(), &bazel).expect("fake bazel");
    fs::write(tools.join("stop"), "").expect("fake bazel stop file");
    dx_testing::empty_git_repo(root);
    let path = tools.to_string_lossy();
    let (code, out, err) = run_dx(
        root,
        &["init", "--workspace", start.as_ref(), "--apply", "demo"],
        &[
            ("PATH", path.as_ref()),
            ("PROCESS_PROBE_BAZEL_DIR", path.as_ref()),
        ],
    );
    assert_eq!(
        code,
        Some(1i32),
        "init ends with generate, which the fake bazel leaves without a result manifest: {err}"
    );
    assert!(
        err.contains("generate completed without a result manifest"),
        "{err}"
    );
    assert!(out.contains("wrote demo/MODULE.bazel\n"), "{out}");
    assert!(root.join("demo/MODULE.bazel").is_file());
    assert!(!root.join("demo/.dx/pins").exists());
    let (code_5, out_3, err_5) = run_dx(
        root,
        &[
            "init",
            "--workspace",
            start.as_ref(),
            "--apply",
            "--no-generate",
            "bare",
        ],
        &[("PATH", path.as_ref())],
    );
    assert_eq!(
        code_5,
        Some(0i32),
        "--no-generate stops after the scaffold: {err_5}"
    );
    assert!(!err_5.contains("Running generate"), "{err_5}");
    assert!(out_3.contains("wrote bare/MODULE.bazel\n"), "{out_3}");
    let (code_4, out_2, err_4) = run_dx(root, &["completion", "bash"], &[]);
    assert_eq!(
        code_4,
        Some(0i32),
        "completion works outside a workspace: {err_4}"
    );
    assert!(out_2.contains("COMPLETE"), "{out_2}");
    scratch.close().expect("cleanup");
}

fn log_level_flag_exits_two_before_running(words: &[&str]) {
    let scratch = sample_workspace("dx-log-level-flag-");
    let root = scratch.path();
    let (code, out, err) = run_dx(root, words, &[]);
    assert_eq!(code, Some(2i32), "{words:?}: {err}");
    assert!(out.is_empty(), "{words:?}: {out}");
    assert!(err.contains("--log-level"), "{words:?}: {err}");
    scratch.close().expect("cleanup");
}

#[test]
fn log_level_flag_exits_two_before_running_with_an_equals_value() {
    log_level_flag_exits_two_before_running(&["lint", "--log-level=debug"]);
}

#[test]
fn log_level_flag_exits_two_before_running_with_a_separate_value() {
    log_level_flag_exits_two_before_running(&["lint", "-v", "--log-level", "trace"]);
}

fn rust_log_does_not_change_dx_diagnostics(filter: &str) {
    let scratch = dx_test_scratch::scratch("dx-rust-log-").unwrap();
    let root = scratch.path();
    let marker = "dx invocation parsed";
    let (code, _, err) = run_dx(root, &["completion", "bash"], &[("RUST_LOG", filter)]);
    assert_eq!(code, Some(0i32), "RUST_LOG={filter}: {err}");
    assert!(
        !err.contains(marker),
        "default ignores RUST_LOG={filter}: {err}"
    );
    let (code_3, _, err_3) = run_dx(
        root,
        &["completion", "bash", "--verbose"],
        &[("RUST_LOG", filter)],
    );
    assert_eq!(code_3, Some(0i32), "RUST_LOG={filter}: {err_3}");
    assert!(
        err_3.contains(marker),
        "verbose ignores RUST_LOG={filter}: {err_3}"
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

#[test]
fn verbose_without_rust_log_prints_the_diagnostics_marker() {
    let scratch = dx_test_scratch::scratch("dx-rust-log-").unwrap();
    let root = scratch.path();
    let marker = "dx invocation parsed";
    let (code, _, err) = run_dx(root, &["completion", "bash", "--verbose"], &[]);
    assert_eq!(code, Some(0i32), "{err}");
    assert!(err.contains(marker), "{err}");
    scratch.close().expect("cleanup");
}

fn no_color_controls_auto_color_and_explicit_modes_win(
    no_color: Option<&str>,
    color: &str,
    ansi: bool,
) {
    let scratch = dx_test_scratch::scratch("dx-no-color-").unwrap();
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
    let (code, out, err) = run_dx(root, &words, &envs);
    assert_eq!(code, Some(0i32), "{no_color:?} {color}: {err}");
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
    unset_no_color_leaves_auto_color_plain: None, "auto", false;
    no_color_set_leaves_auto_color_plain: Some("1"), "auto", false;
    empty_no_color_leaves_auto_color_plain: Some(""), "auto", false;
    no_color_set_leaves_never_color_plain: Some("1"), "never", false;
    empty_no_color_yields_to_always_color: Some(""), "always", true;
    no_color_set_yields_to_always_color: Some("1"), "always", true;
    unset_no_color_with_always_color: None, "always", true;
}

#[test]
fn worktree_release_relative_path_uses_the_working_directory() {
    let ws = sample_workspace("dx-startup-wt-release-ws-");
    drop(
        dx_test_scratch::git(ws.path(), ws.path(), &["init", "--quiet"])
            .expect("git init the workspace"),
    );
    let runfiles = dx_test_scratch::scratch("dx-startup-wt-release-runfiles-").unwrap();
    let outside = dx_test_scratch::scratch("dx-startup-wt-release-outside-").unwrap();
    let cache = dx_test_scratch::scratch("dx-startup-wt-release-cache-").unwrap();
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
    let unexpected = runfiles
        .path()
        .canonicalize()
        .expect("canonical runfiles")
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
    let text = format!("{out}{err}");
    assert!(
        text.contains("is not a dx worktree slot"),
        "release reached the slot lookup: {text}"
    );
    assert!(
        text.contains(&expected),
        "a relative release path is read from the working directory: {text}"
    );
    assert!(
        !text.contains(&unexpected),
        "a relative release path ignores the runfiles cwd: {text}"
    );
}
