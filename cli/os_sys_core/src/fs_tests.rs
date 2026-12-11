use crate::fs::{make_writable, space, symlink_dir, symlink_file};
#[cfg(unix)]
use crate::process;
#[cfg(target_os = "linux")]
use core::mem;
use std::fs;
#[cfg(target_os = "linux")]
use std::fs::File;
#[cfg(target_os = "linux")]
use std::io::Error;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

#[test]
fn the_space_of_the_temp_dir_is_known() {
    let dir = dx_test_scratch::scratch("dx-os-sys-space-").expect("scratch");
    let space = space(dir.path()).expect("statvfs");
    assert!(space.total > 0);
    assert!(space.free <= space.total);
}

#[test]
fn the_space_of_a_missing_dir_is_an_error() {
    let dir = dx_test_scratch::scratch("dx-os-sys-missing-").expect("scratch");
    drop(space(&dir.path().join("no/such/dx/dir")).expect_err("missing dir"));
}

#[test]
fn symlink_file_links_to_the_file() {
    let scratch = dx_test_scratch::scratch("dx-symlink-file-").expect("scratch");
    let target = scratch.path().join("target.txt");
    let link = scratch.path().join("link.txt");
    fs::write(&target, "body").expect("target");
    symlink_file(&target, &link).expect("link");
    assert!(
        fs::symlink_metadata(&link)
            .expect("link")
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_link(&link).expect("read link"), target);
    assert_eq!(
        fs::read_to_string(&link).expect("read through link"),
        "body"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn symlink_dir_links_to_the_directory() {
    let scratch = dx_test_scratch::scratch("dx-symlink-dir-").expect("scratch");
    let target = scratch.path().join("target");
    let link = scratch.path().join("link");
    fs::create_dir_all(&target).expect("target");
    fs::write(target.join("inner.txt"), "body").expect("inner");
    symlink_dir(&target, &link).expect("link");
    assert!(
        fs::symlink_metadata(&link)
            .expect("link")
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_link(&link).expect("read link"), target);
    assert_eq!(
        fs::read_to_string(link.join("inner.txt")).expect("read through link"),
        "body"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn make_writable_clears_read_only_entries_but_not_through_links() {
    let scratch = dx_test_scratch::scratch("dx-writable-tree-").expect("scratch");
    let tree = scratch.path().join("tree");
    let outside = scratch.path().join("outside.txt");
    fs::create_dir_all(&tree).expect("tree");
    let read_only = |path: &Path| fs::metadata(path).expect("entry").permissions().readonly();
    let set_read_only = |path: &Path| {
        fs::write(path, "x").expect("file");
        let mut permissions = fs::metadata(path).expect("file").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).expect("read-only");
    };
    set_read_only(&tree.join("f"));
    set_read_only(&outside);
    symlink_file(&outside, &tree.join("link")).expect("link");
    make_writable(&tree);
    assert!(!read_only(&tree.join("f")));
    assert!(read_only(&outside), "a link target keeps its mode");
    make_writable(&outside);
    fs::remove_dir_all(&tree).expect("remove");
    scratch.close().expect("cleanup");
}

#[test]
fn make_writable_ignores_a_missing_path() {
    let scratch = dx_test_scratch::scratch("dx-writable-missing-").expect("scratch");
    make_writable(&scratch.path().join("absent"));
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
    let dir = dx_test_scratch::scratch("dx-os-sys-owned-").expect("scratch");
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
    let dir = dx_test_scratch::scratch("dx-os-sys-lock-").expect("scratch");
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
