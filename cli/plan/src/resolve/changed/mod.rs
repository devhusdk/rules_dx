mod affected;
mod baseline;
mod git;
mod repo_affected;
mod repo_digest;
mod scope;
mod seed_repos;
#[cfg(test)]
mod tests_aspects;
#[cfg(test)]
mod tests_baseline;
#[cfg(test)]
mod tests_bzl;
#[cfg(test)]
mod tests_changed_files;
#[cfg(test)]
mod tests_edge_cases;
#[cfg(test)]
mod tests_git;
#[cfg(test)]
mod tests_lock_inputs;
#[cfg(test)]
mod tests_rc;
#[cfg(test)]
mod tests_repo_digest;
#[cfg(test)]
mod tests_resolve;
#[cfg(test)]
mod tests_rule_digests;
#[cfg(test)]
mod tests_seed_repos;
#[cfg(test)]
mod tests_support;
#[cfg(test)]
mod tests_toolchains;
#[cfg(test)]
mod tests_unverified;
mod toolchains;
mod types;
pub mod unverified;
mod users;
mod workspace_inputs;

pub use self::affected::{carried_repos, fetched_repos, resolve_affected, unseen_env_repos};
pub use self::baseline::{
    Baseline, BaselineStore, Comparison, LocalBaselineStore, ModuleState, RcScope, RcState,
    baseline_id, baseline_key, compare, head_state,
};
pub(crate) use self::git::common_git_dir;
pub use self::git::{git_exit_detail, merge_base, missing_base_shallow_error, shallow_clone};
pub use self::repo_affected::resolve_changed_repos;
pub use self::repo_digest::{RepoDigests, changed_repos, repo_digests};
pub(crate) use self::seed_repos::module_overrides;
pub use self::seed_repos::seed_repos;
pub use self::types::{AffectedSelection, AspectWidening, WidenedScope};
pub use self::workspace_inputs::ModuleInputCache;
