#[cfg(unix)]
use crate::fs::usable_blocks;
use crate::fs::{
    empty_output_base, is_link, is_remote, link_dir, link_entry, remove_install_base,
    remove_install_base_after_open, space, try_lock_exclusive,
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

#[cfg(unix)]
#[test]
fn blocks_that_only_root_can_use_are_not_part_of_the_disk() {
    assert_eq!(usable_blocks(252, 236, 54), 70);
    assert_eq!(usable_blocks(100, 40, 40), 100);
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

#[cfg(unix)]
#[test]
fn a_lock_taken_through_an_inherited_descriptor_lasts_as_long_as_the_descriptor() {
    use crate::fs::inherited;
    use std::os::fd::AsRawFd as _;
    let dir = dx_test_scratch::tempdir("dx-os-sys-inherited-");
    let path = scratch_file(dir.path(), "lock");
    let owner = File::open(&path).expect("open");
    let copy = inherited(owner.as_raw_fd()).expect("copy");
    copy.try_lock().expect("lock");
    drop(copy);
    let other = File::open(&path).expect("open");
    assert!(other.try_lock().is_err());
    drop(owner);
    other.try_lock().expect("free");
    let closed = inherited(i32::MAX).expect_err("a number that is not open");
    assert_eq!(closed.raw_os_error(), Some(libc::EBADF));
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
        let removed = remove_install_base(&dir, |path| {
            Ok(removable && fs::remove_dir_all(path).is_ok())
        })
        .expect("lock state");
        drop(holder);
        assert_eq!(
            (removed, dir.exists(), lock.exists()),
            expected,
            "{name}: {before:?}"
        );
    }
}

#[test]
fn a_cleanup_locks_the_current_lock_file_after_another_cleanup_deleted_the_one_it_opened() {
    for (client_extracts, expected) in [(true, (false, true, true)), (false, (true, false, false))]
    {
        let scratch = dx_test_scratch::tempdir("dx-install-base-relock-");
        let dir = scratch.path().join("install");
        let lock = scratch.path().join("install.lock");
        let extract = || fs::create_dir_all(dir.join("embedded_tools")).expect("install base");
        extract();
        let mut client = None;
        let mut other_cleanup = Some(|| {
            assert!(
                remove_install_base(&dir, |path| fs::remove_dir_all(path).map(|()| true))
                    .expect("removed")
            );
            assert!(!lock.exists());
            extract();
            fs::write(&lock, "").expect("lock of the client");
            client_extracts.then(|| hold_shared(&lock))
        });
        let removed = remove_install_base_after_open(
            &dir,
            |path| {
                let late = File::options().write(true).open(&lock).expect("lock");
                assert!(
                    !try_lock_exclusive(&late).expect("lock state"),
                    "a client that starts now has to wait"
                );
                fs::remove_dir_all(path).map(|()| true)
            },
            || {
                if let Some(run) = other_cleanup.take() {
                    client = run();
                }
            },
        );
        drop(client);
        assert_eq!(
            (removed.expect("lock state"), dir.exists(), lock.exists()),
            expected,
            "client extracts: {client_extracts}"
        );
    }
}

#[test]
fn an_install_base_stays_when_its_lock_file_goes_at_every_attempt() {
    let scratch = dx_test_scratch::tempdir("dx-install-base-lost-");
    let dir = scratch.path().join("install");
    let lock = scratch.path().join("install.lock");
    fs::create_dir_all(&dir).expect("install base");
    let removed = remove_install_base_after_open(
        &dir,
        |path| fs::remove_dir_all(path).map(|()| true),
        || fs::remove_file(&lock).expect("another cleanup"),
    );
    assert!(!removed.expect("lock state"));
    assert!(dir.exists());
}

#[derive(Debug, Clone, Copy)]
struct BaseCase {
    before: LockBefore,
    expected: (bool, bool, bool),
    name: &'static str,
    removable: bool,
    unused: bool,
}

const FREE_BASE: BaseCase = BaseCase {
    before: LockBefore::Free,
    expected: (true, false, false),
    name: "free lock",
    removable: true,
    unused: true,
};

#[test]
fn an_output_base_is_emptied_under_its_lock_only_while_nothing_uses_it() {
    let cases = [
        FREE_BASE,
        BaseCase {
            before: LockBefore::Missing,
            name: "no lock yet",
            ..FREE_BASE
        },
        BaseCase {
            before: LockBefore::HeldShared,
            expected: (false, true, true),
            name: "held by a client",
            ..FREE_BASE
        },
        BaseCase {
            expected: (false, true, true),
            name: "a server uses it",
            unused: false,
            ..FREE_BASE
        },
        BaseCase {
            expected: (false, true, true),
            name: "removal fails",
            removable: false,
            ..FREE_BASE
        },
    ];
    for case in cases {
        let scratch = dx_test_scratch::tempdir("dx-output-base-");
        let dir = scratch.path();
        let lock = dir.join("lock");
        let owner = dir.join("DO_NOT_BUILD_HERE");
        let tree = dir.join("execroot");
        fs::create_dir_all(tree.join("_main")).expect("execroot");
        fs::write(dir.join("command.log"), "").expect("log");
        fs::write(&owner, "/workspace").expect("owner");
        link_dir(&tree, &dir.join("install")).expect("install link");
        if !matches!(case.before, LockBefore::Missing) {
            fs::write(&lock, "").expect("lock");
        }
        let holder = matches!(case.before, LockBefore::HeldShared).then(|| hold_shared(&lock));
        let client_waits = || {
            let client = File::options().write(true).open(&lock).expect("lock");
            assert!(
                !try_lock_exclusive(&client).expect("lock state"),
                "{}: a client that starts now has to wait",
                case.name
            );
        };
        let emptied = empty_output_base(
            dir,
            || {
                client_waits();
                case.unused
            },
            |path| {
                client_waits();
                assert!(owner.exists(), "{}: the base stays listed", case.name);
                if !case.removable {
                    return Err(ErrorKind::PermissionDenied.into());
                }
                fs::remove_dir_all(path)
            },
        );
        drop(holder);
        assert_eq!(
            (matches!(emptied, Ok(true)), tree.exists(), owner.exists()),
            case.expected,
            "{case:?}"
        );
        assert!(lock.exists(), "{case:?}: the lock file stays");
        assert_eq!(
            fs::read_dir(dir).expect("base").count() == 1,
            matches!(emptied, Ok(true)),
            "{case:?}"
        );
    }
}

#[test]
fn a_cleanup_that_stops_halfway_leaves_no_repository_that_bazel_trusts() {
    let scratch = dx_test_scratch::tempdir("dx-output-base-halfway-");
    let dir = scratch.path();
    let repositories = dir.join("external");
    let marker = repositories.join("@foo.marker");
    let fetched = repositories.join("foo").join("BUILD");
    let owner = dir.join("DO_NOT_BUILD_HERE");
    fs::write(&owner, "/workspace").expect("owner");
    let stops_halfway = |path: &Path| {
        let _deleted = fs::remove_file(path.join("foo").join("BUILD"));
        Err(ErrorKind::PermissionDenied.into())
    };
    for cleanup in ["the first cleanup", "a cleanup that finds a leftover"] {
        fs::create_dir_all(repositories.join("foo")).expect("repository");
        fs::write(&fetched, "").expect("fetched file");
        fs::write(&marker, "").expect("marker");
        assert!(
            empty_output_base(dir, || true, stops_halfway).is_err(),
            "{cleanup}: the base is not empty"
        );
        assert!(
            fetched.exists() || !marker.exists(),
            "{cleanup}: Bazel trusts a repository that lost a file"
        );
        assert!(owner.exists(), "{cleanup}: the base stays listed");
    }
    assert!(empty_output_base(dir, || true, |path| fs::remove_dir_all(path)).expect("emptied"));
    let left: Vec<_> = fs::read_dir(dir)
        .expect("base")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(left, ["lock"], "a later cleanup removes the leftover too");
}

#[test]
fn an_output_base_that_is_gone_counts_as_emptied() {
    let scratch = dx_test_scratch::tempdir("dx-output-base-gone-");
    let gone = scratch.path().join("gone");
    let emptied = empty_output_base(&gone, || true, |_path| Ok(()));
    assert!(emptied.expect("gone"));
}

#[test]
fn a_linked_output_base_and_its_target_stay_as_they_are() {
    let names = |dir: &Path| {
        let mut names: Vec<_> = fs::read_dir(dir)
            .expect("target")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        names.sort();
        names
    };
    for before in [
        LockBefore::Free,
        LockBefore::HeldShared,
        LockBefore::Missing,
    ] {
        let scratch = dx_test_scratch::tempdir("dx-output-base-linked-");
        let target = scratch.path().join("target");
        let link = scratch.path().join("link");
        let lock = target.join("lock");
        fs::create_dir_all(target.join("external")).expect("target");
        fs::write(target.join("DO_NOT_BUILD_HERE"), "/workspace").expect("owner");
        if !matches!(before, LockBefore::Missing) {
            fs::write(&lock, "").expect("lock");
        }
        link_dir(&target, &link).expect("link");
        let kept = names(&target);
        let holder = matches!(before, LockBefore::HeldShared).then(|| hold_shared(&lock));
        let gone = empty_output_base(&link, || true, |path| fs::remove_dir_all(path));
        drop(holder);
        assert!(!gone.expect("left alone") && is_link(&link), "{before:?}");
        assert_eq!(names(&target), kept, "{before:?}");
    }
}
