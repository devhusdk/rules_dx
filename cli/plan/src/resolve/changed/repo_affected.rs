use std::path::Path;
use std::thread;

use alloc::collections::BTreeSet;

use super::repo_digest::{RepoDigests, changed_repos};
use super::scope::rdeps_scope;
use super::types::{AffectedSelection, Implicit, WidenedScope};
use super::users::Users;
use crate::resolve::{QueryRunner, ResolveError, RuleGraph};

#[inline]
pub fn resolve_changed_repos(
    base: &RepoDigests,
    head: &RepoDigests,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    aspect_labels: &[String],
) -> Result<AffectedSelection, ResolveError> {
    let changed = changed_repos(base, head);
    let mut selection = AffectedSelection {
        aspect_widened: Vec::new(),
        graph: None,
        targets: Vec::new(),
        widened: Vec::new(),
    };
    if changed.is_empty() {
        return Ok(selection);
    }
    let implicit = Implicit::new();
    let snapshot = dx_adopt::FileSnapshot::handle();
    let loaded = thread::scope(|scope| {
        let _warm = scope.spawn(|| {
            let _entered = snapshot.enter();
            Users::implicit_of(&implicit, workspace, aspect_labels)
        });
        RuleGraph::load(workspace, runner, startup_options)
    })?;
    let seeds: Vec<String> = loaded
        .external_inputs()
        .filter(|label| {
            label
                .strip_prefix("@@")
                .and_then(|rest| rest.split_once("//"))
                .is_some_and(|(repo, _)| changed.contains(repo))
        })
        .map(str::to_owned)
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect();
    let users = Users {
        workspace,
        aspect_labels,
        graph: &loaded,
        implicit: &implicit,
    };
    users.widen_repo_users(
        &seeds,
        "changed external repos",
        &mut selection.widened,
        &mut selection.aspect_widened,
        &mut selection.targets,
    );
    selection.targets.extend(seeds);
    let repos: Vec<String> = changed.iter().map(|repo| format!("@@{repo}")).collect();
    selection.widened.push(WidenedScope {
        scope: rdeps_scope(&repos),
        reason: "changed external repos".to_owned(),
        repos,
    });
    selection.targets.sort();
    selection.targets.dedup();
    selection.graph = Some(loaded);
    Ok(selection)
}
