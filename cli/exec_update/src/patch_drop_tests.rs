use super::*;
use crate::test_env::{CannotStart, LAUNCH_ERRORS, Released};
use dx_error::ErrorKind;
use dx_test_scratch::read_file;

pub(crate) const MODULE_TEXT: &str = "bazel_dep(name = \"m\", version = \"1.0.0\")\n\nsingle_version_override(\n    module_name = \"m\",\n    patch_strip = 1,\n    patches = [\n        \"//patches/m:a.patch\",\n        \"//patches/m:b.patch\",\n    ],\n    version = \"1.0.0\",\n)\n";

pub(crate) const RELEASED: &str =
    "{\"patches/m/a.patch\": [\"v1.1.0\"], \"patches/m/b.patch\": [\"v2.0.0\"]}";

pub(crate) fn patched_workspace(module: &str) -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::tempdir("dx-exec-update-test-patch-drop-");
    for (rel, text) in [
        ("MODULE.bazel", module),
        (patch_fix::UPSTREAM_SCRIPT, ""),
        ("patches/m/a.patch", "Upstream: o/m#1\n"),
        ("patches/m/b.patch", "Upstream: o/m#2\n"),
    ] {
        let path = dir.path().join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }
    dir
}

pub(crate) fn module_candidate(package: &str, latest: &str) -> Candidate {
    Candidate {
        set: "bazel".into(),
        package: package.into(),
        current: "1.0.0".into(),
        latest: latest.into(),
        published: None,
        prerelease: false,
        repo: None,
        tags: None,
    }
}

#[test]
fn a_patch_whose_fix_is_in_the_new_version_is_dropped_everywhere() {
    let dir = patched_workspace(MODULE_TEXT);
    let root = dir.path();
    let runner = Released::new(RELEASED, 0);
    let bumped = module_candidate("m", "1.1.0");
    let other = module_candidate("n", "2.0.0");
    let (drops, checked) = find(&runner, &[], root, root, &[&bumped, &other]);
    checked.expect("checked");
    let seen = runner.seen.borrow();
    assert_eq!(seen.len(), 1);
    let at = seen[0]
        .iter()
        .position(|arg| arg == "--released")
        .expect("flag");
    assert_eq!(seen[0][at - 2], patch_fix::UPSTREAM_TARGET);
    assert_eq!(
        *runner.listed.borrow(),
        ["patches/m/a.patch", "patches/m/b.patch"]
    );
    assert!(
        seen[0].iter().all(|arg| !arg.contains(".patch")),
        "{:?}",
        seen[0]
    );
    assert!(drops.urgent(&bumped));
    assert!(!drops.urgent(&other));
    drops.drop_fixed(root, &bumped).expect("drops");
    drops.drop_fixed(root, &other).expect("nothing to drop");
    assert!(!root.join("patches/m/a.patch").exists());
    assert!(root.join("patches/m/b.patch").exists());
    let module = read_file(root, "MODULE.bazel");
    assert!(
        !module.contains("a.patch") && module.contains("b.patch"),
        "{module}"
    );
}

#[cfg(unix)]
#[test]
fn a_dropped_patch_leaves_a_symlinked_module_file_a_link() {
    let dir = patched_workspace(MODULE_TEXT);
    let root = dir.path();
    fs::rename(root.join("MODULE.bazel"), root.join("shared.MODULE.bazel")).expect("move");
    std::os::unix::fs::symlink("shared.MODULE.bazel", root.join("MODULE.bazel")).expect("link");
    let bumped = module_candidate("m", "1.1.0");
    let (drops, checked) = find(&Released::new(RELEASED, 0), &[], root, root, &[&bumped]);
    checked.expect("checked");
    drops.drop_fixed(root, &bumped).expect("drops");
    assert!(root.join("MODULE.bazel").is_symlink());
    assert!(!read_file(root, "shared.MODULE.bazel").contains("a.patch"));
}

#[test]
fn dropping_the_last_patch_leaves_an_override_without_patches() {
    let dir = patched_workspace(MODULE_TEXT);
    let root = dir.path();
    let bumped = module_candidate("m", "2.0.0");
    let (drops, checked) = find(&Released::new(RELEASED, 0), &[], root, root, &[&bumped]);
    checked.expect("checked");
    drops.drop_fixed(root, &bumped).expect("drops");
    assert!(!read_file(root, "MODULE.bazel").contains("patches"));
}

#[test]
fn a_fix_released_after_the_new_version_keeps_the_patch() {
    let dir = patched_workspace(MODULE_TEXT);
    let runner = Released::new(RELEASED, 0);
    let bumped = module_candidate("m", "1.0.5");
    let (drops, checked) = find(&runner, &[], dir.path(), dir.path(), &[&bumped]);
    checked.expect("checked");
    assert!(!drops.urgent(&bumped));
}

#[test]
fn nothing_runs_without_the_upstream_script_or_a_patched_candidate() {
    let dir = patched_workspace(MODULE_TEXT);
    let runner = Released::new(RELEASED, 0);
    let other = module_candidate("n", "2.0.0");
    let (drops, checked) = find(&runner, &[], dir.path(), dir.path(), &[&other]);
    checked.expect("checked");
    assert!(!drops.urgent(&other));
    fs::remove_file(dir.path().join(patch_fix::UPSTREAM_SCRIPT)).expect("rm");
    let bumped = module_candidate("m", "1.1.0");
    let (drops_inner, checked_2) = find(&runner, &[], dir.path(), dir.path(), &[&bumped]);
    checked_2.expect("checked");
    assert!(!drops_inner.urgent(&bumped));
    assert!(runner.seen.borrow().is_empty());
}

#[test]
fn a_failed_check_keeps_the_patches_and_names_the_failure() {
    let dir = patched_workspace(MODULE_TEXT);
    let bumped = module_candidate("m", "1.1.0");
    let runner = Released::new(RELEASED, 3);
    let (drops, checked) = find(&runner, &[], dir.path(), dir.path(), &[&bumped]);
    let failure = checked.expect_err("fails").to_string();
    assert!(failure.contains("//patches:upstream"), "{failure}");
    assert!(failure.contains('3'), "{failure}");
    assert!(!drops.urgent(&bumped));
    let runner_next = Released::new("[]", 0);
    let (_, checked_inner) = find(&runner_next, &[], dir.path(), dir.path(), &[&bumped]);
    let failure_owned = checked_inner.expect_err("bad output").to_string();
    assert!(
        failure_owned.contains("//patches:upstream"),
        "{failure_owned}"
    );
    assert!(failure_owned.contains("no map"), "{failure_owned}");
    fs::write(dir.path().join("MODULE.bazel"), "bazel_dep(").expect("write");
    let (drops_next, checked_next) = find(&runner_next, &[], dir.path(), dir.path(), &[&bumped]);
    assert!(checked_next.is_err());
    assert!(!drops_next.urgent(&bumped));
}

#[test]
fn a_check_that_does_not_run_exits_by_cause() {
    let dir = patched_workspace(MODULE_TEXT);
    let bumped = module_candidate("m", "1.1.0");
    let exit = |runner: &dyn Runner| {
        let (_, checked) = find(runner, &[], dir.path(), dir.path(), &[&bumped]);
        checked.expect_err("fails").kind()
    };
    for (kind, expected) in LAUNCH_ERRORS {
        assert_eq!(exit(&CannotStart(kind)).exit_code(), expected, "{kind:?}");
    }
    assert_eq!(exit(&Released::new(RELEASED, 3)), ErrorKind::Failure);
}

#[test]
fn a_drop_that_cannot_edit_a_file_fails() {
    let dir = patched_workspace(MODULE_TEXT);
    let root = dir.path();
    let bumped = module_candidate("m", "1.1.0");
    let (drops, _) = find(&Released::new(RELEASED, 0), &[], root, root, &[&bumped]);
    fs::write(
        root.join("MODULE.bazel"),
        MODULE_TEXT.replace("a.patch", "c.patch"),
    )
    .expect("write");
    let error = drops.drop_fixed(root, &bumped).expect_err("not listed");
    let message = error.to_string();
    assert!(message.contains("MODULE.bazel"), "{message}");
    assert!(message.contains("a.patch"), "{message}");
    assert_eq!(error.location().map(Location::file), Some("MODULE.bazel"));
}

#[test]
fn a_bumped_override_flags_the_patches_its_version_fixes() {
    let dir = patched_workspace(&MODULE_TEXT.replace("\"1.0.0\"", "\"1.1.0\""));
    let root = dir.path();
    let runner = Released::new(RELEASED, 0);
    let flagged = released_in_bumps(&runner, &[], root, root, MODULE_TEXT).expect("checked");
    let flagged_next: Vec<_> = flagged
        .iter()
        .map(|patch_row| {
            let (ref patch, ref version) = *patch_row;
            (patch.path.as_str(), version.as_str())
        })
        .collect();
    assert_eq!(flagged_next, [("patches/m/a.patch", "1.1.0")]);
    let current = read_file(root, "MODULE.bazel");
    let unchanged = Released::new(RELEASED, 0);
    let flagged_checked =
        released_in_bumps(&unchanged, &[], root, root, &current).expect("checked");
    assert_eq!(flagged_checked.len(), 0);
    assert!(unchanged.seen.borrow().is_empty());
    fs::remove_file(root.join(patch_fix::UPSTREAM_SCRIPT)).expect("rm");
    assert_eq!(
        released_in_bumps(&unchanged, &[], root, root, MODULE_TEXT)
            .expect("off")
            .len(),
        0
    );
}

#[test]
fn both_checks_start_bazel_with_the_startup_options_of_the_run() {
    let dir = patched_workspace(&MODULE_TEXT.replace("\"1.0.0\"", "\"1.1.0\""));
    let root = dir.path();
    let runner = Released::new(RELEASED, 0);
    let startup = ["--output_base=/ob".to_owned()];
    let bumped = module_candidate("m", "1.1.0");
    let (_, checked) = find(&runner, &startup, root, root, &[&bumped]);
    checked.expect("candidates");
    let flagged = released_in_bumps(&runner, &startup, root, root, MODULE_TEXT).expect("bumps");
    assert_eq!(flagged.len(), 1);
    let seen = runner.seen.borrow();
    assert_eq!(seen.len(), 2);
    for argv in seen.iter() {
        let verb = argv.iter().position(|arg| arg == "run").expect("verb");
        assert!(argv[..verb].contains(&startup[0]), "{argv:?}");
    }
}
