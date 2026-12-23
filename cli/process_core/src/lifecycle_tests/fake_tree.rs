use super::support::STREAM_BUDGET;
#[cfg(unix)]
use crate::lifecycle::backend;
use crate::lifecycle::{
    CleanupBudget, Tree, WITHDRAW_SIGNAL, settle_owned_tree, withdraw_leftover,
};
#[cfg(unix)]
use crate::procs_tests::zombie_child;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
#[cfg(unix)]
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

const FAKE_TREE: Tree = Tree {
    alive: fake_alive,
    send: fake_send,
    kill: fake_kill,
};

static FAKE_ALIVE: AtomicUsize = AtomicUsize::new(0);
static FAKE_SENT: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());

fn fake_alive(_target: i32) -> bool {
    let left = FAKE_ALIVE.load(Ordering::SeqCst);
    FAKE_ALIVE.store(left.saturating_sub(1), Ordering::SeqCst);
    left > 0
}

fn fake_send(target: i32, signo: i32) {
    FAKE_SENT.lock().unwrap().push((target, signo));
}

fn fake_kill(target: i32) {
    fake_send(target, 9);
}

fn fake_tree(alive_checks: usize) -> MutexGuard<'static, ()> {
    let guard = dx_testing::serial();
    FAKE_ALIVE.store(alive_checks, Ordering::SeqCst);
    FAKE_SENT.lock().unwrap().clear();
    guard
}

#[test]
fn a_leftover_tree_is_asked_to_withdraw_only_while_it_runs() {
    let _tree = fake_tree(1);
    assert!(withdraw_leftover(&FAKE_TREE, 7));
    assert!(!withdraw_leftover(&FAKE_TREE, 7));
    assert_eq!(*FAKE_SENT.lock().unwrap(), vec![(7i32, WITHDRAW_SIGNAL)]);
}

#[test]
fn a_tree_that_outlives_the_graceful_wait_is_killed() {
    let _tree = fake_tree(usize::MAX);
    let budget = CleanupBudget {
        graceful: Duration::from_millis(20),
        forced: Duration::ZERO,
        drain: Duration::ZERO,
    };
    settle_owned_tree(&FAKE_TREE, 7, budget);
    assert_eq!(*FAKE_SENT.lock().unwrap(), vec![(7i32, 9i32)]);
}

#[test]
fn a_tree_that_ends_in_the_graceful_wait_is_not_killed() {
    let _tree = fake_tree(0);
    settle_owned_tree(&FAKE_TREE, 7, STREAM_BUDGET);
    assert!(FAKE_SENT.lock().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn a_tree_of_zombies_is_neither_asked_to_withdraw_nor_killed() {
    let _fork = dx_testing::forking();
    let _tree = fake_tree(0);
    let tree = Tree {
        alive: backend::tree_alive,
        ..FAKE_TREE
    };
    let budget = CleanupBudget {
        graceful: Duration::ZERO,
        forced: Duration::ZERO,
        drain: Duration::ZERO,
    };
    let mut child = zombie_child(Command::new(dx_testing::process_probe()).process_group(0));
    let target = child.id().cast_signed().saturating_neg();
    let asked = withdraw_leftover(&tree, target);
    settle_owned_tree(&tree, target, budget);
    drop(child.wait());
    assert!(!asked);
    assert!(FAKE_SENT.lock().unwrap().is_empty());
}
