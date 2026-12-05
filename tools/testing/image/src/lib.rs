//! The image crate.

/// The consumer archive module.
pub mod consumer_archive;
/// The fatbin module.
pub mod fatbin;

pub use dx_binfmt::{inspect, machine};
