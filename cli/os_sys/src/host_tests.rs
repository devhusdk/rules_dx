use super::*;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use core::time::Duration;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::env;
use std::fs;
use std::fs::File;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::fs::TryLockError;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::path::Path;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process::Command;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process::Stdio;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::thread;

#[cfg(any(target_os = "linux", target_os = "macos"))]
const WAIT: Duration = Duration::from_secs(30);
#[cfg(any(target_os = "linux", target_os = "macos"))]
const WATCH_DIR: &str = "DX_OS_SYS_WATCH_DIR";
#[cfg(any(target_os = "linux", target_os = "macos"))]
const WATCH_CHILD: &str = "DX_OS_SYS_WATCH_CHILD";
#[cfg(any(target_os = "linux", target_os = "macos"))]
const WATCH_MAIN: &str = "host::host_tests::watched_parent_main";

#[test]
fn a_missing_lock_is_unknown_and_a_free_lock_is_idle() {
    let dir = dx_test_scratch::scratch("dx-os-sys-idle-").expect("scratch");
    let lock = dir.path().join("lock");
    assert_eq!(server_idle(&lock), None);
    assert_eq!(server_idle(dir.path()), None);
    fs::write(&lock, "").expect("lock");
    assert_eq!(server_idle(&lock), Some(true));
    assert_eq!(server_idle(&lock), Some(true));
}

#[cfg(windows)]
#[test]
fn a_lock_held_through_another_handle_is_busy() {
    let dir = dx_test_scratch::scratch("dx-os-sys-busy-").expect("scratch");
    let lock = dir.path().join("lock");
    std::fs::write(&lock, "").expect("lock");
    let held = std::fs::File::open(&lock).expect("open");
    held.try_lock().expect("exclusive");
    assert_eq!(server_idle(&lock), Some(false));
    held.unlock().expect("unlock");
    held.try_lock_shared().expect("shared");
    assert_eq!(server_idle(&lock), Some(false));
    held.unlock().expect("unlock");
    assert_eq!(server_idle(&lock), Some(true));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn watched_parent_main() {
    if let Some(dir) = env::var_os(WATCH_DIR) {
        watched_main(Path::new(&dir));
    }
}

// LCOV_EXCL_START - reason: runs only as the parent or child of the watch test, issue: 8104
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn watched_main(dir: &Path) -> ! {
    if env::var_os(WATCH_CHILD).is_some() {
        let alive = File::create(dir.join("alive.lock")).expect("alive");
        alive.lock().expect("hold alive");
        fs::write(dir.join("ready"), "").expect("ready");
        park_forever();
    }
    let mut command = Command::new(env::current_exe().expect("exe"));
    let _unused1 = command
        .args(["--exact", WATCH_MAIN])
        .env(WATCH_DIR, dir)
        .env(WATCH_CHILD, "1")
        .stdin(Stdio::null());
    watch_parent(&mut command);
    let mut child = command.spawn().expect("spawn the watched child");
    drop(child.wait());
    park_forever();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn park_forever() -> ! {
    loop {
        thread::park();
    }
}
// LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_watched_child_stops_when_its_parent_dies() {
    let dir = dx_test_scratch::scratch("dx-os-sys-watch-").expect("scratch");
    let mut parent = Command::new(env::current_exe().expect("exe"))
        .args(["--exact", WATCH_MAIN])
        .env(WATCH_DIR, dir.path())
        .stdin(Stdio::null())
        .spawn()
        .expect("spawn the parent");
    dx_test_wait::path_appears(&dir.path().join("ready"), WAIT).expect("the child starts");
    let alive = dir.path().join("alive.lock");
    let probe = File::open(&alive).expect("open alive");
    let held = probe.try_lock();
    parent.kill().expect("kill the parent");
    let _unused2 = parent.wait().expect("reap the parent");
    assert!(
        matches!(held, Err(TryLockError::WouldBlock)),
        "the child runs while its parent lives"
    );
    dx_test_wait::lock_free(&alive, WAIT).expect("the child stops with its parent");
}
