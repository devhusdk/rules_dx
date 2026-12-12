mod affected;
pub mod digest_table;
mod git;
mod module_change;
mod scope;
#[cfg(test)]
mod tests_aspects;
#[cfg(test)]
mod tests_bzl;
#[cfg(test)]
mod tests_changed_files;
#[cfg(test)]
mod tests_digest_table;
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
pub use self::types::{AffectedSelection, AspectWidening, WidenedScope};
