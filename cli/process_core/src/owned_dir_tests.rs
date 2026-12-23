use super::*;
use dx_test_scratch::{tempdir, write_file};
use std::path::PathBuf;

const GONE: u32 = u32::MAX - 7;

fn left_behind(base: &Path, name: &str) -> PathBuf {
    write_file(base, &format!("{name}/{OWNER_LOCK}"), "");
    write_file(base, &format!("{name}/home/cache"), "x");
    base.join(name)
}

#[test]
fn create_removes_only_dirs_of_its_kind_whose_owner_is_gone() {
    let base = tempdir("owned-dir-");
    let root = base.path();
    let abandoned = left_behind(root, &format!("dx-tool-{GONE}-abc"));
    let locked = left_behind(root, &format!("dx-tool-{GONE}-locked"));
    let lock = lease::try_lock_file(&locked.join(OWNER_LOCK), false)
        .expect("open lock")
        .expect("free lock");
    let unowned = format!("dx-tool-{GONE}-unowned");
    write_file(root, &format!("{unowned}/file"), "x");
    let kept = [
        locked,
        root.join(unowned),
        left_behind(root, &format!("dx-tool-{}-opening", process::id())),
        left_behind(root, &format!("dx-tool-other-{GONE}-abc")),
        left_behind(root, &format!("dx-other-{GONE}-abc")),
        left_behind(root, &format!("dx-tool-{GONE}")),
    ];

    let dir = OwnedDir::create(root, "dx-tool").expect("owned dir");

    assert!(!abandoned.exists(), "{} must go", abandoned.display());
    for path in &kept {
        assert!(path.is_dir(), "{} must stay", path.display());
    }
    assert!(dir.path().is_dir());
    drop(lock);
}

#[test]
fn dirs_of_one_process_are_distinct_and_gone_after_close_or_drop() {
    let base = tempdir("owned-dir-");
    let closed = OwnedDir::create(base.path(), "dx-tool").expect("first dir");
    let dropped = OwnedDir::create(base.path(), "dx-tool").expect("second dir");
    let paths = [closed.path().to_path_buf(), dropped.path().to_path_buf()];
    assert_ne!(closed.path(), dropped.path());
    assert!(paths.iter().all(|path| path.is_dir()), "{paths:?}");
    closed.close().expect("close");
    drop(dropped);
    assert!(paths.iter().all(|path| !path.exists()), "{paths:?}");
}

#[test]
fn close_tolerates_a_dir_already_removed() {
    let base = tempdir("owned-dir-");
    let dir = OwnedDir::create(base.path(), "dx-tool").expect("owned dir");
    fs::remove_dir_all(dir.path()).expect("removed by someone else");
    dir.close().expect("close");
}
