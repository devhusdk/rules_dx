//! Exports a C greeting for the native linker conformance fixture.

#![expect(
    unsafe_code,
    reason = "exports an unmangled C symbol for the native linker fixture"
)]

use core::ffi::c_char;

/// Returns a static NUL-terminated greeting.
#[unsafe(no_mangle)]
pub const extern "C" fn greet() -> *const c_char {
    c"hello world".as_ptr()
}
