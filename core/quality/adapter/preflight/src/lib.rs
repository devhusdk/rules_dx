extern crate alloc;

pub mod api_spec_preflight;
mod asciidoc_links;
pub mod buf_preflight;
pub mod cloudformation_preflight;
pub mod page_links;
pub mod qml_script_preflight;
pub mod regal_preflight;
mod rst_links;
pub mod shell_preflight;
pub mod shell_subscripts;
pub mod shfmt_styles;
pub mod sqlfluff_config;
pub mod sqlfluff_preflight;

pub use quality_terraform_preflight as terraform_preflight;
