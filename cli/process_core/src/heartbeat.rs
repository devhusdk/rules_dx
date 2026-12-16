#[cfg(test)]
#[path = "heartbeat_tests.rs"]
mod heartbeat_tests;
use core::time::Duration;
use std::io::Write;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Instant;

pub const EVERY: Duration = Duration::from_secs(60);

pub trait Ticks: Send {
    fn next(&mut self, finished: &Receiver<()>) -> Option<Duration>;
}

#[derive(Debug, Clone, Copy)]
pub struct Every {
    every: Duration,
    started: Instant,
}

impl Ticks for Every {
    #[inline]
    fn next(&mut self, finished: &Receiver<()>) -> Option<Duration> {
        (finished.recv_timeout(self.every) == Err(RecvTimeoutError::Timeout))
            .then(|| self.started.elapsed())
    }
}

#[must_use]
#[inline]
pub fn ticks(quiet: bool, every: Duration) -> Option<Every> {
    (!quiet).then(|| Every {
        every,
        started: Instant::now(),
    })
}

#[inline]
pub fn while_running<T>(
    label: &str,
    ticks: Option<impl Ticks>,
    out: &mut (dyn Write + Send),
    work: impl FnOnce() -> T,
) -> T {
    let Some(mut ticks) = ticks else {
        return work();
    };
    let (done, finished) = mpsc::channel::<()>();
    thread::scope(|scope| {
        let _ticker = scope.spawn(move || {
            while let Some(elapsed) = ticks.next(&finished) {
                let seconds = elapsed.as_secs();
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
