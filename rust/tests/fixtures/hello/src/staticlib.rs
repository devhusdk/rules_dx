//! Static library of the hello fixture.

#![expect(
    unsafe_code,
    reason = "exports an unmangled C symbol for the native linker fixture"
)]

/// Exported C symbol for the native linker fixture.
#[unsafe(no_mangle)]
pub const extern "C" fn hello_staticlib() {}
