//! Checks that catch bad tool config and inputs before a quality tool runs.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

/// Preflight for API spec documents.
pub mod api_spec_preflight;
/// Preflight for buf config.
pub mod buf_preflight;
/// Preflight for cfn-lint templates and config.
pub mod cloudformation_preflight;
/// Preflight for regal config.
pub mod regal_preflight;
/// Reads and merges sqlfluff config files.
pub mod sqlfluff_config;
/// Preflight for sqlfluff config and dialects.
pub mod sqlfluff_preflight;
/// Preflight for Terraform module sources.
pub mod terraform_preflight;
