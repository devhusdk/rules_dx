#[cfg(unix)]
use super::*;
use crate::fs::{make_writable, space};
#[cfg(target_os = "linux")]
use core::mem;
#[cfg(unix)]
use core::time::Duration;
#[cfg(unix)]
use rustix::io;
#[cfg(unix)]
use rustix::io::FdFlags;
use std::fs;
#[cfg(unix)]
use std::fs::File;
#[cfg(target_os = "linux")]
use std::io::Error;
#[cfg(unix)]
use std::io::ErrorKind;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

#[cfg(unix)]
#[test]
fn an_errno_guard_restores_errno() {
    errno::set(9);
    {
        let _guard = errno::Guard::save();
        errno::set(4);
        assert_eq!(errno::get(), 4i32);
    }
    assert_eq!(errno::get(), 9i32);
}

#[cfg(unix)]
#[test]
fn a_nonblocking_pipe_carries_bytes_and_never_blocks() {
    use std::io::{ErrorKind, Read as _, Write as _};
    let (read_end, write_end) = fd::pipe_nonblocking().expect("pipe");
    let (mut reader, mut writer) = (File::from(read_end), File::from(write_end));
    let mut byte = [0u8; 1];
    assert_eq!(
        reader.read(&mut byte).expect_err("empty").kind(),
        ErrorKind::WouldBlock
    );
    assert!(!fd::wait_readable(&reader, Duration::ZERO).expect("poll"));
    writer.write_all(&[7]).expect("write");
    assert!(fd::wait_readable(&reader, Duration::from_secs(1)).expect("poll"));
    assert_eq!(reader.read(&mut byte).expect("read"), 1);
    assert_eq!(byte, [7]);
}

#[cfg(unix)]
#[test]
fn a_poll_timeout_past_a_timespec_is_refused() {
    let (read, _write) = fd::pipe_nonblocking().expect("pipe");
    let error = fd::wait_readable(&read, Duration::MAX).expect_err("too long");
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
    assert!(error.to_string().contains("timespec"), "{error}");
}

#[cfg(unix)]
#[test]
fn set_inheritable_clears_close_on_exec() {
    let (read, _write) = fd::pipe_nonblocking().expect("pipe");
    fd::set_inheritable(&read).expect("fcntl");
    assert!(
        !io::fcntl_getfd(&read)
            .expect("fcntl")
            .contains(FdFlags::CLOEXEC)
    );
}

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

fn link(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    };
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
    link(&outside, &tree.join("link")).expect("link");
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
#[test]
fn a_file_is_not_a_terminal() {
    let file = File::open("/dev/null").expect("open");
    drop(tty::columns(&file).expect_err("not a terminal"));
    drop(tty::foreground_group(&file).expect_err("not a terminal"));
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
