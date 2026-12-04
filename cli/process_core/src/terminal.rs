use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use dx_os_sys::job::{JOB_STOPS, SETTLE, SETTLED, spawn_watcher};
use dx_os_sys::process::{SIGCONT, SIGKILL};
use dx_os_sys::{fd, process, tty};
use std::fs::{File, OpenOptions};
use std::io::Read as _;

pub(in crate) use dx_os_sys::signals::allow_background_tty_writes;

static HELD: AtomicBool = AtomicBool::new(false);

const SETTLE_WAIT: Duration = Duration::from_millis(1000);

struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        HELD.store(false, Ordering::SeqCst);
    }
}

pub(in crate) struct TerminalJob {
    _guard: Guard,
    group: i32,
    own: i32,
    report: File,
    tty: File,
}

// LCOV_EXCL_START - reason: needs a controlling terminal in the foreground, issue: 8104
impl TerminalJob {
    fn hand_over(&self, from: i32, to: i32) {
        if tty::foreground_group(&self.tty).is_ok_and(|group| group == from) {
            drop(tty::set_foreground_group(&self.tty, to));
        }
    }

    pub(in crate) const fn pgid(&self) -> i32 {
        self.group
    }

    pub(in crate) fn settle(&self) -> Vec<i32> {
        let mut reported = Vec::new();
        if process::signal(self.group, SETTLE).is_err() {
            return reported;
        }
        loop {
            if !fd::wait_readable(&self.report, SETTLE_WAIT).unwrap_or(false) {
                return reported;
            }
            let mut byte = [SETTLED];
            let read = (&self.report).read(&mut byte);
            match (read, byte) {
                (Ok(1), [SETTLED]) => return reported,
                (Ok(1), [signo]) => reported.push(i32::from(signo)),
                (Ok(_) | Err(_), _) => return reported,
            }
        }
    }

    pub(in crate) fn start() -> Option<Self> {
        if HELD.swap(true, Ordering::SeqCst) {
            return None;
        }
        let guard = Guard;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty")
            .ok()?;
        let own = process::own_group();
        if tty::foreground_group(&file).ok()? != own {
            return None;
        }
        let (read, write) = fd::pipe_nonblocking().ok()?;
        let pid = spawn_watcher(write).ok()?;
        let job = Self {
            _guard: guard,
            group: pid,
            own,
            report: File::from(read),
            tty: file,
        };
        if process::set_group(pid, pid).is_err() && process::group_of(pid).ok() != Some(pid) {
            return None;
        }
        tty::set_foreground_group(&job.tty, pid)
            .ok()
            .map(|()| job)
    }

    pub(in crate) fn take_reported(&self) -> Option<i32> {
        let mut byte = [SETTLED];
        let read = (&self.report).read(&mut byte).ok()?;
        let [signo] = byte;
        (read == 1 && signo != SETTLED).then_some(i32::from(signo))
    }

    pub(in crate) fn tend(&self, child: i32) {
        let Ok(Some(signo)) = process::stopped_by(child) else {
            return;
        };
        if !JOB_STOPS.contains(&signo) {
            return;
        }
        self.hand_over(self.group, self.own);
        drop(process::stop_self());
        self.hand_over(self.own, self.group);
        drop(process::signal(self.group.saturating_neg(), SIGCONT));
    }
}

impl Drop for TerminalJob {
    fn drop(&mut self) {
        self.hand_over(self.group, self.own);
        drop(process::signal(self.group, SIGKILL));
        drop(process::reap(self.group));
    }
}
// LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
