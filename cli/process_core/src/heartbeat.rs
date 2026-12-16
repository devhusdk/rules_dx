#[cfg(test)]
#[path = "heartbeat_tests.rs"]
mod heartbeat_tests;
use core::time::Duration;
use std::io::Write;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Instant;

pub const EVERY: Duration = Duration::from_secs(60);

#[inline]
pub fn while_running<T>(
    label: &str,
    every: Duration,
    out: &mut (dyn Write + Send),
    work: impl FnOnce() -> T,
) -> T {
    let (done, finished) = mpsc::channel::<()>();
    thread::scope(|scope| {
        let _ticker = scope.spawn(move || {
            let started = Instant::now();
            while finished.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
                let seconds = started.elapsed().as_secs();
                if writeln!(
                    out,
                    "dx: {label}: still running, {}m{:02}s",
                    seconds / 60,
                    seconds % 60
                )
                .and_then(|()| out.flush())
                .is_err()
                {
                    return;
                }
            }
        });
        let result = work();
        drop(done);
        result
    })
}
