use super::*;
use std::fs::OpenOptions;
use std::path::Path;

fn open_lock_file(path: &Path) -> File {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .expect("open lock file")
}

#[test]
fn lock_exclusive_acquires_uncontended() {
    let _holding = dx_testing::holding();
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-lock-");
    let path = scratch.path().join(".commit.lock");
    let file = open_lock_file(&path);
    lock_exclusive(&file, Duration::from_secs(10)).expect("acquire");
    drop(file);
    let next = open_lock_file(&path);
    lock_exclusive(&next, Duration::from_secs(10)).expect("reacquire after release");
    drop(next);
    scratch.close().expect("cleanup");
}

#[test]
fn lock_exclusive_times_out_while_held() {
    let _holding = dx_testing::holding();
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-lock-busy-");
    let path = scratch.path().join(".commit.lock");
    let held = open_lock_file(&path);
    lock_exclusive(&held, Duration::from_secs(10)).expect("hold lock");
    let waiter = open_lock_file(&path);
    assert!(matches!(
        lock_exclusive(&waiter, Duration::ZERO),
        Err(fs::TryLockError::WouldBlock)
    ));
    drop(held);
    drop(waiter);
    scratch.close().expect("cleanup");
}

#[test]
fn lock_exclusive_waits_then_acquires() {
    let _holding = dx_testing::holding();
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-lock-wait-");
    let path = scratch.path().join(".commit.lock");
    let held = open_lock_file(&path);
    lock_exclusive(&held, Duration::from_secs(10)).expect("hold lock");
    let waiter_path = path;
    let (blocked, waiting) = mpsc::channel();
    let waiter = thread::spawn(move || {
        let file = open_lock_file(&waiter_path);
        let mut waits: u32 = 0;
        lock_exclusive_waiting(&file, dx_test_wait::time_left(), &mut || {
            waits += 1;
            blocked.send(()).expect("the test is listening");
        })
        .expect("waiter acquires");
        waits
    });
    waiting
        .recv_timeout(dx_test_wait::time_left())
        .expect("waiter blocks on the held lock");
    drop(held);
    assert!(waiter.join().expect("waiter thread") >= 1);
    scratch.close().expect("cleanup");
}
