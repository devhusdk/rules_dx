//! Parsers for the output of scripting-language quality tools.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

pub mod jet;
pub mod julia_format;
pub mod julialint;
pub mod luals;
pub mod perlcritic;
pub mod perltidy;
pub mod phpcs;
pub mod phpstan;
pub mod psscriptanalyzer;
pub mod pydoclint;
pub mod rubocop;
pub mod ruff;
pub mod selene;
pub mod shellcheck;
pub mod shfmt;
pub mod sorbet;
pub mod stylua;
pub mod ty;
