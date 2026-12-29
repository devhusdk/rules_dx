mod folders;
mod lookup;
mod paths;
mod planner;
mod resolvers;
mod tags;
#[cfg(test)]
mod tests;
mod unlocked;
mod unread_npm;

use crate::dependency_sets::DependencySetsError;
use crate::module_pin::ModuleEdit;

pub use lookup::{lock_of, manifest_of, manifest_of_set, sources_of, state_of};
pub(crate) use paths::{Excludes, hub_name, in_dir, joined, root_match, skipped_dir};
pub use planner::{
    plan_lock_hubs, plan_lock_hubs_for_init, plan_maven_repositories, plan_pnpm_settings,
    plan_pnpm_tool, wires_npm_folder,
};
pub use resolvers::{lock_inputs, resolver_sets};
pub(crate) use resolvers::{pinned_by_rules_jvm_external, sets_refused};
pub use unlocked::{Unlocked, UnlockedManifest, unlocked_manifests};

const MODULE_FILE: &str = "MODULE.bazel";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PnpmSettings {
    pub path: String,
    pub text: String,
}

pub const PNPM_SETTINGS: &str = "---\nallowBuilds: {}\npackages:\n  - .\n";

#[derive(Debug, Default, Eq, PartialEq)]
pub struct LockHubs {
    pub edit: Option<ModuleEdit>,
    pub notes: Vec<String>,
    pub unread: Vec<String>,
    pub unwritten_locks: Vec<String>,
    pub unsummed: Vec<String>,
    pub stale_sums: Vec<StaleSum>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaleSum {
    pub dir: String,
    pub module: String,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolverSet {
    pub dir: String,
    pub ecosystem: &'static str,
    pub manifest: &'static str,
    pub members: Vec<String>,
    pub name: String,
    pub resolver: String,
    pub unread: Option<DependencySetsError>,
}
