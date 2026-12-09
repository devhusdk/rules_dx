#![deny(clippy::indexing_slicing, clippy::string_slice)]

pub mod api_spec_preflight;
pub mod buf_preflight;
pub mod cloudformation_preflight;
pub mod regal_preflight;
pub mod sqlfluff_config;
pub mod sqlfluff_preflight;
pub mod terraform_preflight;
