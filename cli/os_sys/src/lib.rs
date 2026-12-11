#[cfg(unix)]
extern crate alloc;

pub mod console;
#[cfg(unix)]
pub mod errno;
pub mod exit;
#[cfg(unix)]
pub mod fd;
#[cfg(any(unix, windows))]
pub use dx_os_sys_core::fs;
#[cfg(any(unix, windows))]
pub mod host;
#[cfg(unix)]
pub mod job;
#[cfg(windows)]
pub use dx_os_sys_core::job_object;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
pub mod nt;
#[cfg(unix)]
pub use dx_os_sys_core::process;
#[cfg(unix)]
pub mod signals;
#[cfg(unix)]
pub mod spawn;
#[cfg(unix)]
pub mod tty;
#[cfg(windows)]
pub use dx_os_sys_core::win32;

pub const STOP_SIGNALS: [i32; 3] = [2, 15, 1];

#[cfg(test)]
#[path = "console_tests.rs"]
mod console_tests;
#[cfg(test)]
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[path = "exit_tests.rs"]
mod exit_tests;
#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
#[cfg(test)]
#[path = "nt_tests.rs"]
mod nt_tests;
