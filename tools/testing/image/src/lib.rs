//! The image crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

/// The consumer archive module.
pub mod consumer_archive;
/// The fatbin module.
pub mod fatbin;

pub use dx_binfmt::{inspect, machine};
