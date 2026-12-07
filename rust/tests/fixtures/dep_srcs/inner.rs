//! Exports a `macro_rules!` macro whose `format_args!` expansion makes rustc read this file from a downstream crate.

/// Formats a value as `0x`-prefixed hex.
#[macro_export]
macro_rules! hex {
    ($value:expr) => {
        ::std::format!("{:#x}", $value)
    };
}
