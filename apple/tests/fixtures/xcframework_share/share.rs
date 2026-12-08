//! Exports the share C ABI for the native linker fixture.

#![expect(
    unsafe_code,
    reason = "exports an unmangled C symbol for the native linker fixture"
)]

use core::ffi::{CStr, c_char};

/// # Safety
/// `raw` must be null or point to a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn share_total(raw: *const c_char) -> i64 {
    if raw.is_null() {
        return -1;
    }
    // SAFETY: the caller passes a non-null NUL-terminated string.
    let Ok(text) = unsafe { CStr::from_ptr(raw) }.to_str() else {
        return -1;
    };
    let mut total: i64 = 0;
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let Some((_, amount)) = line.rsplit_once(' ') else {
            return -1;
        };
        let Ok(cents) = amount.parse::<i64>() else {
            return -1;
        };
        let Some(sum) = total.checked_add(cents) else {
            return -1;
        };
        total = sum;
    }
    total
}

/// Exported C symbol naming the SDK the fixture was built for.
#[unsafe(no_mangle)]
pub const extern "C" fn share_platform() -> *const c_char {
    if cfg!(all(
        target_os = "ios",
        any(target_abi = "sim", target_arch = "x86_64")
    )) {
        c"iphonesimulator".as_ptr()
    } else if cfg!(target_os = "ios") {
        c"iphoneos".as_ptr()
    } else {
        c"other".as_ptr()
    }
}
