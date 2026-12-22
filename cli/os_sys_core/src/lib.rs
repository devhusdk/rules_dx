pub mod args;
pub mod fs;
#[cfg(windows)]
pub mod job_object;
#[cfg(unix)]
pub mod process;
#[cfg(target_os = "macos")]
pub mod sysctl;
pub mod tree;
#[cfg(windows)]
pub mod win32;

#[cfg(test)]
#[path = "args_tests.rs"]
mod args_tests;
#[cfg(test)]
#[path = "fs_tests.rs"]
mod fs_tests;
#[cfg(test)]
#[path = "job_object_tests.rs"]
mod job_object_tests;
#[cfg(test)]
#[path = "tree_tests.rs"]
mod tree_tests;
#[cfg(test)]
#[path = "win32_tests.rs"]
mod win32_tests;
