//! Shapes and lengths for the docs site API reference.

pub mod shapes;

pub use shapes::Circle;

include!(concat!(env!("OUT_DIR"), "/generated.rs"));

/// Adds two lengths in meters.
#[must_use]
#[inline]
pub fn add(left: u64, right: u64) -> u64 {
    left + private_offset(right)
}

const fn private_offset(value: u64) -> u64 {
    value
}
