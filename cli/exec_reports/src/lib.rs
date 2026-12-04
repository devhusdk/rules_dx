//! Exec reports crate.
#![deny(
    clippy::indexing_slicing,
    clippy::let_underscore_must_use,
    clippy::string_slice,
    clippy::wildcard_enum_match_arm
)]

/// The build failures module.
pub mod build_failures;
/// The compiler stderr module.
pub mod compiler_stderr;
/// The failure reports module.
pub mod failure_reports;
/// The pinned tool module.
pub mod pinned_tool;
/// The rustc stderr module.
pub mod rustc_stderr;
/// The skipped targets module.
pub mod skipped_targets;
/// The uv tools module.
pub mod uv_tools;
