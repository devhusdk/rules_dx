use core::fmt::Display;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::{Ecosystem, PnpmLayout, ResolvedSet};
use dx_adopt::{SourceTree, UnlockedManifest};
use dx_atomic_fs::path_io::if_exists;
use dx_error::Location;
use dx_error::notice::NoticeCode;
use dx_exec_core::common;
use dx_exec_core::common::Env;
use dx_exec_reports::{lock_tools, uv_tools};
use dx_plan::args::GenerateRequest;
use dx_process_core::owned_dir::OwnedDir;
use dx_update::backend;
use dx_update::backend::UvClosure;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::io::Write;
use std::path::Path;

use crate::lock_stamp::{LockStamp, LockStamps, PNPM, UV};

#[derive(Default)]
pub(super) struct Wiring<'tree> {
    pub(super) failed: bool,
    pub(super) notices: Vec<dx_output::NoticeEvent>,
    pub(super) pending: bool,
    stamps: Option<LockStamps>,
    unread_manifest: Option<Location>,
    writes_to: Option<&'tree SourceTree>,
}

impl<'tree> Wiring<'tree> {
    pub(super) fn record_accepted_locks(&mut self) {
        if let Some(stamps) = &mut self.stamps {
            stamps.record_accepted();
        }
    }

    pub(super) fn writing(tree: &'tree SourceTree) -> Self {
        Self {
            writes_to: Some(tree),
            ..Self::default()
        }
    }

    pub(super) const fn dirty(&self, apply: bool) -> bool {
        self.failed || (!apply && self.pending)
    }

    pub(super) fn failed(&mut self, err: &mut dyn Write, message: String) {
        self.failed = true;
        self.wrote();
        self.say(
            err,
            dx_output::NoticeEvent::warning(NoticeCode::WiringFailed, message),
        );
    }

    pub(super) fn warn(&mut self, err: &mut dyn Write, message: String) {
        self.say(
            err,
            dx_output::NoticeEvent::warning(NoticeCode::Wiring, message),
        );
    }

    pub(super) fn info(&mut self, err: &mut dyn Write, message: String) {
        self.wrote();
        self.say(
            err,
            dx_output::NoticeEvent::info(NoticeCode::Wiring, message),
        );
    }

    pub(super) fn pending(&mut self, err: &mut dyn Write, message: String) {
        self.pending = true;
        self.say(
            err,
            dx_output::NoticeEvent::warning(NoticeCode::WiringPending, message),
        );
    }

    pub(super) fn wrote(&self) {
        if let Some(tree) = self.writes_to {
            tree.forget();
        }
    }

    fn say(&mut self, err: &mut dyn Write, notice: dx_output::NoticeEvent) {
        dx_output::write_stderr(err, format_args!("dx: {}\n", notice.message));
        self.notices.push(notice);
    }
}

pub(super) fn unread(what: &str, error: &dyn Display) -> String {
    format!("{what} not read; fix this, then run dx generate --apply again: {error}")
}

pub(super) fn wire_module<'tree>(
    request: &GenerateRequest,
    env: &mut Env<'tree>,
) -> (Wiring<'tree>, Option<Vec<UnlockedManifest>>) {
    let workspace = env.workspace;
    let apply = request.applies();
    let mut wiring = if apply {
        Wiring::writing(env.tree)
    } else {
        Wiring::default()
    };
    wire_user_patches(workspace, apply, env.err, &mut wiring);
    wire_cargo_members(request, env, &mut wiring);
    let unlocked = match dx_adopt::unlocked_manifests(env.tree) {
        Ok(unlocked) => unlocked,
        Err(error) => {
            wiring.failed(env.err, unread("lock hubs", &error));
            return (wiring, None);
        }
    };
    for note in unlocked.notes {
        wiring.info(env.err, note);
    }
    let unlocked = unlocked.manifests;
    let mut seeded_cargo = Vec::new();
    let mut uv_closure = None;
    for found in &unlocked {
        let UnlockedManifest { dir, manifest } = found;
        let lock = found.beside(lock_for(manifest));
        let folder = if dir.is_empty() { "." } else { dir };
        let applies = match resolver_hub(manifest)
            .map(|hub| dependency_sets::resolver_applies(workspace, hub, folder))
            .transpose()
        {
            Ok(applies) => applies,
            Err(error) => {
                wiring.failed(env.err, unread(manifest, &error));
                continue;
            }
        };
        if !apply {
            wiring.pending(
                env.err,
                format!("would create {lock}; run dx generate --apply"),
            );
        } else if *manifest == manifest_of(Ecosystem::Cargo) {
            match dx_atomic_fs::write_user_file(&workspace.join(&lock), b"") {
                Ok(()) => {
                    seeded_cargo.push(found);
                    wiring.wrote();
                }
                Err(error) => {
                    wiring.failed(env.err, format!("{lock} not created: {error}"));
                }
            }
        } else if *manifest == manifest_of(Ecosystem::Npm) {
            seed_pnpm_lock(request, env, &mut wiring, dir, &lock);
        } else if let Some(hub) = resolver_hub(manifest) {
            if applies == Some(false) && hub.ecosystem == Ecosystem::Pub.name() {
                seed_flutter_lock(request, env, &mut wiring, hub, folder, &lock);
            } else {
                seed_resolver_lock(request, env, &mut wiring, hub, dir);
            }
        } else {
            let closure = uv_closure.get_or_insert_with(|| {
                uv_tools::configured_uv_closure(
                    env.runner,
                    env.query_runner,
                    env.workspace,
                    &request.bazel_startup_options,
                    false,
                )
            });
            seed_uv_lock(env, &mut wiring, closure, dir, &lock);
        }
    }
    seed_go_sums(request, env, &mut wiring);
    let planned = dx_adopt::plan_lock_hubs(env.tree);
    for unread in planned.iter().flat_map(|hubs| &hubs.unread) {
        wiring.failed(env.err, unread.clone());
    }
    let hubs = planned.map(|hubs| (hubs.notes, hubs.edit));
    if matches!(hubs, Ok((_, Some(_)))) && !has_root_build(workspace) {
        wiring.pending(
            env.err,
            "the lock labels need a root BUILD.bazel; run dx init --apply".to_owned(),
        );
    }
    wire(
        workspace,
        apply,
        env.err,
        &mut wiring,
        "lock files",
        "stanzas for the lock files",
        hubs,
    );
    let unread_locks = seed_lock_builds(env.tree, apply, env.err, &mut wiring);
    wire_pnpm_settings(env.tree, apply, env.err, &mut wiring);
    for found in seeded_cargo {
        let lock = found.beside(Ecosystem::Cargo.lockfile());
        if !unread_locks.contains(&lock) {
            fill_cargo_lock(request, env, &mut wiring, found, &lock);
        }
    }
    wire_stale_pnpm_locks(request, env, &mut wiring);
    wire_stale_uv_locks(request, env, &mut wiring);
    warn_python_ranges(env, &mut wiring);
    (wiring, Some(unlocked))
}

fn warn_python_ranges(env: &mut Env<'_>, wiring: &mut Wiring<'_>) {
    let Ok(Some(registry)) = env.tree.dependency_sets() else {
        return;
    };
    for set in &registry.sets {
        match dependency_sets::locked_without_python(env.workspace, set) {
            Ok(found) => {
                for left_out in found {
                    wiring.warn(
                        env.err,
                        format!(
                            "{}, then run uv lock; until then, a package whose wheels all need a newer Python is built from source",
                            left_out.advice()
                        ),
                    );
                }
            }
            Err(error) => wiring.failed(env.err, unread("Python versions", &error)),
        }
    }
}

fn wire_stale_uv_locks(request: &GenerateRequest, env: &mut Env<'_>, wiring: &mut Wiring<'_>) {
    let Ok(Some(registry)) = env.tree.dependency_sets() else {
        return;
    };
    let locks: BTreeSet<String> = registry
        .sets
        .iter()
        .filter(|set| set.ecosystem == Ecosystem::Uv)
        .filter(|set| {
            set.manifests
                .iter()
                .any(|manifest| env.workspace.join(manifest).is_file())
        })
        .filter_map(|set| set.locks.first())
        .filter(|lock| {
            fs::metadata(env.workspace.join(lock)).is_ok_and(|metadata| metadata.len() > 0)
        })
        .cloned()
        .collect();
    let stale: Vec<_> = locks
        .into_iter()
        .map(|lock| {
            let manifests = set_manifests(env, &lock);
            let before = lock_stamps(request, env, wiring).stamp(&UV, &lock, &manifests);
            (lock, manifests, before)
        })
        .filter(|(_, _, before)| !before.as_ref().is_some_and(LockStamp::holds))
        .collect();
    if stale.is_empty() {
        return;
    }
    let closure = uv_tools::configured_uv_closure(
        env.runner,
        env.query_runner,
        env.workspace,
        &request.bazel_startup_options,
        false,
    );
    for (lock, manifests, before) in stale {
        let said = wiring.notices.len();
        check_uv_lock(request.applies(), env, wiring, &closure, &lock);
        if let Some(before) = before.filter(|_| wiring.notices.len() == said) {
            lock_stamps(request, env, wiring).accept(&UV, &lock, manifests, before);
        }
    }
}

pub(super) fn lock_stamps<'held>(
    request: &GenerateRequest,
    env: &Env<'_>,
    wiring: &'held mut Wiring<'_>,
) -> &'held mut LockStamps {
    wiring.stamps.get_or_insert_with(|| {
        LockStamps::new(
            env.workspace,
            &[&request.bazel_startup_options, &request.bazel_options],
            env.runner.vars(),
        )
    })
}

pub(super) fn check_uv_lock(
    applies: bool,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    closure: &UvClosure,
    lock: &str,
) {
    let dir = Path::new(lock)
        .parent()
        .and_then(Path::to_str)
        .unwrap_or_default();
    match uv_lock_matches(env, closure, lock, dir) {
        Ok(true) => {}
        Ok(false) if applies => seed_uv_lock(env, wiring, closure, dir, lock),
        Ok(false) => wiring.pending(
            env.err,
            format!("{lock} is out of step with pyproject.toml; run dx generate --apply"),
        ),
        Err(detail) => wiring.failed(env.err, format!("{lock} not checked: {detail}")),
    }
}

fn uv_lock_matches(
    env: &Env<'_>,
    closure: &UvClosure,
    lock: &str,
    dir: &str,
) -> Result<bool, String> {
    let from = if dir.is_empty() { "." } else { dir };
    let argv =
        backend::uv_lock_argv(lock, from, closure, true, false).map_err(|error| error.coded())?;
    let asked = |quiet: &str| {
        let mut full = argv.clone();
        full.push(quiet.to_owned());
        run_online(env, &full, &[])
    };
    let mut ran = asked("-qq");
    if matches!(&ran, Ok(status) if !matches!(status.code, Some(0i32 | 1i32))) {
        ran = asked("--quiet");
    }
    match ran {
        Ok(status) if status.code == Some(0i32) => Ok(true),
        Ok(status) if status.code == Some(1i32) => Ok(false),
        Ok(status) => Err(format!(
            "uv lock --check exited {}",
            lock_tools::exit_text(status.code)
        )),
        Err(error) => Err(format!("uv lock --check: {error}")),
    }
}

fn wire_stale_pnpm_locks(request: &GenerateRequest, env: &mut Env<'_>, wiring: &mut Wiring<'_>) {
    let Ok(Some(registry)) = env.tree.dependency_sets() else {
        return;
    };
    let stale = match dx_adopt::stale_pnpm_locks(env.workspace, &registry) {
        Ok(stale) => stale,
        Err(error) => {
            wiring.failed(env.err, unread("npm locks", &error));
            return;
        }
    };
    for set in &registry.sets {
        if set.ecosystem != Ecosystem::Npm {
            continue;
        }
        let Some(lock) = set.locks.first().filter(|lock| {
            fs::metadata(env.workspace.join(lock)).is_ok_and(|metadata| metadata.len() > 0)
        }) else {
            continue;
        };
        if stale.iter().all(|found| found.lock != *lock) {
            check_pnpm_lock(request, env, wiring, lock);
        }
    }
    for dx_adopt::StalePnpmLock { dir, lock, missing } in stale {
        if request.applies() {
            seed_pnpm_lock(request, env, wiring, &dir, &lock);
        } else {
            let names = missing.into_iter().collect::<Vec<_>>().join(", ");
            wiring.pending(
                env.err,
                format!("{lock} has no entry for {names}; run dx generate --apply"),
            );
        }
    }
}

pub(super) fn check_pnpm_lock(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    lock: &str,
) {
    let dir = Path::new(lock)
        .parent()
        .and_then(Path::to_str)
        .unwrap_or_default();
    let manifests = set_manifests(env, lock);
    let before = lock_stamps(request, env, wiring).stamp(&PNPM, lock, &manifests);
    if before.as_ref().is_some_and(LockStamp::holds) {
        return;
    }
    match pnpm_lock_matches(request, env, dir) {
        Ok(true) => {
            if let Some(before) = before {
                lock_stamps(request, env, wiring).accept(&PNPM, lock, manifests, before);
            }
        }
        Ok(false) if request.applies() => seed_pnpm_lock(request, env, wiring, dir, lock),
        Ok(false) => wiring.pending(
            env.err,
            format!("{lock} failed pnpm install --frozen-lockfile; run dx generate --apply"),
        ),
        Err(detail) => wiring.failed(env.err, format!("{lock} not checked: {detail}")),
    }
}

fn set_manifests(env: &Env<'_>, lock: &str) -> Vec<String> {
    let Ok(Some(registry)) = env.tree.dependency_sets() else {
        return Vec::new();
    };
    registry
        .sets
        .iter()
        .filter(|set| set.locks.first().is_some_and(|first| first == lock))
        .flat_map(|set| {
            let members = dependency_sets::locked_members(env.workspace, set);
            set.manifests
                .iter()
                .cloned()
                .chain(members.unwrap_or_default())
        })
        .collect()
}

fn pnpm_lock_matches(request: &GenerateRequest, env: &Env<'_>, dir: &str) -> Result<bool, String> {
    let path = env.workspace.join(dir);
    let from = path.to_str().ok_or("non-UTF-8 path")?;
    let layout =
        dependency_sets::pnpm_layout(env.workspace, dir).map_err(|error| error.to_string())?;
    let command = [
        "install",
        "--lockfile-only",
        "--frozen-lockfile",
        "--offline",
        "--loglevel=error",
    ]
    .map(str::to_owned);
    let label = dx_families::command("javascript", "pnpm")
        .ok_or("javascript/lang.json names no pnpm command")?;
    let pnpm = dx_module_bazel::workspace_label(env.workspace, label)
        .map_err(|error| error.to_string())?;
    let argv = backend::pnpm_run_argv(
        &lock_tools::keep_analysis_state(request.bazel_head()),
        &pnpm,
        false,
        from,
        layout != PnpmLayout::Own,
        &command,
    );
    match env.runner.run(&argv, env.workspace, &backend::PNPM_ENV) {
        Ok(status) if status.code == Some(0i32) => Ok(true),
        Ok(status) if status.code == Some(1i32) => Ok(false),
        Ok(status) => Err(format!(
            "pnpm install --frozen-lockfile exited {}",
            lock_tools::exit_text(status.code)
        )),
        Err(error) => Err(format!("pnpm install --frozen-lockfile: {error}")),
    }
}

pub(super) fn seed_lock_builds(
    tree: &SourceTree,
    apply: bool,
    err: &mut dyn Write,
    wiring: &mut Wiring<'_>,
) -> Vec<String> {
    let workspace = tree.root();
    let mut unread_locks = Vec::new();
    let Ok(packages) = dependency_sets::unbuilt_lock_packages(tree) else {
        return unread_locks;
    };
    for package in packages {
        let dir = match package {
            Ok(dir) if dir == "." => continue,
            Ok(dir) => dir,
            Err(broken) => {
                let named = wiring.unread_manifest.as_ref().map(Location::file);
                if named.is_none() || named != broken.error.location().as_ref().map(Location::file)
                {
                    wiring.failed(err, unread("Cargo packages", &broken.error));
                }
                unread_locks.extend(broken.locks);
                continue;
            }
        };
        let build = format!("{dir}/BUILD.bazel");
        if !apply {
            wiring.pending(
                err,
                format!("would create {build}; run dx generate --apply"),
            );
        } else if let Err(error) = dx_atomic_fs::write_user_file(&workspace.join(&build), b"") {
            wiring.failed(err, format!("{build} not created: {error}"));
        } else {
            wiring.info(err, format!("wrote {build}"));
        }
    }
    unread_locks
}

pub(super) fn wire_cargo_members(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
) {
    let plan = match dx_adopt::plan_cargo_members(env.tree) {
        Ok(Some(plan)) => plan,
        Ok(None) => {
            wire_stale_cargo_lock(request, env, wiring);
            return;
        }
        Err(error) => {
            wiring.unread_manifest = error.location();
            wiring.failed(env.err, unread("Cargo workspace members", &error));
            return;
        }
    };
    let path = &plan.edit.path;
    for submodule in &plan.unchecked {
        wiring.failed(
            env.err,
            format!("{path} has members in {submodule}, a git submodule that is not checked out; run git submodule update --init {submodule}"),
        );
    }
    if plan.added.is_empty() && plan.gone.is_empty() {
        return;
    }
    let changes = [("add", &plan.added), ("drop", &plan.gone)]
        .into_iter()
        .filter(|change| !change.1.is_empty())
        .map(|(verb, dirs)| format!("{verb} {}", dirs.join(", ")))
        .collect::<Vec<_>>()
        .join("; ");
    if !request.applies() {
        wiring.pending(
            env.err,
            format!("{path} members are out of date: {changes}; run dx generate --apply"),
        );
        return;
    }
    match write_cargo_members(request, env, &plan.edit) {
        Ok(()) => wiring.info(env.err, format!("wrote {path} members: {changes}")),
        Err(detail) => wiring.failed(
            env.err,
            format!("{path} members not written ({changes}): {detail}"),
        ),
    }
}

fn wire_stale_cargo_lock(request: &GenerateRequest, env: &mut Env<'_>, wiring: &mut Wiring<'_>) {
    let lock = Ecosystem::Cargo.lockfile();
    match dx_adopt::cargo_lock_is_stale(env.tree) {
        Ok(false) => {}
        Ok(true) if !request.applies() => wiring.pending(
            env.err,
            format!("{lock} is out of step with the Cargo manifests; run dx generate --apply"),
        ),
        Ok(true) => {
            match cargo_update(request, env).and_then(|update| run_cargo_update(env, &update)) {
                Ok(()) => wiring.info(env.err, format!("wrote {lock}")),
                Err(detail) => wiring.failed(env.err, format!("{lock} not written: {detail}")),
            }
        }
        Err(error) => wiring.failed(env.err, unread(lock, &error)),
    }
}

fn write_cargo_members(
    request: &GenerateRequest,
    env: &Env<'_>,
    edit: &dx_adopt::ModuleEdit,
) -> Result<(), String> {
    let write = |change: &dx_adopt::ModuleEdit| {
        dx_adopt::write_module_edit(env.workspace, change).map_err(|error| error.to_string())
    };
    if !fs::metadata(env.workspace.join(Ecosystem::Cargo.lockfile()))
        .is_ok_and(|meta| meta.len() > 0)
    {
        return write(edit);
    }
    let update = cargo_update(request, env)?;
    write(edit)?;
    let locked = run_cargo_update(env, &update);
    if locked.is_err() {
        write(&dx_adopt::ModuleEdit {
            new: edit.old.clone(),
            old: edit.new.clone(),
            path: edit.path.clone(),
        })?;
    }
    locked
}

fn cargo_update(request: &GenerateRequest, env: &Env<'_>) -> Result<backend::CargoRun, String> {
    let closure = uv_tools::configured_cargo_closure(
        env.runner,
        env.query_runner,
        env.workspace,
        &request.bazel_startup_options,
    );
    let manifest = env.workspace.join(manifest_of(Ecosystem::Cargo));
    backend::cargo_workspace_update(manifest.display().to_string(), &closure)
        .map_err(|error| error.coded())
}

fn run_cargo_update(env: &Env<'_>, update: &backend::CargoRun) -> Result<(), String> {
    let lock = Ecosystem::Cargo.lockfile();
    match run_online(env, &update.0, &update.1) {
        Ok(status) if status.code == Some(0i32) => Ok(()),
        Ok(status) => Err(format!(
            "{lock}: cargo update --workspace exited {}",
            lock_tools::exit_text(status.code)
        )),
        Err(error) => Err(format!("{lock}: cargo update --workspace: {error}")),
    }
}

fn run_online(
    env: &Env<'_>,
    argv: &[String],
    extra: &[(String, String)],
) -> io::Result<dx_process::ChildStatus> {
    let host = common::windows_env();
    let network = common::network_env();
    let pairs: Vec<(&str, &str)> = extra
        .iter()
        .chain(&network)
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .chain(host.iter().map(|pair| (pair.0, pair.1.as_str())))
        .collect();
    env.runner.run_hermetic(argv, env.workspace, &pairs)
}

pub(super) fn wire_pnpm_settings(
    tree: &SourceTree,
    apply: bool,
    err: &mut dyn Write,
    wiring: &mut Wiring<'_>,
) {
    let workspace = tree.root();
    let settings = match dx_adopt::plan_pnpm_settings(tree) {
        Ok(settings) => settings,
        Err(error) => {
            wiring.failed(err, unread("pnpm settings", &error));
            return;
        }
    };
    for dx_adopt::PnpmSettings { path, text } in settings {
        if !apply {
            wiring.pending(
                err,
                format!("{path} does not say allowBuilds; run dx generate --apply"),
            );
            continue;
        }
        match dx_atomic_fs::write_user_file(&workspace.join(&path), text.as_bytes()) {
            Ok(()) => wiring.info(err, format!("wrote {path}")),
            Err(error) => wiring.failed(err, format!("{path} not created: {error}")),
        }
    }
}

fn written_lines(edits: &[dx_adopt::ModuleEdit]) -> Vec<String> {
    let dir = format!("{}/", dx_adopt::user_patches::DIR);
    let (patches, rest): (Vec<_>, Vec<_>) = edits.iter().partition(|edit| {
        edit.path.starts_with(&dir)
            && Path::new(&edit.path)
                .extension()
                .is_some_and(|extension| extension == "patch")
    });
    let mut lines: Vec<String> = rest
        .iter()
        .map(|edit| format!("wrote {}", edit.path))
        .collect();
    if !patches.is_empty() {
        lines.push(format!("wrote {} patch files to {dir}", patches.len()));
    }
    lines
}

pub(super) fn wire_user_patches(
    workspace: &Path,
    apply: bool,
    err: &mut dyn Write,
    wiring: &mut Wiring<'_>,
) {
    let plan = match dx_adopt::plan_user_patches(workspace) {
        Ok(plan) => plan,
        Err(error) => {
            wiring.failed(err, format!("rules_dx patches not wired: {error}"));
            return;
        }
    };
    for note in &plan.notes {
        wiring.info(err, note.clone());
    }
    if apply {
        if let Err(error) = dx_adopt::write_edits_or_create(workspace, &plan.edits) {
            wiring.failed(err, format!("rules_dx patches not wired: {error}"));
            return;
        }
        for line in written_lines(&plan.edits) {
            wiring.info(err, line);
        }
    } else {
        for edit in &plan.edits {
            wiring.pending(
                err,
                format!(
                    "{} does not match the rules_dx patches; run dx generate --apply",
                    edit.path
                ),
            );
        }
    }
    for path in &plan.removals {
        if !apply {
            wiring.pending(
                err,
                format!("{path} is not a rules_dx patch file any more; run dx generate --apply"),
            );
            continue;
        }
        match fs::remove_file(workspace.join(path)) {
            Ok(()) => wiring.info(err, format!("removed {path}")),
            Err(error) => wiring.failed(err, format!("{path} not removed: {error}")),
        }
    }
}

pub(super) fn lock_for(manifest: &str) -> &'static str {
    if manifest == manifest_of(Ecosystem::Cargo) {
        Ecosystem::Cargo.lockfile()
    } else if manifest == manifest_of(Ecosystem::Npm) {
        Ecosystem::Npm.lockfile()
    } else if let Some(lock) = resolver_hub(manifest).and_then(|hub| hub.lock.as_deref()) {
        lock
    } else {
        Ecosystem::Uv.lockfile()
    }
}

pub(super) fn resolver_hub(manifest: &str) -> Option<&'static dx_families::Hub> {
    dx_families::hubs()
        .iter()
        .find(|hub| hub.manifest == manifest && hub.resolver.is_some())
}

pub(super) fn seed_resolver_lock(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    hub: &dx_families::Hub,
    folder: &str,
) {
    let (Some(name), Some(resolver)) = (hub.lock.as_deref(), hub.resolver.as_deref()) else {
        return;
    };
    let (path, lock) = if folder.is_empty() {
        (env.workspace.to_path_buf(), name.to_owned())
    } else {
        (env.workspace.join(folder), format!("{folder}/{name}"))
    };
    let lock = lock.as_str();
    let Some(dir) = path.to_str() else {
        wiring.failed(env.err, format!("{lock} not created: non-UTF-8 path"));
        return;
    };
    let resolver = match dx_module_bazel::workspace_label(env.workspace, resolver) {
        Ok(label) => label,
        Err(error) => {
            wiring.failed(env.err, format!("{lock} not created: {error}"));
            return;
        }
    };
    let head = lock_tools::keep_analysis_state(request.bazel_head());
    if lock_tools::incompatible(env.query_runner, env.workspace, &head, &resolver) {
        wiring.info(
            env.err,
            format!("{lock} not created: {resolver} is incompatible with this platform"),
        );
        return;
    }
    if let Err(detail) = write_resolver_state(env, &head, hub, lock) {
        wiring.failed(env.err, format!("{lock} not written: {detail}"));
        return;
    }
    let argv = backend::resolver_run_argv(&head, &resolver, &["--dir", dir]);
    let run_env = backend::resolver_env(env.workspace, &head);
    let run_env_2: Vec<(&str, &str)> = run_env
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    let status = with_warnings(env, wiring, |env, sink| {
        let mut set_env = run_env_2.clone();
        set_env.extend(sink);
        env.runner.run(&argv, env.workspace, &set_env)
    });
    report_seed(env.workspace, env.err, wiring, lock, &hub.ecosystem, status);
}

pub(super) fn with_warnings<'tree, T>(
    env: &mut Env<'tree>,
    wiring: &mut Wiring<'_>,
    run: impl FnOnce(&mut Env<'tree>, Option<(&str, &str)>) -> T,
) -> T {
    let sink = OwnedDir::create(&std::env::temp_dir(), "dx-lock-warnings");
    let path = sink.as_ref().ok().map(|dir| dir.path().join("warnings"));
    let entry = path
        .as_deref()
        .and_then(Path::to_str)
        .map(|path| (dx_lock::WARNINGS_ENV, path));
    let out = run(env, entry);
    if let Err(error) = &sink {
        wiring.warn(env.err, format!("lock warnings not collected: {error}"));
    }
    let Some(path) = path else {
        return out;
    };
    match if_exists(fs::read_to_string(&path)) {
        Ok(text) => {
            for line in text.iter().flat_map(|text| text.lines()) {
                wiring.warn(env.err, line.to_owned());
            }
        }
        Err(error) => wiring.warn(env.err, format!("lock warnings not read: {error}")),
    }
    out
}

fn root_set(hub: &dx_families::Hub, ecosystem: Ecosystem, lock: &str) -> ResolvedSet {
    folder_set(hub, ecosystem, ".", lock)
}

fn folder_set(hub: &dx_families::Hub, ecosystem: Ecosystem, dir: &str, lock: &str) -> ResolvedSet {
    ResolvedSet {
        dir: dir.to_owned(),
        ecosystem,
        locks: vec![lock.to_owned()],
        manifests: vec![hub.manifest.clone()],
        name: hub.hub.clone(),
        repository: None,
        unread: None,
    }
}

pub(super) fn write_resolver_state(
    env: &Env<'_>,
    head: &dx_process::BazelHead,
    hub: &dx_families::Hub,
    lock: &str,
) -> Result<bool, String> {
    let (ecosystem, tool) = match hub.ecosystem.as_str() {
        name if name == Ecosystem::SwiftPm.name() => (Ecosystem::SwiftPm, "swift package resolve"),
        name if name == Ecosystem::Cpan.name() => (Ecosystem::Cpan, "carton install"),
        _ => return Ok(false),
    };
    let set = root_set(hub, ecosystem, lock);
    let run = if ecosystem == Ecosystem::Cpan {
        backend::plan_cpan_state(env.workspace, &set, head)
    } else {
        backend::plan_swift_state(env.workspace, &set, head)
    }
    .map_err(|error| error.coded())?;
    let pairs: Vec<(&str, &str)> = run
        .env
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    match env.runner.run(&run.argv, env.workspace, &pairs) {
        Ok(status) if status.code == Some(0i32) => Ok(true),
        Ok(status) => Err(format!(
            "{tool} exited {}; fix this, then run dx generate --apply again",
            lock_tools::exit_text(status.code)
        )),
        Err(error) => Err(format!("{tool}: {error}")),
    }
}

fn seed_flutter_lock(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    hub: &dx_families::Hub,
    folder: &str,
    lock: &str,
) {
    let set = folder_set(hub, Ecosystem::Pub, folder, lock);
    let head = lock_tools::keep_analysis_state(request.bazel_head());
    let run = match backend::plan_flutter_lock(env.workspace, &set, &head) {
        Ok(run) => run,
        Err(error) => {
            wiring.failed(env.err, format!("{lock} not created: {}", error.coded()));
            return;
        }
    };
    let pairs: Vec<(&str, &str)> = run
        .env
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    let status = env.runner.run(&run.argv, env.workspace, &pairs);
    report_seed(
        env.workspace,
        env.err,
        wiring,
        lock,
        "flutter pub get",
        status,
    );
}

pub(super) fn manifest_of(ecosystem: Ecosystem) -> &'static str {
    ecosystem.manifest_name()
}

pub(super) fn has_root_build(workspace: &Path) -> bool {
    dx_path::bazel_package::is_package_dir(workspace)
}

pub(super) fn seed_uv_lock(
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    closure: &UvClosure,
    dir: &str,
    lock: &str,
) {
    let from = if dir.is_empty() { "." } else { dir };
    let argv = match backend::uv_lock_argv(lock, from, closure, false, false) {
        Ok(argv) => argv,
        Err(error) => {
            wiring.failed(env.err, format!("{lock} not created: {}", error.coded()));
            return;
        }
    };
    let run = run_online(env, &argv, &[]);
    if run.as_ref().is_ok_and(|status| status.code != Some(0i32)) {
        let name = manifest_of(Ecosystem::Uv);
        let manifest = if dir.is_empty() {
            name.to_owned()
        } else {
            format!("{dir}/{name}")
        };
        if let Some(advice) = dependency_sets::python_advice(env.workspace, &[manifest]) {
            wiring.failed(
                env.err,
                format!("{lock} not written: {advice}, then run dx generate --apply again"),
            );
            return;
        }
    }
    report_seed(env.workspace, env.err, wiring, lock, "uv lock", run);
}

pub(super) fn seed_pnpm_lock(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    dir: &str,
    lock: &str,
) {
    let tool = dx_adopt::plan_pnpm_tool(env.tree).map(|plan| (plan.notes, plan.edit));
    wire(
        env.workspace,
        true,
        env.err,
        wiring,
        "the pnpm tool",
        "the pnpm tool",
        tool,
    );
    let path = if dir.is_empty() {
        env.workspace.to_path_buf()
    } else {
        env.workspace.join(dir)
    };
    let Some(from) = path.to_str() else {
        wiring.failed(env.err, format!("{lock} not created: non-UTF-8 path"));
        return;
    };
    let is_below_workspace = match dependency_sets::pnpm_layout(env.workspace, dir) {
        Ok(layout) => layout != PnpmLayout::Own,
        Err(error) => {
            wiring.failed(env.err, format!("{lock} not created: {error}"));
            return;
        }
    };
    let command = ["install".to_owned(), "--lockfile-only".to_owned()];
    let Some(pnpm) = lang_tool_label(env, wiring, lock, "javascript", "pnpm") else {
        return;
    };
    let argv = backend::pnpm_run_argv(
        &lock_tools::keep_analysis_state(request.bazel_head()),
        &pnpm,
        false,
        from,
        is_below_workspace,
        &command,
    );
    report_seed(
        env.workspace,
        env.err,
        wiring,
        lock,
        "pnpm install",
        env.runner.run(&argv, env.workspace, &backend::PNPM_ENV),
    );
}

pub(super) fn fill_cargo_lock(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    found: &UnlockedManifest,
    lock: &str,
) {
    let Some(label) = lang_tool_label(env, wiring, lock, "rust", "cargo") else {
        return;
    };
    let manifest = env.workspace.join(found.path());
    let argv = backend::cargo_run_argv(
        &lock_tools::keep_analysis_state(request.bazel_head()),
        &label,
        &manifest.display().to_string(),
        &["generate-lockfile"],
    );
    report_seed(
        env.workspace,
        env.err,
        wiring,
        lock,
        "cargo generate-lockfile",
        env.runner.run(&argv, env.workspace, &[]),
    );
}

fn lang_tool_label(
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    lock: &str,
    lang: &str,
    tool: &str,
) -> Option<String> {
    let Some(label) = dx_families::command(lang, tool) else {
        wiring.failed(
            env.err,
            format!("{lock} not written: {lang}/lang.json names no {tool} command"),
        );
        return None;
    };
    dx_module_bazel::workspace_label(env.workspace, label)
        .map_err(|error| wiring.failed(env.err, format!("{lock} not written: {error}")))
        .ok()
}

fn seed_go_sums(request: &GenerateRequest, env: &mut Env<'_>, wiring: &mut Wiring<'_>) {
    let Ok(plan) = dx_adopt::plan_lock_hubs(env.tree) else {
        return;
    };
    for dir in plan.unsummed {
        let lock = UnlockedManifest {
            dir,
            manifest: manifest_of(Ecosystem::Go),
        }
        .beside(Ecosystem::Go.lockfile());
        if !request.applies() {
            wiring.pending(
                env.err,
                format!("would create {lock}; run dx generate --apply"),
            );
            continue;
        }
        download_go_sum(request, env, wiring, &lock);
    }
    for stale in plan.stale_sums {
        let set = UnlockedManifest {
            dir: stale.dir,
            manifest: manifest_of(Ecosystem::Go),
        };
        let lock = set.beside(Ecosystem::Go.lockfile());
        if !request.applies() {
            let manifest = set.beside(set.manifest);
            wiring.pending(
                env.err,
                format!(
                    "{lock} has no line for {} {}, which {manifest} requires; run dx generate --apply",
                    stale.module, stale.version
                ),
            );
            continue;
        }
        download_go_sum(request, env, wiring, &lock);
    }
}

fn download_go_sum(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    lock: &str,
) {
    let Some(label) = lang_tool_label(env, wiring, lock, "go", "go") else {
        return;
    };
    let manifest = env.workspace.join(lock);
    let Some(folder) = manifest.parent().and_then(Path::to_str) else {
        wiring.failed(env.err, format!("{lock} not written: non-UTF-8 path"));
        return;
    };
    let argv = backend::resolver_run_argv(
        &lock_tools::keep_analysis_state(request.bazel_head()),
        &label,
        &["-C", folder, "mod", "download", "all"],
    );
    let status = env.runner.run(
        &argv,
        env.workspace,
        &[("GOTOOLCHAIN", "local"), ("GOWORK", "off")],
    );
    report_seed(
        env.workspace,
        env.err,
        wiring,
        lock,
        "go mod download all",
        status,
    );
    wiring.wrote();
}

pub(super) fn report_seed(
    workspace: &Path,
    err: &mut dyn Write,
    wiring: &mut Wiring<'_>,
    lock: &str,
    tool: &str,
    status: io::Result<dx_process::ChildStatus>,
) {
    let written = fs::metadata(workspace.join(lock)).is_ok_and(|meta| meta.len() > 0);
    match status {
        Ok(status_inner) if status_inner.code == Some(0i32) && written => {
            wiring.info(err, format!("wrote {lock}"));
        }
        Ok(status_inner) if status_inner.code == Some(0i32) => wiring.failed(
            err,
            format!("{lock} is still empty after {tool}; run dx generate --apply again"),
        ),
        Ok(status_inner) => wiring.failed(
            err,
            format!(
                "{lock} not written: {tool} exited {}; run dx generate --apply again",
                status_inner
                    .code
                    .map_or_else(|| "by signal".to_owned(), |code| code.to_string())
            ),
        ),
        Err(error) => wiring.failed(err, format!("{lock} not written: {tool}: {error}")),
    }
}

pub(super) fn wire(
    workspace: &Path,
    apply: bool,
    err: &mut dyn Write,
    wiring: &mut Wiring<'_>,
    what: &str,
    gain: &str,
    plan: Result<(Vec<String>, Option<dx_adopt::ModuleEdit>), dx_adopt::AdoptError>,
) {
    let (notes, edit) = match plan {
        Ok(plan_inner) => plan_inner,
        Err(error) => {
            wiring.failed(err, format!("{what} not wired: {error}"));
            return;
        }
    };
    for note in notes {
        wiring.info(err, note);
    }
    let Some(edit_2) = edit else {
        return;
    };
    if !apply {
        wiring.pending(
            err,
            format!("{} would gain {gain}; run dx generate --apply", edit_2.path),
        );
    } else if let Err(error) = dx_adopt::write_module_edit(workspace, &edit_2) {
        wiring.failed(err, format!("{what} not wired: {error}"));
    } else {
        wiring.info(err, format!("wrote {}", edit_2.path));
    }
}
