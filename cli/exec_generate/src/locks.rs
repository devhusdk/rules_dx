use super::wiring::{Wiring, unread};
use dx_adopt::ResolverSet;
use dx_adopt::SourceTree;
use dx_adopt::dependency_sets::Ecosystem;
use dx_exec_core::common::Env;
use dx_exec_reports::lock_tools;
use dx_plan::args::GenerateRequest;
use dx_plan::plan::generate_scope_visits;
use dx_plan::resolve::ResolvedScope;
use dx_process::root_lock::Tidiness;
use dx_update::backend;

pub(super) fn crate_inputs_visited(tree: &SourceTree, resolved: &ResolvedScope) -> bool {
    let Ok(Some(registry)) = tree.dependency_sets() else {
        return false;
    };
    registry
        .sets
        .iter()
        .filter(|set| set.ecosystem == Ecosystem::Cargo)
        .flat_map(|set| set.manifests.iter().chain(&set.locks))
        .any(|file| {
            let dir = file.rsplit_once('/').map_or(".", |(dir, _)| dir);
            generate_scope_visits(resolved, dir)
        })
}

pub(super) fn root_lock(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    at_root: bool,
) {
    use dx_process::root_lock::{self, ROOT_LOCK, ROOT_MODULE, RootLock};
    let head = dx_plan::resolve::module_head(&request.bazel_options, request.bazel_head().startup);
    if !env.workspace.join(ROOT_LOCK).exists() {
        return;
    }
    let apply = request.applies();
    if !apply {
        match root_lock::tidy(env.runner, env.workspace, &head, apply) {
            Ok(Tidiness::Stale { code }) => wiring.pending(
                env.err,
                format!(
                    "{ROOT_LOCK} is stale: bazel mod tidy --diff --lockfile_mode=error exited {code}; run dx generate --apply"
                ),
            ),
            Ok(Tidiness::Untidy) if at_root => wiring.pending(
                env.err,
                format!(
                    "{ROOT_MODULE} is not tidy: bazel mod tidy rewrites it; run dx generate --apply"
                ),
            ),
            Ok(_) => {}
            Err(error) => wiring.failed(env.err, format!("{ROOT_LOCK} not checked: {error}")),
        }
        return;
    }
    if at_root {
        match root_lock::tidy(env.runner, env.workspace, &head, apply) {
            Ok(Tidiness::Tidied) => wiring.info(env.err, format!("tidied {ROOT_MODULE}")),
            Ok(_) => {}
            Err(error) => wiring.failed(env.err, format!("{ROOT_MODULE} not tidied: {error}")),
        }
    }
    let refreshed = root_lock::refresh(env.runner, env.workspace, &head);
    match refreshed {
        Ok(RootLock::Rewritten) => wiring.info(env.err, format!("refreshed {ROOT_LOCK}")),
        Ok(_) => {}
        Err(error) => {
            wiring.failed(env.err, format!("{ROOT_LOCK} not refreshed: {error}"));
        }
    }
}

pub(super) fn resolver_sets(
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    unlocked: &[&str],
) -> Option<Vec<ResolverSet>> {
    let sets = match dx_adopt::resolver_sets(env.tree) {
        Ok(sets) => sets,
        Err(error) => {
            wiring.failed(env.err, unread("lock sets", &error));
            return None;
        }
    };
    for set in sets.iter().filter(|set| !root_lock_seeded(set, unlocked)) {
        if let Some(error) = set.unread.as_ref() {
            wiring.failed(env.err, unread(&format!("lock set {}", set.name), error));
        }
    }
    Some(sets)
}

fn root_lock_seeded(set: &ResolverSet, unlocked: &[&str]) -> bool {
    set.dir == "." && unlocked.contains(&set.manifest)
}

pub(super) fn lock_check_sets(sets: &[ResolverSet]) -> Option<String> {
    if sets.iter().any(|set| set.unread.is_some()) {
        return None;
    }
    let rows: Vec<serde_json::Value> = sets
        .iter()
        .map(|set| {
            serde_json::json!({
                "dir": set.dir,
                "ecosystem": set.ecosystem,
                "name": set.name,
            })
        })
        .collect();
    Some(serde_json::Value::Array(rows).to_string())
}

pub(super) fn lock_sets(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    sets: &[ResolverSet],
    unlocked: &[&str],
    resolved: &ResolvedScope,
) {
    let head = lock_tools::keep_analysis_state(request.bazel_head());
    let run_env = backend::resolver_env(env.workspace, &head);
    let run_env_3: Vec<(&str, &str)> = run_env
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    let sets_2: Vec<_> = sets
        .iter()
        .filter(|set| {
            set.unread.is_none()
                && !root_lock_seeded(set, unlocked)
                && generate_scope_visits(resolved, &set.dir)
        })
        .collect();
    let mut resolvers: Vec<&str> = sets_2.iter().map(|set| set.resolver.as_str()).collect();
    resolvers.sort_unstable();
    resolvers.dedup();
    let readiness = lock_tools::ready(
        env.query_runner,
        env.runner,
        env.workspace,
        &head,
        &run_env_3,
        &resolvers,
    );
    for set in sets_2 {
        let launcher = match readiness.get(set.resolver.as_str()) {
            Some(&lock_tools::Resolver::Incompatible) => {
                wiring.info(
                    env.err,
                    format!(
                        "lock of {} not written: {} is incompatible with this platform",
                        set.name, set.resolver
                    ),
                );
                continue;
            }
            Some(lock_tools::Resolver::Unbuilt(detail)) => {
                wiring.failed(
                    env.err,
                    format!("lock of {} not written: {detail}", set.name),
                );
                continue;
            }
            Some(lock_tools::Resolver::Built(launcher)) => launcher.as_deref(),
            None => None,
        };
        let path = env.workspace.join(&set.dir);
        let (Some(dir), Some(workspace)) = (path.to_str(), env.workspace.to_str()) else {
            wiring.failed(
                env.err,
                format!("lock of {} not written: non-UTF-8 path", set.name),
            );
            continue;
        };
        let argv = lock_tools::run_argv(&head, &set.resolver, launcher, dir);
        let mut set_env = run_env_3.clone();
        if launcher.is_some() {
            set_env.extend(lock_tools::launcher_env(workspace));
        }
        match env.runner.run_quietly(&argv, env.workspace, &set_env) {
            Ok(status) if status.code == Some(0i32) => wiring.wrote(),
            Ok(status) => wiring.failed(
                env.err,
                format!(
                    "lock of {} not written: {} exited {}",
                    set.name,
                    set.resolver,
                    lock_tools::exit_text(status.code)
                ),
            ),
            Err(error) => wiring.failed(
                env.err,
                format!(
                    "lock of {} not written: {}: {error}",
                    set.name, set.resolver
                ),
            ),
        }
    }
}
