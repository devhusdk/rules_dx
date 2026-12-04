//! Product core for the packaged Rust Android application.

#![expect(
    unsafe_code,
    reason = "the activity loads unmangled C entry points and reads an asset buffer"
)]

use core::slice;
use core::sync::atomic::{AtomicI32, Ordering};

const ASSET_TEXT: &str = "hello from the packaged asset";

static LIFECYCLE: AtomicI32 = AtomicI32::new(Lifecycle::Created.code());
static TOUCHES: AtomicI32 = AtomicI32::new(0);
static KEYS: AtomicI32 = AtomicI32::new(0);

/// Lifecycle states the activity reports to the product core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
#[non_exhaustive]
pub enum Lifecycle {
    /// Created.
    Created = 0,
    /// Started.
    Started = 1,
    /// Resumed.
    Resumed = 2,
    /// Paused.
    Paused = 3,
    /// Stopped.
    Stopped = 4,
    /// Destroyed.
    Destroyed = 5,
}

impl Lifecycle {
    const fn allows(self, next: Self) -> bool {
        matches!(
            (self, next),
            (
                Self::Created | Self::Stopped,
                Self::Started | Self::Destroyed
            ) | (Self::Started, Self::Resumed | Self::Stopped)
                | (Self::Resumed, Self::Paused)
                | (Self::Paused, Self::Resumed | Self::Stopped)
        )
    }
    const fn code(self) -> i32 {
        match self {
            Self::Created => 0,
            Self::Started => 1,
            Self::Resumed => 2,
            Self::Paused => 3,
            Self::Stopped => 4,
            Self::Destroyed => 5,
        }
    }
    const fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Created),
            1 => Some(Self::Started),
            2 => Some(Self::Resumed),
            3 => Some(Self::Paused),
            4 => Some(Self::Stopped),
            5 => Some(Self::Destroyed),
            _ => None,
        }
    }
}

/// Status reported to the `NativeActivity` entry point after startup.
#[unsafe(no_mangle)]
pub extern "C" fn app_main() -> i32 {
    LIFECYCLE.store(Lifecycle::Created.code(), Ordering::SeqCst);
    TOUCHES.store(0, Ordering::SeqCst);
    KEYS.store(0, Ordering::SeqCst);
    42
}

/// Records a lifecycle change and returns the new state, or -1 when the change is invalid.
#[unsafe(no_mangle)]
pub extern "C" fn app_lifecycle(event: i32) -> i32 {
    let Some(next) = Lifecycle::from_code(event) else {
        return -1;
    };
    let current =
        Lifecycle::from_code(LIFECYCLE.load(Ordering::SeqCst)).unwrap_or(Lifecycle::Created);
    if !current.allows(next) {
        return -1;
    }
    LIFECYCLE.store(next.code(), Ordering::SeqCst);
    next.code()
}

/// Counts one touch event and returns the running total.
#[unsafe(no_mangle)]
pub extern "C" fn app_touch() -> i32 {
    TOUCHES.fetch_add(1, Ordering::SeqCst).wrapping_add(1)
}

/// Counts one key event and returns the running total.
#[unsafe(no_mangle)]
pub extern "C" fn app_key() -> i32 {
    KEYS.fetch_add(1, Ordering::SeqCst).wrapping_add(1)
}

/// Returns 0 when the bytes match the packaged asset and 1 otherwise.
///
/// # Safety
///
/// `data` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn app_asset_check(data: *const u8, len: usize) -> i32 {
    if data.is_null() {
        return 1;
    }
    // SAFETY: the pointer and length describe a live byte buffer, or the pointer is null and checked first.
    let bytes = unsafe { slice::from_raw_parts(data, len) };
    i32::from(bytes.trim_ascii_end() != ASSET_TEXT.as_bytes())
}

/// Asset path the application loads at startup.
#[inline]
#[must_use]
pub const fn asset_name() -> &'static str {
    "message.txt"
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;
    use std::sync::Mutex;

    static SERIAL: Mutex<()> = Mutex::new(());

    #[test]
    fn startup_reports_ready_status() {
        let _guard = SERIAL.lock().unwrap();
        assert_eq!(app_main(), 42i32);
    }

    #[test]
    fn startup_asset_name_matches_packaged_asset() {
        assert_eq!(asset_name(), "message.txt");
    }

    #[test]
    fn lifecycle_follows_the_activity_order() {
        let _guard = SERIAL.lock().unwrap();
        assert_eq!(app_main(), 42i32);
        assert_eq!(app_lifecycle(1), 1i32);
        assert_eq!(app_lifecycle(2), 2i32);
        assert_eq!(app_lifecycle(3), 3i32);
        assert_eq!(app_lifecycle(2), 2i32);
        assert_eq!(app_lifecycle(3), 3i32);
        assert_eq!(app_lifecycle(4), 4i32);
        assert_eq!(app_lifecycle(1), 1i32);
        assert_eq!(app_lifecycle(4), 4i32);
        assert_eq!(app_lifecycle(5), 5i32);
    }

    #[test]
    fn lifecycle_rejects_out_of_order_and_unknown_events() {
        let _guard = SERIAL.lock().unwrap();
        assert_eq!(app_main(), 42i32);
        assert_eq!(app_lifecycle(2), -1i32);
        assert_eq!(app_lifecycle(9), -1i32);
        assert_eq!(app_lifecycle(-1), -1i32);
        assert_eq!(app_lifecycle(1), 1i32);
    }

    #[test]
    fn input_events_are_counted_per_kind() {
        let _guard = SERIAL.lock().unwrap();
        assert_eq!(app_main(), 42i32);
        assert_eq!(app_touch(), 1i32);
        assert_eq!(app_touch(), 2i32);
        assert_eq!(app_key(), 1i32);
        assert_eq!(app_main(), 42i32);
        assert_eq!(app_touch(), 1i32);
    }

    #[test]
    fn asset_check_accepts_only_the_packaged_text() {
        let good = b"hello from the packaged asset\n";
        let bad = b"something else";
        // SAFETY: the pointer and length describe a live byte buffer, or the pointer is null and checked first.
        assert_eq!(unsafe { app_asset_check(good.as_ptr(), good.len()) }, 0i32);
        // SAFETY: the pointer and length describe a live byte buffer, or the pointer is null and checked first.
        assert_eq!(unsafe { app_asset_check(bad.as_ptr(), bad.len()) }, 1i32);
        // SAFETY: the pointer and length describe a live byte buffer, or the pointer is null and checked first.
        assert_eq!(unsafe { app_asset_check(ptr::null(), 0) }, 1i32);
    }
}
