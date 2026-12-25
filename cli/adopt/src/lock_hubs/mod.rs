mod lookup;
mod paths;
mod planner;
mod resolvers;
mod tags;
#[cfg(test)]
mod tests;
mod unlocked;

use crate::dependency_sets::DependencySetsError;
use crate::module_pin::ModuleEdit;

pub use lookup::{lock_of, manifest_of, state_of};
pub use paths::npm_hub_name;
pub(crate) use paths::{Excludes, in_dir, root_match, skipped_dir};
pub use planner::{plan_lock_hubs, plan_lock_hubs_over, plan_pnpm_settings, plan_pnpm_tool};
pub(crate) use resolvers::pinned_by_rules_jvm_external;
pub use resolvers::resolver_sets;
pub use unlocked::unlocked_manifests;

const MODULE_FILE: &str = "MODULE.bazel";

pub const PNPM_SETTINGS: &str = "packages:\n  - .\nallowBuilds: {}\n";

pub const RESOLVER_LOCKS: [&str; 5] = ["composer", "dub", "luarocks", "maven", "pub"];

#[derive(Debug, Default, Eq, PartialEq)]
pub struct LockHubs {
    pub edit: Option<ModuleEdit>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolverSet {
    pub dir: String,
    pub ecosystem: &'static str,
    pub manifest: &'static str,
    pub name: String,
    pub resolver: &'static str,
    pub unread: Option<DependencySetsError>,
}
