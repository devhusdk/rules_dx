//! Loads dx.toml and selects the tools of each family.
/// The dx.toml model and loader.
pub mod config;
/// Naming and pattern conventions for dx.toml values.
pub mod conventions;
mod curated_defaults_gen {
    include!(env!("DX_CURATED_DEFAULTS_GEN"));
}
/// The JSON schema generated from the config types.
pub mod schema;
/// Tool and family selection from a loaded config.
pub mod select;

pub use config::{
    AffectedConfig, CheckConfig, CommitsPolicy, CoverageConfig, DxConfig, FamilyConfig, LargeFiles,
    LoadProblem, Scope, load,
};
pub use curated_defaults_gen::{CONFIG_TOOL_ALIASES, CROSS_FAMILY_TOOLS, TOOLS};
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
