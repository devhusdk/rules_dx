use super::lock_stamp::{LockStamp, RESOLVER};
use super::wiring::{
    Wiring, lock_stamps, resolver_hub, unread, with_warnings, write_resolver_state,
};
use dx_adopt::{ResolverSet, SourceTree, UnlockedManifest};
use dx_exec_core::common::Env;
use dx_exec_reports::lock_tools;
use dx_plan::args::GenerateRequest;
use dx_plan::plan::generate_scope_visits;
use dx_plan::resolve::ResolvedScope;
use dx_process::root_lock::Tidiness;
use dx_update::backend;
use std::fs;
use std::path::Path;

pub(super) fn root_lock(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    at_root: bool,
    committed: Option<&[u8]>,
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
                    "{ROOT_LOCK} is stale: bazel mod tidy --diff exited {code}; run dx generate --apply"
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
        if let Some(committed) = committed {
            put_back_lock(env, wiring, committed);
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

fn put_back_lock(env: &mut Env<'_>, wiring: &mut Wiring<'_>, committed: &[u8]) {
    use dx_process::root_lock::ROOT_LOCK;
    let path = env.workspace.join(ROOT_LOCK);
    let put_back = fs::read(&path).and_then(|now| {
        if now == committed {
            return Ok(false);
        }
        dx_atomic_fs::write_user_file(&path, committed).map(|()| true)
    });
    match put_back {
        Ok(false) => {}
        Ok(true) => wiring.pending(
            env.err,
            format!("{ROOT_LOCK} is stale: bazel rewrote it; run dx generate --apply"),
        ),
        Err(error) => wiring.failed(env.err, format!("{ROOT_LOCK} not checked: {error}")),
    }
}

pub(super) fn resolver_sets(
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    unlocked: &[UnlockedManifest],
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

fn root_lock_seeded(set: &ResolverSet, unlocked: &[UnlockedManifest]) -> bool {
    set.dir == "."
        && unlocked
            .iter()
            .any(|found| found.dir.is_empty() && found.manifest == set.manifest)
}

pub(super) fn dependency_set_rows(tree: &SourceTree) -> Option<String> {
    let registry = tree.dependency_sets().ok()?;
    let sets = registry.iter().flat_map(|found| &found.sets);
    if sets.clone().any(|set| set.unread.is_some()) {
        return None;
    }
    let rows: Vec<serde_json::Value> = sets
        .map(|set| serde_json::json!({ "dir": set.dir(), "name": set.name }))
        .collect();
    Some(serde_json::Value::Array(rows).to_string())
}

pub(super) fn lock_sets(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    sets: &[ResolverSet],
    unlocked: &[UnlockedManifest],
    resolved: &ResolvedScope,
) {
    let apply = request.applies();
    let done = if apply { "written" } else { "checked" };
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
        .map(|set| {
            let checked = checked_files(env.workspace, set);
            let before = checked.as_ref().and_then(|(lock, inputs)| {
                lock_stamps(request, env, wiring).stamp(&RESOLVER, lock, inputs)
            });
            (set, checked, before)
        })
        .filter(|(_, _, before)| !before.as_ref().is_some_and(LockStamp::holds))
        .collect();
    let mut resolvers: Vec<&str> = sets_2
        .iter()
        .map(|(set, _, _)| set.resolver.as_str())
        .collect();
    resolvers.sort_unstable();
    resolvers.dedup();
    if apply && !resolvers.is_empty() {
        wiring.info(env.err, "preparing the lock tools with Bazel".to_owned());
    }
    let readiness = lock_tools::ready(
        env.query_runner,
        env.runner,
        env.workspace,
        &head,
        &run_env_3,
        &resolvers,
    );
    for (set, checked, before) in sets_2 {
        let said = wiring.notices.len();
        let launcher = match readiness.get(set.resolver.as_str()) {
            Some(&lock_tools::Resolver::Incompatible) => {
                wiring.info(
                    env.err,
                    format!(
                        "lock of {} not {done}: {} is incompatible with this platform",
                        set.name, set.resolver
                    ),
                );
                continue;
            }
            Some(lock_tools::Resolver::Unbuilt(detail)) => {
                wiring.failed(
                    env.err,
                    format!("lock of {} not {done}: {detail}", set.name),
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
                format!("lock of {} not {done}: non-UTF-8 path", set.name),
            );
            continue;
        };
        let mut words = vec!["--dir", dir];
        if !apply {
            words.push("--check");
        }
        let argv = lock_tools::run_argv(&head, &set.resolver, launcher, &words);
        let mut set_env = run_env_3.clone();
        if launcher.is_some() {
            set_env.extend(lock_tools::launcher_env(workspace));
        }
        let mut status = run_lock(env, wiring, &argv, &set_env);
        let refused = status
            .as_ref()
            .is_ok_and(|status| status.code != Some(0i32));
        if apply && refused && set.dir == "." {
            let hub = resolver_hub(set.manifest);
            let resolved_again = hub.map_or(Ok(false), |hub| {
                let lock = hub.lock.as_deref().unwrap_or_default();
                write_resolver_state(env, &head, hub, lock)
            });
            match resolved_again {
                Ok(true) => status = run_lock(env, wiring, &argv, &set_env),
                Ok(false) => {}
                Err(detail) => {
                    wiring.failed(
                        env.err,
                        format!("lock of {} not {done}: {detail}", set.name),
                    );
                    continue;
                }
            }
        }
        let accepted = status
            .as_ref()
            .is_ok_and(|status| status.code == Some(0i32));
        if accepted
            && wiring.notices.len() == said
            && let (Some((lock, inputs)), Some(before)) = (checked, before)
        {
            lock_stamps(request, env, wiring).accept(&RESOLVER, &lock, inputs, before);
        }
        match status {
            Ok(status) if status.code == Some(0i32) => {
                if apply {
                    wiring.wrote();
                }
            }
            Ok(status) if !apply && status.code == Some(1i32) => wiring.pending(
                env.err,
                format!("lock of {} is stale; run dx generate --apply", set.name),
            ),
            Ok(status) => wiring.failed(
                env.err,
                format!(
                    "lock of {} not {done}: {} exited {}",
                    set.name,
                    set.resolver,
                    lock_tools::exit_text(status.code)
                ),
            ),
            Err(error) => wiring.failed(
                env.err,
                format!("lock of {} not {done}: {}: {error}", set.name, set.resolver),
            ),
        }
    }
}

fn checked_files(workspace: &Path, set: &ResolverSet) -> Option<(String, Vec<String>)> {
    let hub = dx_families::hub(set.ecosystem)?;
    let beside = |name: &str| match set.dir.as_str() {
        "." => name.to_owned(),
        dir => format!("{dir}/{name}"),
    };
    let lock = beside(hub.lock.as_deref()?);
    let mut inputs: Vec<String> = dx_adopt::lock_inputs(workspace, std::slice::from_ref(set))
        .ok()?
        .into_keys()
        .collect();
    let bytes = fs::read(workspace.join(&lock)).ok()?;
    if let Ok(document) = serde_json::from_slice::<serde_json::Value>(&bytes) {
        let recorded = document
            .get("inputs")
            .and_then(serde_json::Value::as_object);
        inputs.extend(
            recorded
                .into_iter()
                .flat_map(|found| found.keys())
                .map(|name| beside(name)),
        );
    }
    Some((lock, inputs))
}

fn run_lock(
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    argv: &[String],
    set_env: &[(&str, &str)],
) -> std::io::Result<dx_process::ChildStatus> {
    with_warnings(env, wiring, |env, sink| {
        let mut run_env = set_env.to_vec();
        run_env.extend(sink);
        env.runner.run_quietly(argv, env.workspace, &run_env)
    })
}
