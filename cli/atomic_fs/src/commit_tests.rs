use super::*;
use dx_os_sys_core::fs::{link_dir, link_file};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;

fn root_at(dir: &Path) -> ManagedRoot {
    ManagedRoot::new(dir.to_path_buf())
}

#[test]
fn second_acquire_reports_busy_with_the_lock_path() {
    let scratch = dx_test_scratch::tempdir("dx-commit-lock-");
    let _holding = dx_testing::holding();
    let root = root_at(&state::local_dir(scratch.path()));
    fs::create_dir_all(root.dir()).expect("root");
    assert_eq!(root.dir(), state::local_dir(scratch.path()));
    assert_eq!(
        root.lock_path(),
        state::local_dir(scratch.path()).join(COMMIT_LOCK_FILE_NAME)
    );
    let held = acquire_commit_lock(&root, Duration::from_secs(10)).expect("hold commit lock");
    let busy = acquire_commit_lock(&root, Duration::ZERO).expect_err("locked root is busy");
    match &busy {
        LockError::Busy { path, holder } => {
            assert_eq!(path, &root.lock_path());
            let pid = format!("pid {}", process::id());
            assert!(holder.as_deref().expect("holder").contains(&pid));
        }
        LockError::LockFailed { .. } => panic!("expected busy: {busy:?}"), // LCOV_EXCL_LINE - reason: test failure arm, issue: 8104
    }
    assert!(
        busy.to_string()
            .ends_with("wait for it to finish, then retry")
    );
    drop(held);
    drop(acquire_commit_lock(&root, Duration::ZERO).expect("released lock acquires"));
    scratch.close().expect("cleanup");
}

#[test]
fn busy_without_a_holder_file_names_another_dx_command() {
    let scratch = dx_test_scratch::tempdir("dx-commit-no-holder-");
    let root = root_at(&state::local_dir(scratch.path()));
    fs::create_dir_all(root.dir()).expect("root");
    let _held = acquire_commit_lock(&root, Duration::from_secs(10)).expect("hold");
    fs::remove_file(root.dir().join(COMMIT_HOLDER_FILE_NAME)).expect("remove holder");
    let busy = acquire_commit_lock(&root, Duration::ZERO).expect_err("busy");
    assert!(busy.to_string().contains("another dx command"));
    scratch.close().expect("cleanup");
}

#[test]
fn lock_open_failure_reports_the_path_and_keeps_foreign_state() {
    let scratch = dx_test_scratch::tempdir("dx-commit-lock-open-");
    let root = root_at(&state::local_dir(scratch.path()));
    fs::create_dir_all(root.dir()).expect("root");
    fs::create_dir_all(root.lock_path()).expect("lock is a directory");
    let error = acquire_commit_lock(&root, Duration::from_secs(1)).expect_err("open fails");
    match &error {
        LockError::LockFailed { path, reason } => {
            assert_eq!(path, &root.lock_path());
            assert_ne!(reason, "");
        }
        LockError::Busy { .. } => {
            panic!("a directory lock file is not busy: {error:?}")
        } // LCOV_EXCL_LINE - reason: test failure arm, issue: 8104
    }
    assert!(root.lock_path().is_dir(), "the foreign directory survives");
    scratch.close().expect("cleanup");
}

#[test]
fn handed_off_handles_keep_the_lock() {
    let scratch = dx_test_scratch::tempdir("dx-commit-handoff-");
    let _holding = dx_testing::holding();
    let root = root_at(&state::local_dir(scratch.path()));
    fs::create_dir_all(root.dir()).expect("root");
    let lock = acquire_commit_lock(&root, Duration::from_secs(10)).expect("acquire");
    let file = lock.into_file();
    assert!(matches!(
        acquire_commit_lock(&root, Duration::ZERO).expect_err("handle stays locked"),
        LockError::Busy {
            holder: _holder,
            path: _path
        }
    ));
    drop(file);
    drop(acquire_commit_lock(&root, Duration::ZERO).expect("dropped handle releases"));
    scratch.close().expect("cleanup");
}

#[test]
fn stale_stage_clear_matches_the_entry_kind() {
    let scratch = dx_test_scratch::tempdir("dx-commit-stage-kinds-");
    let stage = scratch.path().join("current.next");
    assert!(
        clear_stale_stage(&stage).is_ok(),
        "a missing staged entry needs no clearing"
    );

    link_dir(Path::new("missing-target"), &stage).expect("dangling directory link");
    clear_stale_stage(&stage).expect("clear dangling directory link");
    assert!(stage.symlink_metadata().is_err(), "directory link removed");

    let file = scratch.path().join("foreign.txt");
    fs::write(&file, "foreign").expect("foreign file");
    link_file(&file, &stage).expect("file link");
    clear_stale_stage(&stage).expect("clear file link");
    assert!(stage.symlink_metadata().is_err(), "file link removed");
    assert!(file.is_file(), "the linked file survives");

    fs::write(&stage, "foreign").expect("foreign staged file");
    clear_stale_stage(&stage).expect("clear foreign staged file");
    assert!(stage.symlink_metadata().is_err(), "file removed");

    fs::create_dir_all(&stage).expect("foreign staged dir");
    let error = clear_stale_stage(&stage).expect_err("a staged directory stays refused");
    assert!(matches!(
        error,
        CommitError::Foreign {
            path: _path,
            reason: _reason
        }
    ));
    assert!(stage.is_dir(), "the refused directory survives");
    scratch.close().expect("cleanup");
}

#[test]
fn stale_stage_inside_a_file_reports_without_clearing() {
    let scratch = dx_test_scratch::tempdir("dx-commit-stage-parent-");
    let file = scratch.path().join("foreign");
    fs::write(&file, "foreign").expect("foreign file");
    let error = clear_stale_stage(&file.join("child")).expect_err("uninspectable stage fails");
    assert!(matches!(error, CommitError::Install { reason: _reason }));
    assert_eq!(fs::read(&file).expect("foreign preserved"), b"foreign");
    scratch.close().expect("cleanup");
}

#[test]
#[cfg(unix)]
fn stale_stage_in_a_read_only_directory_reports_without_clearing() {
    let scratch = dx_test_scratch::tempdir("dx-commit-stage-readonly-");
    let guarded = scratch.path().join("guarded");
    fs::create_dir_all(&guarded).expect("guarded dir");
    let stage = guarded.join("current.next");
    fs::write(&stage, "stale").expect("staged file");
    fs::set_permissions(&guarded, fs::Permissions::from_mode(0o555)).expect("chmod");
    dx_test_scratch::obey_permissions();
    let result = clear_stale_stage(&stage);
    fs::set_permissions(&guarded, fs::Permissions::from_mode(0o755)).expect("chmod");
    let error = result.expect_err("unremovable stage fails");
    assert!(matches!(error, CommitError::Install { reason: _reason }));
    assert_eq!(fs::read(&stage).expect("refused stage survives"), b"stale");
    scratch.close().expect("cleanup");
}

#[test]
#[cfg(windows)]
fn stale_stage_held_open_reports_without_clearing() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let scratch = dx_test_scratch::tempdir("dx-commit-stage-held-");
    let stage = scratch.path().join("current.next");
    fs::write(&stage, "stale").expect("staged file");
    let held = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&stage)
        .expect("hold the stage open");
    let error = clear_stale_stage(&stage).expect_err("a held stage fails");
    assert!(matches!(error, CommitError::Install { .. }));
    drop(held);
    assert_eq!(fs::read(&stage).expect("refused stage survives"), b"stale");
    scratch.close().expect("cleanup");
}

fn swap_in(dir: &Path, target: &str) -> PointerSwap {
    PointerSwap {
        current: dir.join("current"),
        kind: PointerKind::Directory,
        stage: dir.join("current.next"),
        target: PathBuf::from(target),
    }
}

fn recorded_target(dir: &Path, target: &str) -> PathBuf {
    if cfg!(windows) {
        dir.join(target)
    } else {
        PathBuf::from(target)
    }
}

#[test]
fn publish_fresh_swap_installs_the_pointer() {
    let scratch = dx_test_scratch::tempdir("dx-commit-publish-fresh-");
    let dir = scratch.path().join("setups");
    fs::create_dir_all(&dir).expect("setups dir");
    let swap = swap_in(&dir, "record-a");
    publish_pointer_swap(&swap).expect("fresh publish");
    assert_eq!(
        fs::read_link(&swap.current).expect("pointer target"),
        recorded_target(&dir, "record-a")
    );
    assert!(
        swap.stage.symlink_metadata().is_err(),
        "the staged entry is consumed by the rename"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn republish_same_swap_is_idempotent() {
    let scratch = dx_test_scratch::tempdir("dx-commit-publish-idempotent-");
    let dir = scratch.path().join("setups");
    fs::create_dir_all(&dir).expect("setups dir");
    let swap = swap_in(&dir, "record-a");
    publish_pointer_swap(&swap).expect("first publish");
    publish_pointer_swap(&swap).expect("republish");
    assert_eq!(
        fs::read_link(&swap.current).expect("pointer target"),
        recorded_target(&dir, "record-a")
    );
    scratch.close().expect("cleanup");
}

#[test]
fn publish_replaces_the_prior_pointer() {
    let scratch = dx_test_scratch::tempdir("dx-commit-publish-replace-");
    let dir = scratch.path().join("setups");
    fs::create_dir_all(&dir).expect("setups dir");
    publish_pointer_swap(&swap_in(&dir, "record-a")).expect("first publish");
    publish_pointer_swap(&swap_in(&dir, "record-b")).expect("replacement publish");
    assert_eq!(
        fs::read_link(dir.join("current")).expect("pointer target"),
        recorded_target(&dir, "record-b")
    );
    scratch.close().expect("cleanup");
}

#[test]
fn publish_clears_a_stale_file_stage_first() {
    let scratch = dx_test_scratch::tempdir("dx-commit-publish-stale-");
    let dir = scratch.path().join("setups");
    fs::create_dir_all(&dir).expect("setups dir");
    fs::write(dir.join("current.next"), "stale").expect("stale stage file");
    publish_pointer_swap(&swap_in(&dir, "record-a")).expect("publish over stale stage");
    assert_eq!(
        fs::read_link(dir.join("current")).expect("pointer target"),
        recorded_target(&dir, "record-a")
    );
    scratch.close().expect("cleanup");
}

#[test]
fn publish_failure_keeps_the_prior_pointer() {
    let scratch = dx_test_scratch::tempdir("dx-commit-publish-failure-");
    let dir = scratch.path().join("setups");
    fs::create_dir_all(&dir).expect("setups dir");
    publish_pointer_swap(&swap_in(&dir, "record-a")).expect("first publish");
    let current = dir.join("current");
    dx_test_scratch::remove_directory_link(&current).expect("remove pointer");
    fs::create_dir_all(&current).expect("blocking directory");
    let marker = current.join("kept.txt");
    fs::write(&marker, "prior").expect("prior marker");
    let error = publish_pointer_swap(&swap_in(&dir, "record-b")).expect_err("rename must fail");
    assert!(matches!(error, CommitError::Install { reason: _reason }));
    assert_eq!(fs::read(&marker).expect("prior state survives"), b"prior");
    scratch.close().expect("cleanup");
}

#[test]
fn publish_stage_failure_keeps_the_prior_pointer() {
    let scratch = dx_test_scratch::tempdir("dx-commit-publish-stage-");
    let dir = scratch.path().join("setups");
    fs::create_dir_all(&dir).expect("setups dir");
    publish_pointer_swap(&swap_in(&dir, "record-a")).expect("first publish");
    let broken = PointerSwap {
        current: dir.join("current"),
        kind: PointerKind::Directory,
        stage: dir.join("absent-parent").join("current.next"),
        target: PathBuf::from("record-b"),
    };
    let error = publish_pointer_swap(&broken).expect_err("staging without a parent fails");
    assert!(matches!(error, CommitError::Install { reason: _reason }));
    assert_eq!(
        fs::read_link(dir.join("current")).expect("prior pointer survives"),
        recorded_target(&dir, "record-a")
    );
    scratch.close().expect("cleanup");
}

#[test]
fn commit_errors_display() {
    let errors = [
        CommitError::Foreign {
            path: PathBuf::from("/ws/.cache/dx/current.next"),
            reason: "r".to_owned(),
        },
        CommitError::Install {
            reason: "r".to_owned(),
        },
    ];
    for error in &errors {
        assert_ne!(format!("{error}"), "");
    }
    let busy = LockError::Busy {
        holder: None,
        path: PathBuf::from("/ws/.cache/dx/.commit.lock"),
    };
    assert_ne!(format!("{busy}"), "");
}

fn tree_swap_in(dir: &Path) -> TreeSwap {
    TreeSwap {
        current: dir.join("bin"),
        retired: dir.join("bin.prev"),
        stage: dir.join("bin.stage"),
    }
}

fn install_reason(error: CommitError) -> String {
    match error {
        CommitError::Install { reason } => reason,
        other @ CommitError::Foreign { .. } => {
            panic!("expected install: {other:?}")
        } // LCOV_EXCL_LINE - reason: test failure arm, issue: 8104
    }
}

#[test]
fn tree_swap_replaces_the_current_tree_and_drops_the_retired_one() {
    let scratch = dx_test_scratch::tempdir("dx-tree-swap-");
    let swap = tree_swap_in(scratch.path());
    fs::create_dir_all(&swap.current).expect("current");
    fs::write(swap.current.join("old"), "old").expect("old");
    fs::create_dir_all(&swap.stage).expect("stage");
    fs::write(swap.stage.join("new"), "new").expect("new");
    publish_tree_swap(&swap).expect("publish");
    assert!(swap.current.join("new").exists());
    assert!(!swap.current.join("old").exists());
    assert!(!swap.retired.exists());
    assert!(!swap.stage.exists());
    scratch.close().expect("cleanup");
}

#[test]
fn tree_swap_clears_what_an_interrupted_swap_left_behind() {
    let scratch = dx_test_scratch::tempdir("dx-tree-swap-");
    let swap = tree_swap_in(scratch.path());
    for (dir, file) in [
        (&swap.current, "old"),
        (&swap.retired, "older"),
        (&swap.stage, "new"),
    ] {
        fs::create_dir_all(dir).expect("tree");
        fs::write(dir.join(file), file).expect("file");
    }
    publish_tree_swap(&swap).expect("publish");
    assert!(swap.current.join("new").exists());
    assert!(!swap.retired.exists());
    scratch.close().expect("cleanup");
}

#[test]
fn tree_swap_installs_a_fresh_tree() {
    let scratch = dx_test_scratch::tempdir("dx-tree-swap-fresh-");
    let swap = tree_swap_in(scratch.path());
    fs::create_dir_all(&swap.stage).expect("stage");
    publish_tree_swap(&swap).expect("publish");
    assert!(swap.current.is_dir());
    assert!(!swap.stage.exists());
    scratch.close().expect("cleanup");
}

#[test]
fn crash_restore_failure_reports_install() {
    let scratch = dx_test_scratch::tempdir("dx-tree-swap-crash-fail-");
    let root = scratch.path();
    let blocker = root.join("blocker");
    fs::write(&blocker, "file blocks dir").expect("blocker file");
    let swap = TreeSwap {
        current: blocker.join("bin"),
        retired: root.join("bin.prev"),
        stage: root.join("bin.stage"),
    };
    fs::create_dir_all(&swap.retired).expect("prev dir");
    let reason = install_reason(recover_tree_swap(&swap).unwrap_err());
    assert!(reason.contains("cannot restore interrupted tree"));
    scratch.close().expect("cleanup");
}

#[test]
fn recover_keeps_a_present_current_tree() {
    let scratch = dx_test_scratch::tempdir("dx-tree-swap-recover-");
    let swap = tree_swap_in(scratch.path());
    recover_tree_swap(&swap).expect("nothing retired");
    fs::create_dir_all(&swap.current).expect("current");
    fs::create_dir_all(&swap.retired).expect("retired");
    recover_tree_swap(&swap).expect("current present");
    assert!(swap.current.is_dir());
    assert!(swap.retired.is_dir());
    scratch.close().expect("cleanup");
}

#[test]
fn tree_swap_failures_report_install() {
    let scratch = dx_test_scratch::tempdir("dx-tree-swap-fail-");
    let root = scratch.path();
    let swap = tree_swap_in(root);
    fs::create_dir_all(&swap.current).expect("bin dir");
    fs::create_dir_all(&swap.stage).expect("stage dir");
    let unreachable = TreeSwap {
        retired: root.join("absent").join("bin.prev"),
        ..swap.clone()
    };
    let reason = install_reason(publish_tree_swap(&unreachable).unwrap_err());
    assert!(reason.contains("cannot retire current tree"));

    let blocker = root.join("blocker");
    fs::write(&blocker, "file blocks dir").expect("blocker file");
    let broken = TreeSwap {
        current: blocker.join("bin"),
        retired: root.join("other.prev"),
        stage: swap.stage,
    };
    let broken_reason = install_reason(publish_tree_swap(&broken).unwrap_err());
    assert!(broken_reason.contains("cannot publish staged tree"));
    scratch.close().expect("cleanup");
}

#[test]
fn tree_swap_publish_failure_restores_previous_tree() {
    let scratch = dx_test_scratch::tempdir("dx-tree-swap-restore-");
    let swap = tree_swap_in(scratch.path());
    fs::create_dir_all(&swap.current).expect("bin dir");
    fs::write(swap.current.join("old"), "old").expect("old");
    let reason = install_reason(publish_tree_swap(&swap).unwrap_err());
    assert!(reason.contains("cannot publish staged tree") && !reason.contains("cannot restore"));
    assert!(swap.current.join("old").exists());
    assert!(!swap.retired.exists());
    scratch.close().expect("cleanup");
}

#[test]
fn tree_swap_restore_failure_reports_both() {
    let scratch = dx_test_scratch::tempdir("dx-tree-swap-both-");
    let swap = tree_swap_in(scratch.path());
    fs::create_dir_all(&swap.current).expect("bin dir");
    fs::write(swap.current.join("old"), "old").expect("old");
    fs::create_dir_all(&swap.stage).expect("stage dir");
    let calls = Cell::new(0u32);
    let rename = |from: &Path, to: &Path| {
        calls.set(calls.get() + 1);
        if calls.get() == 1 {
            fs::rename(from, to)
        } else {
            Err(io::Error::other("locked"))
        }
    };
    let reason = install_reason(publish_tree_swap_with(&swap, &rename).unwrap_err());
    assert!(
        reason.contains("cannot publish staged tree")
            && reason.contains("cannot restore previous tree")
    );
    assert!(!swap.current.exists());
    assert!(swap.retired.join("old").exists());
    recover_tree_swap(&swap).expect("recover");
    assert!(swap.current.join("old").exists());
    scratch.close().expect("cleanup");
}

#[test]
fn busy_keeps_a_holder_label_cut_inside_a_character() {
    let scratch = dx_test_scratch::tempdir("dx-commit-holder-cut-");
    let root = root_at(&state::local_dir(scratch.path()));
    fs::create_dir_all(root.dir()).expect("root");
    let _held = acquire_commit_lock(&root, Duration::from_secs(10)).expect("hold");
    let label = format!("{}\u{e9}tail", "a".repeat(199));
    fs::write(root.dir().join(COMMIT_HOLDER_FILE_NAME), label).expect("holder");
    let busy = acquire_commit_lock(&root, Duration::ZERO).expect_err("busy");
    match busy {
        LockError::Busy { holder, .. } => assert_eq!(holder, Some("a".repeat(199))),
        other @ LockError::LockFailed { .. } => {
            panic!("expected busy: {other:?}")
        } // LCOV_EXCL_LINE - reason: test failure arm, issue: 8104
    }
    scratch.close().expect("cleanup");
}

#[test]
fn failed_publish_removes_its_staged_pointer() {
    let scratch = dx_test_scratch::tempdir("dx-commit-publish-stage-left-");
    let dir = scratch.path().join("setups");
    let swap = swap_in(&dir, "record-b");
    fs::create_dir_all(swap.current.join("kept")).expect("blocking directory");
    drop(publish_pointer_swap(&swap).expect_err("rename must fail"));
    assert!(
        fs::symlink_metadata(&swap.stage).is_err(),
        "stage left behind"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn tree_swap_replaces_a_dangling_link_at_current() {
    let scratch = dx_test_scratch::tempdir("dx-tree-swap-dangling-");
    let swap = tree_swap_in(scratch.path());
    link_dir(scratch.path().join("gone").as_path(), &swap.current).expect("link");
    fs::create_dir_all(&swap.stage).expect("stage");
    fs::write(swap.stage.join("new"), "new").expect("new");
    publish_tree_swap(&swap).expect("publish over a dangling link");
    assert!(swap.current.join("new").exists());
    drop(fs::symlink_metadata(&swap.retired).expect_err("retired path is gone"));
    scratch.close().expect("cleanup");
}

fn install_reason_of_a_refused_swap(dir: &Path, refused: &dyn Fn(&Path, &Path) -> bool) -> String {
    let rename = |from: &Path, to: &Path| {
        if refused(from, to) {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        } else {
            fs::rename(from, to)
        }
    };
    install_reason(
        publish_pointer_swap_with(&swap_in(dir, "record-b"), true, &rename)
            .expect_err("rename must fail"),
    )
}

#[test]
fn a_refused_swap_puts_the_prior_pointer_back() {
    let scratch = dx_test_scratch::tempdir("dx-commit-publish-restore-");
    let dir = scratch.path().join("setups");
    fs::create_dir_all(&dir).expect("setups dir");
    publish_pointer_swap(&swap_in(&dir, "record-a")).expect("first publish");
    let stage = dir.join("current.next");
    for refused in [dir.join("current"), stage.clone()] {
        let reason = install_reason_of_a_refused_swap(&dir, &|from, _| from == refused);
        assert!(
            reason.ends_with("; the prior pointer is preserved"),
            "{reason}"
        );
        assert_eq!(
            fs::read_link(dir.join("current")).expect("prior pointer survives"),
            recorded_target(&dir, "record-a")
        );
        assert!(fs::symlink_metadata(&stage).is_err(), "stage left behind");
    }
    scratch.close().expect("cleanup");
}

#[test]
fn a_swap_that_cannot_restore_says_no_pointer_is_left() {
    let scratch = dx_test_scratch::tempdir("dx-commit-publish-lost-");
    let dir = scratch.path().join("setups");
    fs::create_dir_all(&dir).expect("setups dir");
    publish_pointer_swap(&swap_in(&dir, "record-a")).expect("first publish");
    let current = dir.join("current");
    let reason = install_reason_of_a_refused_swap(&dir, &|_, to| to == current);
    assert!(
        reason.contains("cannot restore the prior pointer from")
            && reason.ends_with("; no pointer is there now, run the command again"),
        "{reason}"
    );
    scratch.close().expect("cleanup");
}
