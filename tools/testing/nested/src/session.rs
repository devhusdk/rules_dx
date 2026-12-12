use crate::config::Config;
use crate::server::Server;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::Once;
use std::sync::PoisonError;
use std::sync::TryLockError;

pub(crate) static SERVER: Mutex<Option<Server>> = Mutex::new(None);

pub(crate) static RELEASE: Once = Once::new();

pub(crate) static HOME: Mutex<Option<PathBuf>> = Mutex::new(None);

pub(crate) static CONFIG: Mutex<Option<Config>> = Mutex::new(None);

pub(crate) fn release_at_exit() {
    unsafe extern "C" {
        fn atexit(callback: extern "C" fn()) -> i32;
    }
    // SAFETY: release_hook is a plain extern "C" fn with static lifetime.
    unsafe {
        let _status = atexit(release_hook);
    }
}

extern "C" fn release_hook() {
    release();
}

#[inline]
pub fn release() {
    let taken = match SERVER.try_lock() {
        Ok(mut guard) => guard.take(),
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner().take(),
        Err(TryLockError::WouldBlock) => None,
    };
    drop(taken);
}

#[inline]
pub fn configure(config: Config) {
    *CONFIG.lock().unwrap_or_else(PoisonError::into_inner) = Some(config);
}
