use crate::fs::{
    is_link, is_remote, link_dir, link_entry, make_writable, remove_install_base, remove_tree,
    space,
};
#[cfg(unix)]
use crate::process;
#[cfg(unix)]
use core::mem;
use std::fs;
use std::fs::File;
#[cfg(unix)]
use std::io::Error;
use std::io::ErrorKind;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

#[test]
fn the_space_of_the_temp_dir_is_known() {
    let dir = dx_test_scratch::tempdir("dx-os-sys-space-");
    let space = space(dir.path()).expect("statvfs");
    assert!(space.total > 0);
    assert!(space.free <= space.total);
}

#[test]
fn the_temp_dir_is_not_remote() {
    let dir = dx_test_scratch::tempdir("dx-os-sys-remote-");
    assert!(!is_remote(dir.path()).expect("statfs"));
}

#[test]
fn whether_a_missing_dir_is_remote_is_an_error() {
    let dir = dx_test_scratch::tempdir("dx-os-sys-remote-missing-");
    drop(is_remote(&dir.path().join("no/such/dx/dir")).expect_err("missing dir"));
}

#[test]
fn the_space_of_a_missing_dir_is_an_error() {
    let dir = dx_test_scratch::tempdir("dx-os-sys-missing-");
    drop(space(&dir.path().join("no/such/dx/dir")).expect_err("missing dir"));
}

#[test]
fn link_entry_shares_files_and_directories_with_their_targets() {
    let scratch = dx_test_scratch::tempdir("dx-link-entry-");
    let file = scratch.path().join("target.txt");
    let dir = scratch.path().join("target");
    fs::write(&file, "body").expect("file");
    fs::create_dir_all(&dir).expect("dir");
    let file_link = scratch.path().join("link.txt");
    let dir_link = scratch.path().join("link");
    link_entry(&file, &file_link).expect("file link");
    link_entry(&dir, &dir_link).expect("dir link");
    assert!(is_link(&dir_link));
    fs::write(&file, "changed").expect("rewrite");
    fs::write(dir.join("late.txt"), "late").expect("late file");
    assert_eq!(fs::read_to_string(&file_link).expect("file"), "changed");
    assert_eq!(
        fs::read_to_string(dir_link.join("late.txt")).expect("late"),
        "late"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn make_writable_clears_read_only_entries_but_not_through_links() {
    let scratch = dx_test_scratch::tempdir("dx-writable-tree-");
    let tree = scratch.path().join("tree");
    let outside = scratch.path().join("outside");
    let kept = outside.join("kept.txt");
    fs::create_dir_all(&tree).expect("tree");
    fs::create_dir_all(&outside).expect("outside");
    let read_only = |path: &Path| fs::metadata(path).expect("entry").permissions().readonly();
    let set_read_only = |path: &Path| {
        fs::write(path, "x").expect("file");
        let mut permissions = fs::metadata(path).expect("file").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).expect("read-only");
    };
    set_read_only(&tree.join("f"));
    set_read_only(&kept);
    link_dir(&outside, &tree.join("link")).expect("link");
    make_writable(&tree);
    assert!(!read_only(&tree.join("f")));
    assert!(read_only(&kept), "a link target keeps its mode");
    make_writable(&outside);
    fs::remove_dir_all(&tree).expect("remove");
    scratch.close().expect("cleanup");
}

#[test]
fn make_writable_ignores_a_missing_path() {
    let scratch = dx_test_scratch::tempdir("dx-writable-missing-");
    make_writable(&scratch.path().join("absent"));
}

#[test]
fn remove_tree_takes_read_only_trees_and_missing_paths() {
    let scratch = dx_test_scratch::tempdir("dx-remove-tree-");
    let read_only = |path: &Path| {
        let mut permissions = fs::metadata(path).expect("entry").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).expect("read-only");
    };
    for (name, locked) in [
        ("open", vec![]),
        ("nested", vec!["a/b/file", "a/b"]),
        ("root", vec!["a/b/file", "a/b", "a", ""]),
    ] {
        let tree = scratch.path().join(name);
        fs::create_dir_all(tree.join("a/b")).expect("dirs");
        fs::write(tree.join("a/b/file"), "x").expect("file");
        for entry in locked {
            read_only(&tree.join(entry));
        }
        for state in ["present", "missing"] {
            remove_tree(&tree).unwrap_or_else(|error| panic!("{name} {state}: {error}"));
            assert!(!tree.exists(), "{name} {state}");
        }
    }
    scratch.close().expect("cleanup");
}

#[test]
fn remove_tree_keeps_what_a_link_points_to() {
    let scratch = dx_test_scratch::tempdir("dx-remove-tree-link-");
    let outside = scratch.path().join("outside");
    let kept = outside.join("kept.txt");
    let tree = scratch.path().join("tree");
    fs::create_dir_all(&outside).expect("outside");
    fs::create_dir_all(&tree).expect("tree");
    fs::write(&kept, "x").expect("file");
    let mut permissions = fs::metadata(&kept).expect("file").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&kept, permissions).expect("read-only");
    link_dir(&outside, &tree.join("link")).expect("link");
    remove_tree(&tree).expect("remove");
    assert!(!tree.exists());
    let left = fs::metadata(&kept).expect("the linked file stays");
    assert!(left.permissions().readonly(), "and keeps its mode");
    make_writable(&outside);
    scratch.close().expect("cleanup");
}

#[test]
fn remove_tree_leaves_a_file_alone_and_names_it() {
    let scratch = dx_test_scratch::tempdir("dx-remove-tree-file-");
    let file = scratch.path().join("file");
    fs::write(&file, "x").expect("file");
    let mut permissions = fs::metadata(&file).expect("file").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions).expect("read-only");
    let error = remove_tree(&file).expect_err("a file is not a tree");
    assert_eq!(error.kind(), ErrorKind::NotADirectory);
    assert!(
        error
            .to_string()
            .starts_with(&format!("remove {}: ", file.display())),
        "{error}"
    );
    let left = fs::metadata(&file).expect("the file stays");
    assert!(left.permissions().readonly(), "and keeps its mode");
    make_writable(&file);
    scratch.close().expect("cleanup");
}

#[cfg(windows)]
#[test]
fn remove_tree_reports_a_tree_held_open() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let scratch = dx_test_scratch::tempdir("dx-remove-tree-held-");
    let tree = scratch.path().join("tree");
    fs::create_dir_all(&tree).expect("tree");
    let held = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(tree.join("f"))
        .expect("hold a file open");
    let _held_open = remove_tree(&tree).expect_err("the file is held open");
    drop(held);
    remove_tree(&tree).expect("remove");
}

#[cfg(unix)]
fn scratch_file(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, "").expect("scratch file");
    path
}

#[cfg(unix)]
#[test]
fn the_user_ids_own_a_new_file() {
    use std::os::unix::fs::MetadataExt as _;
    let dir = dx_test_scratch::tempdir("dx-os-sys-owned-");
    let file = scratch_file(dir.path(), "owned");
    let owner = fs::metadata(&file).expect("metadata").uid();
    fs::remove_file(&file).expect("remove");
    assert_eq!(process::user_id(), owner);
    assert_eq!(process::effective_user_id(), owner);
}

#[cfg(target_os = "linux")]
#[test]
fn the_write_lock_probe_sees_ofd_locks_and_ignores_flock() {
    use crate::fs::write_locked;
    use std::os::fd::AsRawFd as _;
    let dir = dx_test_scratch::tempdir("dx-os-sys-lock-");
    let path = scratch_file(dir.path(), "lock");
    let probe = File::open(&path).expect("open");
    assert!(!write_locked(&probe).expect("probe"));

    let flocked = File::open(&path).expect("open");
    flocked.try_lock().expect("flock");
    assert!(!write_locked(&probe).expect("probe"));
    drop(flocked);

    let held = File::options()
        .read(true)
        .write(true)
        .open(&path)
        .expect("open");
    // SAFETY: a zeroed `flock` is valid; the fields the call reads are set below.
    let mut request: libc::flock = unsafe { mem::zeroed() };
    request.l_type = libc::c_short::try_from(libc::F_WRLCK).expect("short");
    request.l_whence = libc::c_short::try_from(libc::SEEK_SET).expect("short");
    // SAFETY: the fd is open and `request` is a valid `flock`.
    let status = unsafe { libc::fcntl(held.as_raw_fd(), libc::F_OFD_SETLK, &mut request) };
    assert_eq!(status, 0i32, "{}", Error::last_os_error());
    assert!(write_locked(&probe).expect("probe"));
    drop(held);
    assert!(!write_locked(&probe).expect("probe"));
    fs::remove_file(&path).expect("remove");
}

#[test]
fn link_dir_creates_a_link_that_reads_back_and_resolves() {
    let scratch = dx_test_scratch::tempdir("dx-link-dir-");
    let target = scratch.path().join("target");
    let link = scratch.path().join("link");
    fs::create_dir_all(&target).expect("target");
    fs::write(target.join("file.txt"), "body").expect("file");
    link_dir(&target, &link).expect("link");
    assert!(is_link(&link));
    assert!(!is_link(&target));
    assert!(!is_link(&scratch.path().join("missing")));
    assert_eq!(
        fs::canonicalize(fs::read_link(&link).expect("read")).expect("canonical"),
        fs::canonicalize(&target).expect("canonical")
    );
    assert_eq!(
        fs::read_to_string(link.join("file.txt")).expect("through"),
        "body"
    );
}

#[test]
fn link_dir_resolves_a_relative_target_against_the_link_parent() {
    let scratch = dx_test_scratch::tempdir("dx-link-dir-rel-");
    let target = scratch.path().join("target");
    let parent = scratch.path().join("parent");
    let link = parent.join("link");
    fs::create_dir_all(&target).expect("target");
    fs::create_dir_all(&parent).expect("parent");
    fs::write(target.join("file.txt"), "body").expect("file");
    link_dir(Path::new("../target"), &link).expect("link");
    assert!(is_link(&link));
    assert_eq!(
        fs::read_to_string(link.join("file.txt")).expect("through"),
        "body"
    );
}

#[test]
fn removing_a_directory_link_keeps_the_target() {
    let scratch = dx_test_scratch::tempdir("dx-link-dir-rm-");
    let target = scratch.path().join("target");
    let link = scratch.path().join("link");
    fs::create_dir_all(&target).expect("target");
    fs::write(target.join("file.txt"), "body").expect("file");
    link_dir(&target, &link).expect("link");
    #[cfg(unix)]
    fs::remove_file(&link).expect("remove");
    #[cfg(windows)]
    fs::remove_dir(&link).expect("remove");
    assert!(!is_link(&link));
    drop(fs::symlink_metadata(&link).expect_err("removed"));
    assert!(target.join("file.txt").is_file());
}

#[test]
fn link_dir_accepts_forward_slash_paths() {
    let scratch = dx_test_scratch::tempdir("dx-link-dir-slash-");
    let target = scratch.path().join("target");
    fs::create_dir_all(&target).expect("target");
    fs::write(target.join("file.txt"), "body").expect("file");
    let forward = |path: &Path| path.to_string_lossy().replace('\\', "/");
    let link = scratch.path().join("link");
    link_dir(Path::new(&forward(&target)), Path::new(&forward(&link))).expect("link");
    assert!(is_link(&link));
    assert_eq!(
        fs::read_to_string(link.join("file.txt")).expect("through"),
        "body"
    );
}

#[cfg(unix)]
#[test]
fn is_executable_follows_the_execute_bits() {
    let dir = dx_test_scratch::tempdir("dx-os-sys-exec-");
    let file = dir.path().join("tool");
    fs::write(&file, b"x").expect("write");
    assert!(!crate::fs::is_executable(
        &fs::metadata(&file).expect("metadata")
    ));
    crate::fs::set_executable(&file).expect("chmod");
    assert!(crate::fs::is_executable(
        &fs::metadata(&file).expect("metadata")
    ));
}

#[test]
fn change_sees_a_rewrite_that_keeps_the_mtime_and_tells_files_apart() {
    let dir = dx_test_scratch::tempdir("dx-os-sys-change-");
    let first = dir.path().join("first");
    let second = dir.path().join("second");
    fs::write(&first, b"one").expect("write first");
    fs::write(&second, b"two").expect("write second");
    let meta = fs::metadata(&first).expect("metadata");
    let before = crate::fs::change(&first, &meta).expect("change");
    assert_eq!(
        crate::fs::change(&first, &meta).expect("change again"),
        before
    );
    let other = crate::fs::change(&second, &fs::metadata(&second).expect("metadata"))
        .expect("change of second");
    assert_ne!(other.file_id, before.file_id);
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(30);
    let after = loop {
        fs::write(&first, b"ONE").expect("rewrite");
        fs::OpenOptions::new()
            .write(true)
            .open(&first)
            .and_then(|file| file.set_modified(meta.modified().expect("mtime")))
            .expect("restore mtime");
        let rewritten = fs::metadata(&first).expect("metadata after");
        assert_eq!(rewritten.modified().ok(), meta.modified().ok());
        let after = crate::fs::change(&first, &rewritten).expect("change after");
        assert!(
            after.ctime_nanos >= before.ctime_nanos,
            "{after:?} after {before:?}"
        );
        if after.ctime_nanos > before.ctime_nanos {
            break after;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "rewrites never moved the change time past {before:?}"
        );
    };
    assert_eq!(after.file_id, before.file_id);
}

#[derive(Debug, Clone, Copy)]
enum LockBefore {
    Missing,
    Free,
    HeldShared,
}

#[cfg(unix)]
fn hold_shared(path: &Path) -> File {
    use std::os::fd::AsRawFd as _;
    let file = File::open(path).expect("open");
    // SAFETY: a zeroed `flock` is valid; the fields the call reads are set below.
    let mut request: libc::flock = unsafe { mem::zeroed() };
    request.l_type = libc::c_short::try_from(libc::F_RDLCK).expect("short");
    request.l_whence = libc::c_short::try_from(libc::SEEK_SET).expect("short");
    // SAFETY: the fd is open and `request` is a valid `flock`.
    let status = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &raw const request) };
    assert_eq!(status, 0i32, "{}", Error::last_os_error());
    file
}

#[cfg(windows)]
fn hold_shared(path: &Path) -> File {
    let file = File::open(path).expect("open");
    file.try_lock_shared().expect("shared lock");
    file
}

#[test]
fn an_install_base_goes_with_its_lock_only_while_no_process_holds_the_lock() {
    let cases = [
        ("free lock", LockBefore::Free, true, (true, false, false)),
        (
            "no lock yet",
            LockBefore::Missing,
            true,
            (true, false, false),
        ),
        (
            "held by a client",
            LockBefore::HeldShared,
            true,
            (false, true, true),
        ),
        (
            "removal fails",
            LockBefore::Free,
            false,
            (false, true, true),
        ),
    ];
    let scratch = dx_test_scratch::tempdir("dx-install-base-");
    for (index, (name, before, removable, expected)) in cases.into_iter().enumerate() {
        let key = format!("{index:032x}");
        let dir = scratch.path().join(&key);
        fs::create_dir_all(dir.join("embedded_tools")).expect("install base");
        let lock = scratch.path().join(format!("{key}.lock"));
        if !matches!(before, LockBefore::Missing) {
            fs::write(&lock, "").expect("lock");
        }
        let holder = matches!(before, LockBefore::HeldShared).then(|| hold_shared(&lock));
        let removed =
            remove_install_base(&dir, |path| removable && fs::remove_dir_all(path).is_ok());
        drop(holder);
        assert_eq!(
            (removed, dir.exists(), lock.exists()),
            expected,
            "{name}: {before:?}"
        );
    }
}
