//! The crate.
#![deny(clippy::indexing_slicing, clippy::panic, clippy::string_slice)]
#![cfg_attr(
    all(test, unix),
    expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )
)]

extern crate alloc;

/// The `console` module.
pub mod console;
/// The `errno` module.
#[cfg(unix)]
pub mod errno;
/// The `exit` module.
pub mod exit;
/// The `fd` module.
#[cfg(unix)]
pub mod fd;
/// The `fs` module.
#[cfg(any(unix, windows))]
pub mod fs;
/// The `host` module.
#[cfg(any(unix, windows))]
pub mod host;
/// The `job` module.
#[cfg(unix)]
pub mod job;
/// The `job_object` module.
#[cfg(windows)]
pub mod job_object;
/// The `macos` module.
#[cfg(target_os = "macos")]
pub mod macos;
/// The `nt` module.
#[cfg(windows)]
pub mod nt;
/// The `process` module.
#[cfg(unix)]
pub mod process;
/// The `signals` module.
#[cfg(unix)]
pub mod signals;
/// The `spawn` module.
#[cfg(unix)]
pub mod spawn;
/// The `tty` module.
#[cfg(unix)]
pub mod tty;
/// The `win32` module.
#[cfg(windows)]
pub mod win32;

/// The `STOP_SIGNALS` constant.
pub const STOP_SIGNALS: [i32; 3] = [2, 15, 1];

#[cfg(test)]
#[path = "console_tests.rs"]
mod console_tests;
#[cfg(test)]
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[path = "exit_tests.rs"]
mod exit_tests;
#[cfg(test)]
#[path = "job_object_tests.rs"]
mod job_object_tests;
#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
#[cfg(test)]
#[path = "nt_tests.rs"]
mod nt_tests;
#[cfg(test)]
#[path = "win32_tests.rs"]
mod win32_tests;
