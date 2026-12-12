use std::path::Path;
use std::thread;

use alloc::collections::{BTreeMap, BTreeSet};

use super::module_change::{lock_change, lock_repos, module_change};
use super::scope::{
    adds_package, enclosing_package_all, is_build_input, is_starlark_module, new_package_scopes,
    package_all, push_widened, rdeps_scope, unowned, valid_change_path, widen_impact,
};
use super::types::{
    AffectedSelection, AspectWidening, Extensions, Fallback, Implicit, ROOT_LOCK, ROOT_MODULE,
    WidenedScope,
};
use super::users::Users;
use super::workspace_inputs::{
    edited_build_targets, is_lock_input, is_workspace_input, is_workspace_rc, module_inputs_of,
    rc_keeps_builds, workspace_rc_files,
};
use crate::resolve::consumer_fixtures;
use crate::resolve::extension_scope::{self, Scope};
use crate::resolve::lock_inputs::{self, LockChange};
use crate::resolve::module_inputs;
use crate::resolve::{PackageCache, QueryRunner, ResolveError, RuleGraph};
use dx_path::bazel_package::is_package_dir;
use dx_path::label::Label;

#[inline]
pub fn resolve_affected(
    changes: &[dx_adopt::GitChange],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    aspect_labels: &[String],
    base: Option<(&Path, &str)>,
) -> Result<AffectedSelection, ResolveError> {
    let mut targets: Vec<String> = Vec::new();
    let mut widened: Vec<WidenedScope> = Vec::new();
    let mut aspect_widened: Vec<AspectWidening> = Vec::new();
    let mut candidates: Vec<(String, String, Fallback)> = Vec::new();
    let mut edited: Vec<(String, String, BTreeSet<String>)> = Vec::new();
    let mut bzl_paths: Vec<String> = Vec::new();
    let mut lock_paths: Vec<String> = Vec::new();
    let mut module_paths: Vec<String> = Vec::new();
    let mut fixtures: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut rules_dx_root = None;
    let mut cache = PackageCache::default();
    let (hubs, inputs) = module_inputs_of(workspace);
    let rc_files = workspace_rc_files(workspace, startup_options);
    for change in changes {
        let mut paths = vec![change.path.clone()];
        if let Some(ref from) = change.from {
            paths.push(from.clone());
        }
        for path in paths {
            valid_change_path(&path)?;
            let langs = consumer_fixtures::languages(workspace, &path);
            if !langs.is_empty()
                && *rules_dx_root.get_or_insert_with(|| dx_adopt::is_rules_dx_root(workspace))
            {
                for lang in langs {
                    fixtures.entry(lang).or_default().push(path.clone());
                }
                continue;
            }
            if is_lock_input(&path, &hubs) {
                lock_paths.push(path);
                continue;
            }
            if path == ROOT_MODULE || path == ROOT_LOCK || inputs.routed.contains(&path) {
                module_paths.push(path);
                continue;
            }
            if is_workspace_rc(&path, &rc_files) && rc_keeps_builds(&path, workspace, runner, base)
            {
                match cache.file_label(workspace, &path, &path) {
                    Ok(label) => candidates.push((path, label, Fallback::Keep)),
                    Err(ResolveError::NotAPackage { scope: _scope }) => {}
                    Err(error) => return Err(error),
                }
                continue;
            }
            if is_workspace_input(&path, &rc_files) || inputs.contains(&path) {
                push_widened(
                    &mut widened,
                    "//...".to_owned(),
                    format!("workspace input {path}"),
                );
                continue;
            }
            let bzl = is_starlark_module(&path);
            if bzl {
                bzl_paths.push(path.clone());
                if !workspace.join(&path).is_file() {
                    continue;
                }
            }
            if !workspace.join(&path).is_file() && !workspace.join(&path).is_dir() {
                let reason = if change.kind == dx_adopt::ChangeKind::Deleted {
                    format!("deleted {path}")
                } else if change.from.as_deref() == Some(path.as_str()) {
                    format!("renamed from {path}")
                } else {
                    format!("removed {path}")
                };
                if is_build_input(&path) {
                    let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
                    if is_package_dir(&workspace.join(dir)) {
                        push_widened(&mut widened, format!("//{dir}:all"), reason);
                    } else if let Some(scope) = enclosing_package_all(workspace, dir) {
                        push_widened(&mut widened, scope, reason);
                    }
                    continue;
                }
                match cache.file_label(workspace, &path, &path) {
                    Ok(label) => {
                        let scope = package_all(&label);
                        candidates.push((path, label, Fallback::Package { scope, reason }));
                    }
                    Err(ResolveError::NotAPackage { scope: _scope }) => {}
                    Err(error) => return Err(error),
                }
                continue;
            }
            match cache.file_label(workspace, &path, &path) {
                Ok(label) if is_build_input(&path) => {
                    if adds_package(change, &path) {
                        let reason = format!("new package {path}");
                        for scope in new_package_scopes(&path, workspace, runner, base) {
                            push_widened(&mut widened, scope, reason.clone());
                        }
                    } else if let Some(names) = edited_build_targets(&path, workspace, runner, base)
                    {
                        edited.push((path.clone(), label.clone(), names));
                    } else {
                        push_widened(
                            &mut widened,
                            package_all(&label),
                            format!("build file {path}"),
                        );
                    }
                    candidates.push((path, label, Fallback::Keep));
                }
                Ok(label) => candidates.push((path, label, Fallback::Keep)),
                Err(ResolveError::NotAPackage { scope: _scope }) => {}
                Err(error) => return Err(error),
            }
        }
    }
    bzl_paths.sort_unstable();
    bzl_paths.dedup();
    let mut extensions = Extensions::new();
    if !bzl_paths.is_empty() {
        let impact = dx_adopt::bzl_impact(workspace, &bzl_paths, aspect_labels);
        widen_impact(
            impact,
            "",
            &mut widened,
            &mut aspect_widened,
            &mut extensions,
        );
    }
    lock_paths.sort_unstable();
    lock_paths.dedup();
    let mut narrowed: Vec<(String, Vec<(String, LockChange)>)> = Vec::new();
    for path in lock_paths {
        match lock_change(&path, &hubs, workspace, runner, base) {
            Err(reason) => push_widened(
                &mut widened,
                "//...".to_owned(),
                reason.message().to_owned(),
            ),
            Ok(narrowing) => {
                let readers = inputs.readers.get(&path).cloned().unwrap_or_default();
                let repos = match lock_repos(&path, &readers, workspace, runner, startup_options) {
                    Ok(repos) => repos,
                    Err(reason) => {
                        push_widened(
                            &mut widened,
                            "//...".to_owned(),
                            reason.message().to_owned(),
                        );
                        continue;
                    }
                };
                let impact = dx_adopt::repo_impact(workspace, &repos, aspect_labels);
                widen_impact(
                    impact,
                    "@",
                    &mut widened,
                    &mut aspect_widened,
                    &mut extensions,
                );
                match cache.file_label(workspace, &path, &path) {
                    Ok(label) => candidates.push((path.clone(), label, Fallback::Keep)),
                    Err(ResolveError::NotAPackage { scope: _scope }) => {}
                    Err(error) => return Err(error),
                }
                narrowed.push((path, narrowing));
            }
        }
    }
    module_paths.sort_unstable();
    module_paths.dedup();
    let mut update = None;
    if !module_paths.is_empty() {
        match module_change(&module_paths, workspace, runner, base, startup_options) {
            Err(reason) => push_widened(
                &mut widened,
                "//...".to_owned(),
                reason.message().to_owned(),
            ),
            Ok(found) => {
                let impact = dx_adopt::repo_impact(workspace, &found.loads, aspect_labels);
                widen_impact(
                    impact,
                    "@",
                    &mut widened,
                    &mut aspect_widened,
                    &mut extensions,
                );
                for path in module_paths
                    .iter()
                    .filter(|path| *path != ROOT_MODULE && *path != ROOT_LOCK)
                {
                    match cache.file_label(workspace, path, path) {
                        Ok(label) => candidates.push((path.clone(), label, Fallback::Keep)),
                        Err(ResolveError::NotAPackage { scope: _scope }) => {}
                        Err(error) => return Err(error),
                    }
                }
                update = Some(found)
                    .filter(|found| !found.modules.is_empty() || !found.scopes.is_empty());
            }
        }
    }
    candidates.sort();
    candidates.dedup();
    let mut graph = None;
    let implicit = Implicit::new();
    if !candidates.is_empty()
        || !narrowed.is_empty()
        || update.is_some()
        || !extensions.is_empty()
        || !fixtures.is_empty()
    {
        let snapshot = dx_adopt::FileSnapshot::handle();
        let loaded = thread::scope(|scope| {
            let _warm = scope.spawn(|| {
                let _entered = snapshot.enter();
                Users::implicit_of(&implicit, workspace, aspect_labels)
            });
            RuleGraph::load(workspace, runner, startup_options)
        })?;
        loaded.require_loaded(candidates.iter().map(|entry| {
            let label = &entry.1;
            label.as_str()
        }))?;
        let users = Users {
            workspace,
            aspect_labels,
            graph: &loaded,
            implicit: &implicit,
        };
        for entry in &edited {
            let (path, label, names) = (&entry.0, &entry.1, &entry.2);
            let package = Label::parse(label).map_or("", |label| label.package);
            let seeds = loaded.declared_by(package, names);
            users.widen_repo_users(
                &seeds,
                &format!("changed targets in {path}"),
                &mut widened,
                &mut aspect_widened,
                &mut targets,
            );
            targets.extend(seeds);
        }
        for (name, files) in &extensions {
            let scope = Scope::extension(extension_scope::ROOT, name);
            let seeds =
                extension_scope::seeds(loaded.external_inputs(), &BTreeSet::from([scope.clone()]));
            let files: Vec<&str> = files.iter().map(String::as_str).collect();
            users.widen_repo_users(
                &seeds,
                &format!("repos of module extension {name}"),
                &mut widened,
                &mut aspect_widened,
                &mut targets,
            );
            targets.extend(seeds);
            let repos = vec![scope.display()];
            widened.push(WidenedScope {
                scope: rdeps_scope(&repos),
                reason: format!("changed module extension {name} in {}", files.join(", ")),
                repos,
            });
        }
        if let Some(ref update) = update {
            let mut seeds = if update.modules.is_empty() {
                Vec::new()
            } else {
                module_inputs::module_seeds(loaded.external_inputs(), &update.modules)
            };
            seeds.extend(extension_scope::seeds(
                loaded.external_inputs(),
                &update.scopes,
            ));
            users.widen_repo_users(
                &seeds,
                &format!("changed modules in {}", update.path),
                &mut widened,
                &mut aspect_widened,
                &mut targets,
            );
            targets.extend(seeds);
            let repos: Vec<String> = update
                .modules
                .iter()
                .map(|module| format!("@{module}"))
                .chain(update.scopes.iter().map(Scope::display))
                .collect();
            widened.push(WidenedScope {
                scope: rdeps_scope(&repos),
                reason: format!("changed modules in {}", update.path),
                repos,
            });
        }
        let gem_hubs: BTreeSet<&String> = hubs
            .iter()
            .filter(|hub| hub.gems)
            .map(|hub| &hub.name)
            .collect();
        for slot in &narrowed {
            let (path, locks) = (&slot.0, &slot.1);
            let mut repos: BTreeSet<String> = BTreeSet::new();
            let mut seeds: Vec<String> = Vec::new();
            let go_changed = locks.iter().any(|pair| pair.1.go);
            for entry in locks {
                let (hub, change) = (&entry.0, &entry.1);
                let LockChange {
                    ref crates,
                    ref pip,
                    ref maven,
                    ref go,
                    ref npm,
                } = *change;
                if gem_hubs.contains(hub) {
                    seeds.extend(lock_inputs::gem_seeds(loaded.external_inputs(), hub));
                    repos.extend(crates.keys().map(|name| format!("@{hub}//:{name}")));
                    continue;
                }
                if *maven {
                    seeds.extend(lock_inputs::maven_seeds(
                        loaded.external_inputs(),
                        hub,
                        crates,
                    ));
                    repos.extend(crates.keys().map(|name| format!("@{hub}//:{name}")));
                    continue;
                }
                if *pip {
                    seeds.extend(lock_inputs::pip_seeds(
                        loaded.external_inputs(),
                        hub,
                        crates,
                    ));
                    repos.extend(crates.keys().map(|name| format!("@{hub}//{name}")));
                    continue;
                }
                if *npm {
                    seeds.extend(lock_inputs::npm_seeds(
                        loaded.external_inputs(),
                        hub,
                        crates,
                    ));
                    repos.extend(crates.keys().map(|name| format!("@{hub}//{name}")));
                    continue;
                }
                if *go {
                    seeds.extend(lock_inputs::go_seeds(loaded.external_inputs(), hub));
                    repos.extend([format!("@@*+{hub}+*")]);
                    continue;
                }
                seeds.extend(lock_inputs::seeds(loaded.external_inputs(), hub, crates));
                repos.extend(crates.keys().map(|name| format!("@{hub}//{name}")));
            }
            users.widen_repo_users(
                &seeds,
                &format!("changed crates in {path}"),
                &mut widened,
                &mut aspect_widened,
                &mut targets,
            );
            targets.extend(seeds);
            if !repos.is_empty() {
                let repos: Vec<String> = repos.into_iter().collect();
                widened.push(WidenedScope {
                    scope: rdeps_scope(&repos),
                    reason: if go_changed {
                        format!("changed Go modules in {path}")
                    } else {
                        format!("changed crates in {path}")
                    },
                    repos,
                });
            }
        }
        for (lang, paths) in &mut fixtures {
            paths.sort_unstable();
            paths.dedup();
            let what = format!("consumer fixture {}", paths.join(", "));
            let seeds = consumer_fixtures::seeds(loaded.external_labels(), lang);
            if seeds.is_empty() {
                push_widened(
                    &mut widened,
                    "//...".to_owned(),
                    format!("{what}, and no rule reads its snapshot"),
                );
                continue;
            }
            users.widen_repo_users(
                &seeds,
                &what,
                &mut widened,
                &mut aspect_widened,
                &mut targets,
            );
            targets.extend(seeds.iter().cloned());
            widened.push(WidenedScope {
                scope: rdeps_scope(&seeds),
                reason: what,
                repos: seeds,
            });
        }
        graph = Some(loaded);
    }
    if let Some(loaded) = graph.as_ref().filter(|_| !candidates.is_empty()) {
        let labels: Vec<String> = candidates
            .iter()
            .map(|entry| {
                let label = &entry.1;
                label.clone()
            })
            .collect();
        let owners = loaded.owners_of(&labels);
        let users = Users {
            workspace,
            aspect_labels,
            graph: loaded,
            implicit: &implicit,
        };
        users.widen_implicit_users(
            &labels,
            &owners,
            &mut widened,
            &mut aspect_widened,
            &mut targets,
        );
        if owners.is_empty() {
            for entry in &candidates {
                if let Some((scope, reason)) = unowned(loaded, &entry.2) {
                    push_widened(&mut widened, scope, reason);
                }
            }
        } else if candidates.len() == 1 {
            targets.extend(owners);
        } else {
            let sources = loaded.inputs_of(&owners);
            for entry in &candidates {
                let (label, fallback) = (&entry.1, &entry.2);
                if sources.contains(label.as_str()) {
                    continue;
                }
                if let Some((scope, reason)) = unowned(loaded, fallback) {
                    push_widened(&mut widened, scope, reason);
                }
            }
            targets.extend(owners);
        }
    }
    targets.sort();
    targets.dedup();
    widened.sort_by(|left, right| {
        left.scope
            .cmp(&right.scope)
            .then_with(|| left.reason.cmp(&right.reason))
    });
    widened.dedup_by(|next, current| next.scope == current.scope && next.reason == current.reason);
    for widened_scope in widened.iter().filter(|entry| entry.repos.is_empty()) {
        if !targets.contains(&widened_scope.scope) {
            targets.push(widened_scope.scope.clone());
        }
    }
    targets.sort();
    targets.dedup();
    Ok(AffectedSelection {
        aspect_widened,
        graph,
        targets,
        widened,
    })
}
