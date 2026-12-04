//! The exec core crate.
#![deny(
    clippy::indexing_slicing,
    clippy::let_underscore_must_use,
    clippy::string_slice,
    clippy::wildcard_enum_match_arm
)]

/// The audit policy module.
pub mod audit_policy;
/// The bazel hint module.
pub mod bazel_hint;
/// The common module.
pub mod common;
/// The failure module.
pub mod failure;
/// The guidance module.
pub mod guidance;
/// The notice codes module.
pub mod notice_codes;
