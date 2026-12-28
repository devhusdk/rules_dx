use super::test_support::Harness;
use super::test_support::event_codes;
use super::test_support::json_events;
use dx_ecosystems::Ecosystem;
use std::fs;

#[test]
fn update_without_dependency_sets_reports_none() {
    let harness = Harness::new("update-no-sets");
    let (code, _, err) = harness.run(&["update"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("no dependency sets"), "{err}");
}

#[test]
fn update_says_that_a_builtin_name_is_not_a_set() {
    let harness = Harness::new("update-builtin");
    for args in [
        ["update", "github-actions"].as_slice(),
        &["update", "--apply", "containers:alpine"],
    ] {
        let (code, _, err) = harness.run(args);
        assert_eq!(code, 2i32, "{err}");
        let builtin = args.last().copied().unwrap_or_default();
        assert!(
            err.contains(&format!("run `dx update --outdated {builtin}`")),
            "{err}"
        );
    }
}

#[test]
fn update_names_a_manifest_without_a_lock() {
    let harness = Harness::new("update-unlocked");
    harness.write_source(
        Ecosystem::Cargo.manifest_name(),
        "[package]\nname = \"app\"\n",
    );
    let (code, _, err) = harness.run(&["update"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(
        err.contains(&format!(
            "no lock yet for {}; run dx generate --apply",
            Ecosystem::Cargo.manifest_name()
        )),
        "{err}"
    );
}

fn locked_workspace(name: &str, recorded: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source("MODULE.bazel.lock", "kept\n");
    harness.recorded_lock = Some(recorded.as_bytes().to_vec());
    harness
}

fn lockfile_modes(harness: &Harness) -> Vec<String> {
    harness
        .build_argv
        .borrow()
        .iter()
        .filter(|argv| argv.iter().any(|arg| arg == "mod"))
        .flatten()
        .filter_map(|arg| arg.strip_prefix("--lockfile_mode=").map(str::to_owned))
        .collect()
}

fn lock_text(harness: &Harness) -> String {
    fs::read_to_string(harness.workspace.join("MODULE.bazel.lock")).expect("lock")
}

#[test]
fn update_check_reports_the_root_lock_and_never_writes_it() {
    for (recorded, want_exit, want_code) in [
        ("kept\n", 0i32, "update_set_current"),
        ("fresh\n", 1i32, "lock_stale"),
    ] {
        let harness = locked_workspace("update-lock-check", recorded);
        let (code, out, err) = harness.run(&["update", "--output=json"]);
        assert_eq!(code, want_exit, "{out}{err}");
        assert!(
            event_codes(&json_events(&out)).contains(&want_code),
            "{out}"
        );
        assert_eq!(lock_text(&harness), "kept\n");
        assert_eq!(lockfile_modes(&harness), ["error"]);
    }
}

#[test]
fn update_check_names_a_stale_root_lock_in_text() {
    let harness = locked_workspace("update-lock-text", "fresh\n");
    let (code, out, err) = harness.run(&["update"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("lock_stale"), "{err}");
    assert!(err.contains("run `dx update --apply`"), "{err}");
}

#[test]
fn update_check_reports_a_bazel_that_cannot_start_as_lock_failed() {
    let mut harness = locked_workspace("update-lock-launch", "kept\n");
    harness.io_error = true;
    let (code, out, err) = harness.run(&["update", "--output=json"]);
    assert_eq!(code, 36i32, "{out}{err}");
    assert!(
        event_codes(&json_events(&out)).contains(&"lock_failed"),
        "{out}"
    );
    assert_eq!(lock_text(&harness), "kept\n");
}

#[test]
fn update_apply_rewrites_a_stale_root_lock_and_leaves_a_current_one() {
    for recorded in ["fresh\n", "kept\n"] {
        let harness = locked_workspace("update-lock-apply", recorded);
        let (code, out, err) = harness.run(&["update", "--apply"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(lock_text(&harness), recorded);
        assert_eq!(lockfile_modes(&harness), ["update"]);
    }
}

#[test]
fn update_without_a_root_lock_runs_no_module_command() {
    for words in [&["update"][..], &["update", "--apply"][..]] {
        let harness = Harness::new("update-lock-absent");
        harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
        let (code, out, err) = harness.run(words);
        assert_eq!(code, 2i32, "{words:?}: {out}{err}");
        assert!(lockfile_modes(&harness).is_empty(), "{words:?}");
    }
}
