//! C dynamic library of the hello fixture.

/// Exported no-op symbol the native linker fixture links against.
#[unsafe(no_mangle)]
pub const extern "C" fn hello_cdylib() {}
