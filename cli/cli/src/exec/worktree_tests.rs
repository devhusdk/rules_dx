use super::test_support;
use super::test_support::Harness;
use dx_testing::CommandExt as _;
use std::env;
use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

#[test]
fn disk_on_prune_fails_with_usage() {
    let harness = Harness::new("wt_disk");
    let (code, _, stderr) = harness.run(&["worktree", "prune", "--disk"]);
    assert_eq!(code, 2i32, "{stderr}");
    assert!(
        stderr.contains("option \"--disk\" is not supported by dx worktree prune"),
        "{stderr}"
    );
}

#[test]
fn misplaced_flag_under_json_reports_invalid_arguments() {
    let harness = Harness::new("wt_misplaced_json");
    let (code, stdout, stderr) = harness.run(&["worktree", "list", "--apply", "--output=json"]);
    assert_eq!(code, 2i32, "{stderr}");
    assert!(
        stderr.contains("option \"--apply\" is not supported by dx worktree list"),
        "{stderr}"
    );
    let events: Vec<serde_json::Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).expect("json line"))
        .collect();
    assert!(
        events
            .iter()
            .any(|event| event["event"] == "error" && event["code"] == "invalid_arguments"),
        "{stdout}"
    );
    let last = events.last().expect("events");
    assert_eq!(last["event"], "command_finished", "{stdout}");
    assert_eq!(last["exit_code"], 2i32, "{stdout}");
    assert!(
        !events
            .iter()
            .any(|event| event["event"] == "command_started"),
        "{stdout}"
    );
}

fn set_primary(harness: &Harness, mode: &str) {
    fs::write(
        harness.workspace.join(".git").join("config"),
        format!("[core]\n\trepositoryformatversion = 0\n[dx]\n\tprimary = {mode}\n"),
    )
    .expect("git config");
}

#[test]
fn a_leftover_dx_primary_in_the_main_checkout_is_ignored() {
    for mode in ["protected", "open", "protectd"] {
        let harness = Harness::new("wt_main_leftover");
        set_primary(&harness, mode);
        for words in [&["build"][..], &["check"][..], &["clean"][..]] {
            let (_, _, stderr) = harness.run(words);
            assert!(!stderr.contains("refused"), "{mode} {words:?}: {stderr}");
        }
        let invocation = test_support::invocation(&["run", "//:app"]);
        let runner = harness.runner();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let env = harness.env(&runner, &mut out, &mut err);
        let _unused = super::execute_until(&invocation, env, &|| false);
        let stderr = String::from_utf8(err).expect("stderr");
        assert!(!stderr.contains("refused"), "{mode} run: {stderr}");
        assert!(
            !harness.build_argv.borrow().is_empty(),
            "{mode} run: {stderr}"
        );
    }
}

const STALE_PRESET: &str = "# written by another dx version\n";

fn dx_in(dir: &Path, base: &Path, words: &[&str]) -> Output {
    let home = base.join(".home");
    Command::new(dx_testing::runfiles_root().join("cli/cli/dx"))
        .args(words)
        .current_dir(dir)
        .env_clear()
        .env("PATH", env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("XDG_CACHE_HOME", base.join("cache"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
        .env("GIT_CEILING_DIRECTORIES", base)
        .env("TMPDIR", base.join("tmp"))
        .stdin(Stdio::null())
        .run_output()
        .expect("dx runs")
}

#[test]
fn release_keeps_a_preset_this_dx_would_write_differently() {
    let scratch = dx_test_scratch::scratch("dx-wt-release-preset-").unwrap();
    let base = scratch.path();
    let main = base.join("main");
    let origin = base.join("origin.git");
    for dir in [&main, &base.join("tmp"), &main.join(".dx")] {
        fs::create_dir_all(dir).expect("dir");
    }
    let git = |dir: &Path, args: &[&str]| dx_test_scratch::git(dir, base, args).unwrap();
    drop(git(
        base,
        &[
            "init",
            "--quiet",
            "--bare",
            "--initial-branch=main",
            origin.to_str().expect("utf8"),
        ],
    ));
    drop(git(&main, &["init", "--quiet", "--initial-branch=main"]));
    fs::write(main.join("MODULE.bazel"), "module(name = \"acme\")\n").expect("module");
    fs::write(main.join(".dx/bazelrc"), STALE_PRESET).expect("preset");
    drop(git(&main, &["add", "."]));
    drop(git(&main, &["commit", "--quiet", "-m", "base"]));
    drop(git(
        &main,
        &["remote", "add", "origin", origin.to_str().expect("utf8")],
    ));
    drop(git(&main, &["push", "--quiet", "origin", "main"]));
    drop(git(&main, &["fetch", "--quiet", "origin"]));
    let added = dx_in(
        &main,
        base,
        &[
            "worktree",
            "add",
            "wt",
            "--create=origin/main",
            "--path-only",
        ],
    );
    let stderr = String::from_utf8_lossy(&added.stderr);
    assert!(added.status.success(), "{stderr}");
    let slot = Path::new(String::from_utf8_lossy(&added.stdout).trim()).to_path_buf();
    let released = dx_in(&slot, base, &["worktree", "release"]);
    let stderr_2 = String::from_utf8_lossy(&released.stderr);
    assert!(released.status.success(), "{stderr_2}");
    assert_eq!(
        fs::read_to_string(slot.join(".dx/bazelrc")).expect("preset"),
        STALE_PRESET
    );
    assert_eq!(git(&slot, &["status", "--porcelain"]), "");
}
