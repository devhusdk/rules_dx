use std::path::Path;

use super::repo_digest::{RepoDigests, changed_repos};
use super::types::AffectedSelection;
use super::workspace_inputs::ModuleInputCache;
use crate::resolve::{QueryRunner, ResolveError};

#[inline]
pub fn resolve_changed_repos(
    base: &RepoDigests,
    head: &RepoDigests,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    aspect_labels: &[String],
) -> Result<AffectedSelection, ResolveError> {
    super::affected::resolve_affected(
        &[],
        &changed_repos(base, head),
        workspace,
        runner,
        startup_options,
        aspect_labels,
        None,
        &ModuleInputCache::new(workspace),
    )
}
