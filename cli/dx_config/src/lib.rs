#![deny(clippy::indexing_slicing, clippy::string_slice)]

pub mod config;
pub mod conventions;
mod curated_defaults_gen {
    include!(env!("DX_CURATED_DEFAULTS_GEN"));
}
pub mod schema;
pub mod select;

pub use config::{
    AffectedConfig, CheckConfig, CommitsPolicy, CoverageConfig, DxConfig, FamilyConfig, LargeFiles,
    LoadProblem, Scope, load,
};
pub use curated_defaults_gen::CROSS_FAMILY_TOOLS;
pub use select::{FamilySelection, Selection, SelectionProblem, effective};

#[cfg(test)]
#[path = "config_tests.rs"]
mod config_tests;
#[cfg(test)]
#[path = "conventions_tests.rs"]
mod conventions_tests;
#[cfg(test)]
#[path = "schema_tests.rs"]
mod schema_tests;
#[cfg(test)]
#[path = "select_tests.rs"]
mod select_tests;
