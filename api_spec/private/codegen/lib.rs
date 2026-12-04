//! The crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

/// The `oapi_codegen` module.
pub mod oapi_codegen;
/// The `preflight` module.
pub mod preflight;
