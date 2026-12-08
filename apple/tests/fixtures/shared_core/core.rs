//! Exports the shared task core to Swift through a C ABI.

#![expect(
    unsafe_code,
    reason = "exports an unmangled C symbol for the native linker fixture"
)]

use core::ffi::{CStr, c_char};

use shared_tasks::{Board, reply};

/// # Safety
/// `board` must be null or point to a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn shared_core_open(board: *const c_char) -> i32 {
    if board.is_null() {
        return -1;
    }
    // SAFETY: the caller passes a non-null NUL-terminated string.
    let Ok(text) = unsafe { CStr::from_ptr(board) }.to_str() else {
        return -1;
    };
    let Ok(mut loaded) = Board::load(text) else {
        return -1;
    };
    if !reply(&mut loaded, "add check").starts_with("ok:") {
        return -1;
    }
    i32::try_from(loaded.tasks().len()).unwrap_or(-1)
}
