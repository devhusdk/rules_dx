pub mod args;
pub mod fs;
pub mod job_list;
#[cfg(windows)]
pub mod job_object;
pub mod runfiles;
pub mod text;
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
#[path = "job_list_tests.rs"]
mod job_list_tests;
#[cfg(test)]
#[path = "job_object_tests.rs"]
mod job_object_tests;
#[cfg(test)]
#[path = "runfiles_tests.rs"]
mod runfiles_tests;
#[cfg(test)]
#[path = "text_tests.rs"]
mod text_tests;
#[cfg(test)]
#[path = "tree_tests.rs"]
mod tree_tests;
#[cfg(test)]
#[path = "win32_tests.rs"]
mod win32_tests;
