//! A Rust library that needs another member only on one CPU.

#[cfg(target_arch = "x86_64")]
pub use native::join;
