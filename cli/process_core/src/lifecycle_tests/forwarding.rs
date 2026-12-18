#[cfg(unix)]
use super::support::{STREAM_BUDGET, Sink, streamed};
#[cfg(unix)]
use crate::lifecycle::{FORWARD_SLOTS, StreamGroup, StreamOutcome, backend, run_streamed};
use crate::lifecycle::{Forwarding, Slot, escalates, forward_from, stop_when_due};
#[cfg(unix)]
use core::sync::atomic::AtomicUsize;
use core::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use core::time::Duration;
#[cfg(unix)]
use dx_testing::wait_armed;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
#[cfg(unix)]
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::SystemTime;

#[cfg(unix)]
struct Probe(Child);

#[cfg(unix)]
impl Drop for Probe {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

#[cfg(unix)]
fn counting_probe(scratch: &Path) -> (Probe, PathBuf) {
    let log = scratch.join("owned.sigint");
    let mut command = Command::new(dx_testing::process_probe());
    let _: &mut Command = command
        .arg(format!("--count-sigint={}", log.display()))
        .arg("--sleep-ms=30000")
        .process_group(0);
    let child = Probe(command.spawn().expect("probe starts"));
    wait_armed(&log);
    (child, log)
}

#[cfg(unix)]
fn sigints(log: &Path, expected: usize) -> usize {
    let count = || fs::read(log).map_or(0, |bytes| bytes.len());
    dx_test_wait::watch_until(
        log,
        "the probe counting SIGINT",
        Duration::from_secs(5),
        || count() >= expected,
    )
    .unwrap();
    count()
}

#[cfg(unix)]
fn assert_survived(probe: &mut Probe) {
    assert_eq!(
        probe.0.try_wait().expect("probe status"),
        None,
        "the probe died from a forwarded SIGINT"
    );
}

#[cfg(unix)]
#[test]
fn owned_child_gets_every_forwarded_sigint() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-forward-owned");
    let (mut child, log) = counting_probe(scratch.path());
    let target = -child.0.id().cast_signed();
    backend::send(target, 2);
    assert_eq!(sigints(&log, 1), 1);
    backend::send(target, 2);
    assert_eq!(sigints(&log, 2), 2);
    assert_survived(&mut child);
}

#[cfg(unix)]
#[test]
fn a_stop_reaches_only_the_runs_still_registered() {
    static TABLE: [Slot; FORWARD_SLOTS] = [const { Slot::new() }; FORWARD_SLOTS];
    static SENT: Mutex<Vec<i32>> = Mutex::new(Vec::new());
    fn ignore(_: i32) {}
    fn send(target: i32, signo: i32) {
        SENT.lock().unwrap().push(target);
        backend::send(target, signo);
    }
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-forward-table");
    let (mut first_probe, first_log) = counting_probe(scratch.path());
    let other = dx_test_scratch::tempdir("dx-forward-table-b");
    let (second_probe, _) = counting_probe(other.path());
    let first = Forwarding::register_in(&TABLE, -first_probe.0.id().cast_signed());
    let mut second = Forwarding::register_in(&TABLE, -second_probe.0.id().cast_signed());
    second.clear();
    forward_from(&TABLE, 2, ignore, send);
    assert_eq!(*SENT.lock().unwrap(), [-first_probe.0.id().cast_signed()]);
    assert_eq!(sigints(&first_log, 1), 1);
    assert!(first.claimed());
    assert!(!second.claimed());
    assert_survived(&mut first_probe);
}

#[test]
fn a_stop_is_recorded_and_sent_to_each_registered_run() {
    static TABLE: [Slot; 2] = [const { Slot::new() }; 2];
    static RECORDED: AtomicI32 = AtomicI32::new(0);
    static SENT: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());
    fn record(signo: i32) {
        RECORDED.store(signo, Ordering::SeqCst);
    }
    fn send(target: i32, signo: i32) {
        SENT.lock().unwrap().push((target, signo));
    }
    let registered = Forwarding::register_in(&TABLE, 4242);
    forward_from(&TABLE, 2, record, send);
    assert_eq!(RECORDED.load(Ordering::SeqCst), 2i32);
    assert_eq!(*SENT.lock().unwrap(), vec![(4242i32, 2i32)]);
    assert!(registered.claimed());
}

#[test]
fn a_full_forwarding_table_registers_without_a_slot() {
    static TABLE: [Slot; 1] = [Slot::new()];
    let first = Forwarding::register_in(&TABLE, 4242);
    let second = Forwarding::register_in(&TABLE, 4243);
    assert!(second.slot.is_none());
    assert!(!second.claimed());
    drop(first);
    assert_eq!(TABLE[0].target.load(Ordering::SeqCst), 0i32);
}

#[cfg(unix)]
#[test]
fn a_stop_seen_after_registering_sends_one_sigint() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-forward-once");
    let log = scratch.path().join("owned.sigint");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        vec![
            dx_testing::process_probe().into(),
            format!("--count-sigint={}", log.display()).into(),
            "--sleep-ms=30000".into(),
        ],
        &sink,
        StreamGroup::Owned,
    );
    let calls = AtomicUsize::new(0);
    let stop = || {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            return None;
        }
        dx_test_wait::path_appears(&log, Duration::from_secs(10)).unwrap();
        Some(2i32)
    };
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &stop).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 2i32 }
    );
    assert_eq!(sigints(&log, 1), 1);
}

#[test]
fn a_new_slot_is_free_and_unclaimed() {
    let slot = Slot::new();
    assert_eq!(slot.target.load(Ordering::SeqCst), 0i32);
    assert!(!slot.claimed.load(Ordering::SeqCst));
}

#[test]
fn a_zero_target_takes_no_slot() {
    static TABLE: [Slot; 1] = [Slot::new()];
    let forwarding = Forwarding::register_in(&TABLE, 0);
    assert!(forwarding.slot.is_none());
    assert!(!forwarding.claimed());
    assert_eq!(TABLE[0].target.load(Ordering::SeqCst), 0i32);
}

#[cfg(unix)]
#[test]
fn a_zero_target_is_never_signaled() {
    backend::send(0, 2);
    assert!(!backend::tree_alive(0));
}

#[test]
fn a_deadline_marks_itself_then_announces_and_stops_with_sigint() {
    static REACHED: AtomicBool = AtomicBool::new(false);
    static STEPS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    fn announce() {
        let reached = REACHED.load(Ordering::SeqCst);
        STEPS
            .lock()
            .unwrap()
            .push(format!("announce reached={reached}"));
    }
    fn stop(signo: i32) {
        STEPS.lock().unwrap().push(format!("stop {signo}"));
    }
    fn sleep(wait: Duration) {
        let reached = REACHED.load(Ordering::SeqCst);
        let bounded = !wait.is_zero() && wait <= Duration::from_secs(3600);
        STEPS
            .lock()
            .unwrap()
            .push(format!("sleep bounded={bounded} reached={reached}"));
    }
    stop_when_due(
        SystemTime::now() + Duration::from_secs(3600),
        &REACHED,
        sleep,
        announce,
        stop,
    );
    stop_when_due(SystemTime::UNIX_EPOCH, &REACHED, sleep, announce, stop);
    assert_eq!(
        *STEPS.lock().unwrap(),
        [
            "sleep bounded=true reached=false",
            "announce reached=true",
            "stop 2",
            "announce reached=true",
            "stop 2"
        ]
    );
}

#[test]
fn only_owned_runs_escalate_before_a_deadline() {
    assert!(escalates(true));
    assert!(!escalates(false));
}
