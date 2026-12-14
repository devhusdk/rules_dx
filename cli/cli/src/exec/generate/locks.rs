use super::wiring::Wiring;
use core::cell::RefCell;
use dx_adopt::ResolverSet;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::Ecosystem;
use dx_exec_core::common::Env;
use dx_path::state::MODULE_FRESH;
use dx_plan::args::GenerateRequest;
use dx_plan::plan::generate_scope_visits;
use dx_plan::resolve::module_scan::ModuleScan;
use dx_plan::resolve::{GraphCache, ResolvedScope};
use dx_process::root_lock::{Freshness, RefreshError, Tidiness};
use dx_update::backend;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn crate_inputs_visited(workspace: &Path, resolved: &ResolvedScope) -> bool {
    let Ok(Some(registry)) = dependency_sets::load(workspace) else {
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
    wiring: &mut Wiring,
    at_root: bool,
) {
    use dx_process::root_lock::{self, ROOT_LOCK, ROOT_MODULE, RootLock};
    let head = dx_plan::resolve::module_head(&request.bazel_options, request.bazel_head().startup);
    if !env.workspace.join(ROOT_LOCK).exists() {
        return;
    }
    let apply = request.applies();
    let scan = RefCell::new(None);
    let cache = |variant: &str| {
        let mut slot = scan.borrow_mut();
        let scanned = slot.get_or_insert_with(|| {
            ModuleScan::new(env.workspace, &head.startup, &module_flags(&head))
        });
        module_fresh(scanned, &head, variant)
    };
    let mut tidied = (!apply && at_root).then(|| {
        tidy_unless_cached(&cache("tidy"), || {
            root_lock::tidy(env.runner, env.workspace, &head, apply)
        })
    });
    let implied_fresh = matches!(tidied, Some(Ok(Tidiness::Tidy)));
    if !apply && !implied_fresh {
        let checked = fresh_unless_cached(&cache("check"), || {
            root_lock::check(env.runner, env.workspace, &head)
        });
        match checked {
            Ok(Freshness::Stale { code }) => {
                wiring.pending(
                    env.err,
                    format!(
                        "{ROOT_LOCK} is stale: bazel mod deps --lockfile_mode=error exited {code}; run dx generate --apply"
                    ),
                );
                return;
            }
            Ok(_) => {}
            Err(error) => {
                wiring.failed(env.err, format!("{ROOT_LOCK} not checked: {error}"));
                return;
            }
        }
    }
    if at_root {
        let tidied = tidied
            .take()
            .unwrap_or_else(|| root_lock::tidy(env.runner, env.workspace, &head, apply));
        match tidied {
            Ok(Tidiness::Tidied) => {
                drop(scan.take());
                wiring.info(env.err, format!("tidied {ROOT_MODULE}"));
            }
            Ok(Tidiness::Untidy) => wiring.pending(
                env.err,
                format!(
                    "{ROOT_MODULE} is not tidy: bazel mod tidy rewrites it; run dx generate --apply"
                ),
            ),
            Ok(_) => {}
            Err(error) => wiring.failed(env.err, format!("{ROOT_MODULE} not tidied: {error}")),
        }
    }
    if apply {
        let refresh_cache = cache("refresh");
        let refreshed = if refresh_cache.read().is_some() {
            Ok(RootLock::Unchanged)
        } else {
            let run = root_lock::refresh(env.runner, env.workspace, &head);
            if matches!(run, Ok(RootLock::Unchanged)) {
                refresh_cache.write(b"unchanged\n");
            }
            run
        };
        match refreshed {
            Ok(RootLock::Rewritten) => {
                drop(scan.take());
                wiring.info(env.err, format!("refreshed {ROOT_LOCK}"));
            }
            Ok(_) => {}
            Err(error) => {
                wiring.failed(env.err, format!("{ROOT_LOCK} not refreshed: {error}"));
            }
        }
    }
}

fn module_flags(head: &dx_process::BazelHead) -> Vec<String> {
    let mut flags = head.argv("mod");
    flags.extend(
        user_rcs()
            .into_iter()
            .filter_map(|rc| fs::read_to_string(rc).ok()),
    );
    flags
}

fn user_rcs() -> Vec<PathBuf> {
    let home = dx_process::home_dir().map(|home| home.join(".bazelrc"));
    home.into_iter()
        .chain([PathBuf::from("/etc/bazel.bazelrc")])
        .collect()
}

fn module_fresh(scan: &ModuleScan, head: &dx_process::BazelHead, variant: &str) -> GraphCache {
    let key = [variant.to_owned(), head.argv("mod").join("\0")];
    GraphCache::for_module_scan(scan, &format!("{MODULE_FRESH}/{variant}"), &key)
}

fn fresh_unless_cached(
    cache: &GraphCache,
    check: impl FnOnce() -> Result<Freshness, RefreshError>,
) -> Result<Freshness, RefreshError> {
    if cache.read().is_some() {
        return Ok(Freshness::Current);
    }
    let checked = check();
    if matches!(checked, Ok(Freshness::Current)) {
        cache.write(b"current\n");
    }
    checked
}

fn tidy_unless_cached(
    cache: &GraphCache,
    tidy: impl FnOnce() -> Result<Tidiness, RefreshError>,
) -> Result<Tidiness, RefreshError> {
    if cache.read().is_some() {
        return Ok(Tidiness::Tidy);
    }
    let tidied = tidy();
    if matches!(tidied, Ok(Tidiness::Tidy)) {
        cache.write(b"tidy\n");
    }
    tidied
}

pub(super) fn resolver_sets(env: &mut Env<'_>, wiring: &mut Wiring) -> Option<Vec<ResolverSet>> {
    match dx_adopt::resolver_sets(env.workspace) {
        Ok(sets) => Some(sets),
        Err(error) => {
            wiring.failed(env.err, format!("lock sets not read: {error}"));
            None
        }
    }
}

pub(super) fn lock_check_sets(sets: &[ResolverSet]) -> String {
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
    serde_json::Value::Array(rows).to_string()
}

pub(super) fn lock_sets(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring,
    sets: &[ResolverSet],
    unlocked: &[&str],
    resolved: &ResolvedScope,
) {
    let head = crate::exec::lock_tools::keep_analysis_state(request.bazel_head());
    let run_env = backend::resolver_env(env.workspace, &head);
    let run_env_3: Vec<(&str, &str)> = run_env
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    let sets_2: Vec<_> = sets
        .iter()
        .filter(|set| {
            !(set.dir == "." && unlocked.contains(&set.manifest))
                && generate_scope_visits(resolved, &set.dir)
        })
        .collect();
    let mut resolvers: Vec<&str> = sets_2.iter().map(|set| set.resolver).collect();
    resolvers.sort_unstable();
    resolvers.dedup();
    let readiness = crate::exec::lock_tools::ready(
        env.query_runner,
        env.runner,
        env.workspace,
        &head,
        &run_env_3,
        &resolvers,
    );
    for set in sets_2 {
        let launcher = match readiness.get(set.resolver) {
            Some(&crate::exec::lock_tools::Resolver::Incompatible) => {
                wiring.info(
                    env.err,
                    format!(
                        "lock of {} not written: {} is incompatible with this platform",
                        set.name, set.resolver
                    ),
                );
                continue;
            }
            Some(crate::exec::lock_tools::Resolver::Unbuilt(detail)) => {
                wiring.failed(
                    env.err,
                    format!("lock of {} not written: {detail}", set.name),
                );
                continue;
            }
            Some(crate::exec::lock_tools::Resolver::Built(launcher)) => launcher.as_deref(),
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
        let argv = crate::exec::lock_tools::run_argv(&head, set.resolver, launcher, dir);
        let mut set_env = run_env_3.clone();
        if launcher.is_some() {
            set_env.extend(crate::exec::lock_tools::launcher_env(workspace));
        }
        match env.runner.run(&argv, env.workspace, &set_env) {
            Ok(status) if status.code == Some(0i32) => {}
            Ok(status) => wiring.failed(
                env.err,
                format!(
                    "lock of {} not written: {} exited {}",
                    set.name,
                    set.resolver,
                    exit_text(status.code)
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

pub(crate) fn exit_text(code: Option<i32>) -> String {
    code.map_or_else(|| "by signal".to_owned(), |code| code.to_string())
}
