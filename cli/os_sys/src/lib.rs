#[cfg(unix)]
extern crate alloc;

pub mod console;
#[cfg(unix)]
pub mod errno;
pub mod exit;
#[cfg(unix)]
pub mod fd;
pub use dx_os_sys_core::fs;
pub mod host;
#[cfg(unix)]
pub mod job;
pub mod keyboard;
#[cfg(windows)]
pub use dx_tool_sys::job_object;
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
pub use dx_tool_sys::win32;

pub const STOP_SIGNALS: [i32; 3] = [2, 15, 1];

#[cfg(test)]
#[path = "console_tests.rs"]
mod console_tests;
#[cfg(test)]
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[path = "exit_tests.rs"]
mod exit_tests;
#[cfg(test)]
#[path = "keyboard_tests.rs"]
mod keyboard_tests;
#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
#[cfg(test)]
#[path = "nt_tests.rs"]
mod nt_tests;
