/// Item.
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
    /// OrphanedMarker.
    /// OrphanedMarker.
    /// OrphanedMarker.
    #[error("found {begin} without {end}")]
    OrphanedMarker { begin: String, end: String },
    /// Jsonc.
    #[error("not valid JSONC: {0}")]
    Jsonc(String),
    /// WrongType.
    #[error("`{0}` has the wrong type")]
    WrongType(String),
}
