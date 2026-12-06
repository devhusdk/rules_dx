//! C dynamic library of the hello fixture.

#![expect(
    unsafe_code,
    reason = "exports an unmangled C symbol for the native linker fixture"
)]

/// Exported no-op symbol the native linker fixture links against.
#[unsafe(no_mangle)]
pub const extern "C" fn hello_cdylib() {}
