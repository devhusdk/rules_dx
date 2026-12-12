mod affected;
mod git;
mod module_change;
mod repo_affected;
mod repo_digest;
mod scope;
#[cfg(test)]
mod tests_aspects;
#[cfg(test)]
mod tests_bzl;
#[cfg(test)]
mod tests_changed_files;
#[cfg(test)]
mod tests_edge_cases;
#[cfg(test)]
mod tests_extensions;
#[cfg(test)]
mod tests_git;
#[cfg(test)]
mod tests_lock_inputs;
#[cfg(test)]
mod tests_lock_updates;
#[cfg(test)]
mod tests_module_edits;
#[cfg(test)]
mod tests_overrides;
#[cfg(test)]
mod tests_rc;
#[cfg(test)]
mod tests_repo_digest;
#[cfg(test)]
mod tests_resolve;
#[cfg(test)]
mod tests_support;
mod types;
mod users;
mod workspace_inputs;

pub use self::affected::resolve_affected;
pub(crate) use self::git::common_git_dir;
pub use self::git::{
    collect_range, collect_working_tree, git_exit_detail, local_override_changes, merge_base,
    missing_base_shallow_error, shallow_clone,
};
pub use self::repo_affected::resolve_changed_repos;
pub use self::repo_digest::{RepoDigests, changed_repos, repo_digests};
pub use self::types::{AffectedSelection, AspectWidening, WidenedScope};
