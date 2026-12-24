pub mod config;
pub mod conventions;
pub mod schema;

pub use config::{
    CacheConfig, CheckConfig, CommitsPolicy, CoverageConfig, DxConfig, GenerateConfig, GitConfig,
    LargeFiles, LoadProblem, Scope, load,
};

#[cfg(test)]
#[path = "config_tests.rs"]
mod config_tests;
#[cfg(test)]
#[path = "conventions_tests.rs"]
mod conventions_tests;
#[cfg(test)]
#[path = "schema_tests.rs"]
mod schema_tests;
