use core::time::Duration;
use dx_plan::args;
use dx_plan::args::Invocation;
use dx_plan::slots;
use dx_testing::cli;
use std::path::Path;

const SETTLE_LIMIT: Duration = Duration::from_secs(1);

pub(crate) fn parsed(words: &[&str]) -> Invocation {
    args::parse(&cli::strings(words)).expect("parse")
}

pub(crate) fn slot_settles_free(dir: &Path, count: usize) -> bool {
    settles_within(dir, count, SETTLE_LIMIT)
}

/// Whether the slot is taken; a launch told it runs under a slot is checked once, others may still be releasing.
pub(crate) fn slot_busy(dir: &Path, count: usize, under_slot: bool) -> bool {
    let limit = if under_slot {
        Duration::ZERO
    } else {
        SETTLE_LIMIT
    };
    !settles_within(dir, count, limit)
}

fn settles_within(dir: &Path, count: usize, limit: Duration) -> bool {
    (0..count).all(|index| {
        let path = slots::slot_path(dir, index);
        !path.exists() || dx_test_wait::lock_free(&path, limit).is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::time::Duration;
    use dx_plan::slots;
    use std::sync::mpsc;
    use std::thread;

    #[test]
    fn slot_settles_free_waits_for_a_late_release() {
        let scratch = dx_test_scratch::scratch("dx-settle-late-").unwrap();
        let dir = scratch.path().join("slots");
        let held = slots::try_take(&dir, 1, "held")
            .expect("try")
            .expect("free");
        let (sender, settled) = mpsc::channel();
        let waiter = dir.clone();
        let settler = thread::spawn(move || {
            sender
                .send(settles_within(&waiter, 1, Duration::from_secs(30)))
                .unwrap_or_default();
        });
        assert!(settled.try_recv().is_err(), "settled while still held");
        drop(held);
        assert_eq!(settled.recv_timeout(Duration::from_secs(30)), Ok(true));
        settler.join().expect("join");
    }

    #[test]
    fn slot_settles_free_gives_up_on_a_held_slot() {
        let scratch = dx_test_scratch::scratch("dx-settle-held-").unwrap();
        let dir = scratch.path().join("slots");
        let _held = slots::try_take(&dir, 1, "held")
            .expect("try")
            .expect("free");
        assert!(!slot_settles_free(&dir, 1));
    }
}
