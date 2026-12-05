#![deny(clippy::indexing_slicing, clippy::panic, clippy::string_slice)]

/// Block.
pub mod block;
/// Jsonc.
pub mod jsonc;
/// Lock.
pub mod lock;
/// Merge3.
pub mod merge3;
/// Yaml scalar.
pub mod yaml_scalar;

/// Error.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// Jsonc.
    #[error("not valid JSONC: {0}")]
    Jsonc(String),
    /// `OrphanedMarker`.
    #[error("found {begin} without {end}")]
    OrphanedMarker { begin: String, end: String },
    /// `WrongType`.
    #[error("`{0}` has the wrong type")]
    WrongType(String),
}
