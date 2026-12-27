use core::fmt::Debug;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;
use std::thread;

pub fn for_each_parallel<T: Sync>(items: &[T], check: impl Fn(&T) + Sync) {
    let check = &check;
    thread::scope(|scope| {
        let tasks: Vec<_> = items
            .iter()
            .map(|item| scope.spawn(move || check(item)))
            .collect();
        let failed = tasks
            .into_iter()
            .map(|task| task.join().is_err())
            .filter(|failed| *failed)
            .count();
        assert_eq!(failed, 0, "{failed} parallel case(s) panicked");
    });
}

static FORK_CHANGED: Condvar = Condvar::new();

static FORK_STATE: Mutex<ForkState> = Mutex::new(ForkState::IDLE);

#[derive(Clone, Copy, Debug)]
enum ForkSide {
    Exclusive,
    Forking,
    Holding,
}

#[derive(Debug)]
#[must_use = "the guard protects the test only while it is held"]
pub struct ForkGuard(ForkSide);

struct ForkState {
    exclusive: bool,
    forking: usize,
    holding: usize,
    waiting_exclusive: usize,
    waiting_forking: usize,
    waiting_holding: usize,
}

impl ForkState {
    const IDLE: Self = Self {
        exclusive: false,
        forking: 0,
        holding: 0,
        waiting_exclusive: 0,
        waiting_forking: 0,
        waiting_holding: 0,
    };

    const fn active(&self) -> bool {
        self.forking > 0 || self.holding > 0 || self.exclusive
    }

    fn admits(&self, side: ForkSide) -> bool {
        let (compatible, others_waiting) = match side {
            ForkSide::Forking => (
                self.holding == 0 && !self.exclusive,
                self.waiting_holding + self.waiting_exclusive,
            ),
            ForkSide::Holding => (
                self.forking == 0 && !self.exclusive,
                self.waiting_forking + self.waiting_exclusive,
            ),
            ForkSide::Exclusive => return !self.active(),
        };
        let idle = !self.active() && self.waiting_exclusive == 0;
        compatible && (idle || others_waiting == 0)
    }

    const fn enter(&mut self, side: ForkSide) {
        match side {
            ForkSide::Forking => self.forking += 1,
            ForkSide::Holding => self.holding += 1,
            ForkSide::Exclusive => self.exclusive = true,
        }
    }

    const fn leave(&mut self, side: ForkSide) {
        match side {
            ForkSide::Forking => self.forking = self.forking.saturating_sub(1),
            ForkSide::Holding => self.holding = self.holding.saturating_sub(1),
            ForkSide::Exclusive => self.exclusive = false,
        }
    }

    const fn waiting(&mut self, side: ForkSide) -> &mut usize {
        match side {
            ForkSide::Forking => &mut self.waiting_forking,
            ForkSide::Holding => &mut self.waiting_holding,
            ForkSide::Exclusive => &mut self.waiting_exclusive,
        }
    }
}

impl ForkGuard {
    fn take(side: ForkSide) -> Self {
        let mut state = fork_state();
        *state.waiting(side) += 1;
        while !state.admits(side) {
            state = FORK_CHANGED
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        let waiting = state.waiting(side);
        *waiting = waiting.saturating_sub(1);
        state.enter(side);
        drop(state);
        FORK_CHANGED.notify_all();
        Self(side)
    }
}

impl Drop for ForkGuard {
    #[inline]
    fn drop(&mut self) {
        fork_state().leave(self.0);
        FORK_CHANGED.notify_all();
    }
}

#[inline]
pub fn serial() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn fork_state() -> MutexGuard<'static, ForkState> {
    FORK_STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

#[inline]
pub fn forking() -> ForkGuard {
    ForkGuard::take(ForkSide::Forking)
}

#[inline]
pub fn holding() -> ForkGuard {
    ForkGuard::take(ForkSide::Holding)
}

#[inline]
pub fn spawning() -> ForkGuard {
    ForkGuard::take(ForkSide::Exclusive)
}

#[cfg(test)]
mod tests {
    use super::{ForkSide, ForkState, fork_state, forking, holding};
    use std::sync::mpsc;
    use std::thread;

    #[test]
    fn holding_waits_for_a_forking_test_to_finish() {
        let forking = forking();
        let (sender, receiver) = mpsc::channel();
        let holder = thread::spawn(move || {
            let _holding = holding();
            sender.send(()).expect("report the hold");
        });
        while fork_state().waiting_holding == 0 {
            thread::yield_now();
        }
        assert!(
            receiver.try_recv().is_err(),
            "a holding test ran during a spawn"
        );
        drop(forking);
        receiver
            .recv_timeout(dx_test_wait::time_left())
            .expect("holding runs once the spawn ends");
        holder.join().expect("holder thread");
    }

    #[test]
    fn a_waiting_fork_side_keeps_new_peers_of_the_running_side_out() {
        let mut state = ForkState::IDLE;
        state.enter(ForkSide::Forking);
        state.waiting_holding = 1;
        assert!(!state.admits(ForkSide::Forking), "holding must not starve");
        state.leave(ForkSide::Forking);
        assert!(state.admits(ForkSide::Holding));
        assert!(
            state.admits(ForkSide::Forking),
            "an idle guard admits anyone"
        );
        state.waiting_exclusive = 1;
        assert!(
            !state.admits(ForkSide::Forking),
            "idle goes to exclusive first"
        );
        assert!(!state.admits(ForkSide::Holding));
        assert!(state.admits(ForkSide::Exclusive));
    }

    #[test]
    fn fork_sides_share_only_with_their_own_kind() {
        let mut state = ForkState::IDLE;
        assert!(state.admits(ForkSide::Forking));
        state.enter(ForkSide::Forking);
        assert!(state.admits(ForkSide::Forking));
        assert!(!state.admits(ForkSide::Holding));
        assert!(!state.admits(ForkSide::Exclusive));
        state.leave(ForkSide::Forking);
        state.enter(ForkSide::Holding);
        assert!(state.admits(ForkSide::Holding));
        assert!(!state.admits(ForkSide::Forking));
        state.leave(ForkSide::Holding);
        state.enter(ForkSide::Exclusive);
        for side in [ForkSide::Forking, ForkSide::Holding, ForkSide::Exclusive] {
            assert!(!state.admits(side));
        }
        state.leave(ForkSide::Exclusive);
        assert!(!state.active());
    }
}
