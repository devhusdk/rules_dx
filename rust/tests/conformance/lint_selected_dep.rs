//! Uses a crate that excludes Windows, everywhere but on Windows.

#[cfg(not(windows))]
pub use lint_not_windows::greet;
