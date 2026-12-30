use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use core::time::Duration;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use ureq::http::StatusCode;

use crate::rewrites::authority;
use crate::{Error, Failure, Settings};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Refusal {
    pub(crate) after: Option<Duration>,
    pub(crate) status: StatusCode,
}

#[derive(Debug, Default)]
pub(crate) struct Throttles(Mutex<BTreeMap<String, Arc<Host>>>);

impl Throttles {
    fn host(&self, url: &str) -> Arc<Host> {
        let mut hosts = locked(&self.0);
        Arc::clone(hosts.entry(authority(url).to_owned()).or_default())
    }

    pub(crate) fn pass<T>(
        &self,
        url: &str,
        settings: &Settings,
        mut attempt: impl FnMut() -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let host = self.host(url);
        let mut turn = None;
        let mut tries = 0;
        loop {
            if turn.is_none() && locked(&host.limit).refused() {
                turn = Some(locked(&host.turn));
            }
            if turn.is_some() {
                host.wait(url)?;
            }
            let outcome = attempt();
            match outcome {
                Err(Failure::Throttled(error, refusal)) => {
                    locked(&host.limit).refuse(turn.is_some(), Instant::now(), refusal, settings);
                    if turn.is_some() && refusal.status != StatusCode::TOO_MANY_REQUESTS {
                        tries += 1;
                        if tries >= settings.attempts {
                            return Err(Failure::Final(error));
                        }
                    }
                }
                Ok(_) | Err(Failure::Final(_)) => {
                    if turn.is_some() {
                        locked(&host.limit).answer();
                    }
                    return outcome;
                }
                Err(Failure::Transient(_)) => return outcome,
            }
        }
    }
}

#[derive(Debug, Default)]
struct Host {
    limit: Mutex<Limit>,
    turn: Mutex<()>,
}

impl Host {
    fn wait(&self, url: &str) -> Result<(), Failure> {
        loop {
            let left = locked(&self.limit).left(Instant::now()).map_err(|status| {
                Failure::Final(Error::Status {
                    url: url.to_owned(),
                    code: status.as_u16(),
                })
            })?;
            if left.is_zero() {
                return Ok(());
            }
            thread::sleep(left);
        }
    }
}

#[derive(Debug, Default)]
struct Limit {
    backoff: Option<Duration>,
    given_up: Option<StatusCode>,
    opens: Option<Instant>,
    waited: Duration,
}

impl Limit {
    const fn answer(&mut self) {
        self.backoff = None;
        self.waited = Duration::ZERO;
    }

    fn left(&self, now: Instant) -> Result<Duration, StatusCode> {
        self.given_up.map_or_else(
            || {
                Ok(self
                    .opens
                    .map_or(Duration::ZERO, |opens| opens.saturating_duration_since(now)))
            },
            Err,
        )
    }

    fn refuse(&mut self, in_turn: bool, now: Instant, refusal: Refusal, settings: &Settings) {
        let mut pause = refusal.after.unwrap_or_default();
        if in_turn || self.backoff.is_none() {
            let backoff = self.backoff.map_or(settings.first_backoff, |last| {
                last.saturating_mul(2).min(settings.max_backoff)
            });
            self.backoff = Some(backoff);
            pause = pause.max(backoff);
        }
        let already = self
            .opens
            .map_or(Duration::ZERO, |opens| opens.saturating_duration_since(now));
        self.waited = self.waited.saturating_add(pause.saturating_sub(already));
        match now.checked_add(pause) {
            Some(opens) if self.waited <= settings.idle_timeout => {
                self.opens = self.opens.max(Some(opens));
            }
            _ => self.given_up = Some(refusal.status),
        }
    }

    const fn refused(&self) -> bool {
        self.opens.is_some() || self.given_up.is_some()
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "throttle_tests.rs"]
mod tests;
