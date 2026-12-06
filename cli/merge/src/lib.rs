//! Three-way merges of managed blocks, JSONC and lock files.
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
    OrphanedMarker {
        /// Begin marker that was found.
        begin: String,
        /// End marker that was expected.
        end: String,
    },
    /// `WrongType`.
    #[error("`{0}` has the wrong type")]
    WrongType(String),
}
