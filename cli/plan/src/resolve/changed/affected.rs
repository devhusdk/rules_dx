use core::iter;
use std::path::Path;
use std::thread;
use std::time::SystemTime;

use alloc::borrow::Cow;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;

use super::baseline::{Baseline, Comparison, main_mapping};
use super::scope::{
    adds_package, enclosing_package_all, is_build_input, is_starlark_module, new_package_scopes,
    package_all, push_loaders, push_widened, rdeps_scope, sets_package_features, unowned,
    valid_change_path, widen_impact,
};
use super::toolchains::{widen_reached_toolchains, widen_toolchain_users};
use super::types::{
    AffectedSelection, AspectWidening, Extensions, Fallback, Implicit, ROOT_LOCK, ROOT_MODULE,
    Toolchains, WidenedScope,
};
use super::users::Users;
use super::workspace_inputs::{
    ModuleInputCache, edited_build_targets, edits_only_targets, is_workspace_input,
    workspace_rc_files,
};
use crate::resolve::client_env::ClientEnv;
use crate::resolve::consumer_fixtures;
use crate::resolve::extension_scope::{self, Scope};
use crate::resolve::repo_watch::{WatchTable, Watches, read_watches};
use crate::resolve::rule_graph::{is_pattern, output_base};
use crate::resolve::{
    PackageCache, QueryFailure, QueryRunner, ResolveError, RuleDigests, RuleGraph,
    package_group_digests,
};
use dx_path::bazel_package::is_package_dir;
use dx_path::label::Label;

fn canonical_repo<'a>(label: &'a str, mapping: &'a BTreeMap<String, String>) -> Option<&'a str> {
    canonical_name(label.split_once("//")?.0, mapping)
}

fn canonical_name<'a>(repo: &'a str, mapping: &'a BTreeMap<String, String>) -> Option<&'a str> {
    match repo.strip_prefix("@@") {
        Some(canonical) => Some(canonical),
        None => match repo.strip_prefix('@')? {
            "" => Some(""),
            apparent => mapping.get(apparent).map(String::as_str),
        },
    }
}

fn watches(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Option<Rc<Watches>>, ResolveError> {
    let info = dx_process::settingless_argv(dx_process::SettinglessVerb::Info, startup_options);
    let head = info.split_last().map_or(&*info, |(_, head)| head);
    let found = output_base(runner, head, workspace).map_err(|error| {
        ResolveError::query(
            "info output_base",
            QueryFailure::Launch {
                detail: error.to_string(),
            },
        )
    })?;
    Ok(found.map(|output_base| read_watches(runner, &output_base, workspace)))
}

#[inline]
#[must_use]
pub fn fetched_repos(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    kept: WatchTable,
    since: SystemTime,
    env: &ClientEnv,
) -> WatchTable {
    let merged = match watches(workspace, runner, startup_options) {
        Ok(Some(found)) => found.merged_into(kept, since, &BTreeSet::new()),
        Ok(None) | Err(_) => Err(Box::new(kept)),
    };
    match merged {
        Ok(table) if !table.is_partial() => table,
        Ok(table) => table.partial(env),
        Err(table) => table.partial(env),
    }
}

#[inline]
#[must_use]
pub fn carried_repos(base: &Baseline, comparison: &Comparison) -> Option<WatchTable> {
    let table = base.fetched.clone()?;
    let paths = changed_paths(&comparison.changes);
    let mut touched = table.watchers(paths.iter().copied());
    touched.extend(comparison.repos.iter().cloned());
    let touched = table.with_dependents(touched);
    Some(table.touched(&touched))
}

#[inline]
pub fn unseen_env_repos(
    base: &Baseline,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    env: &ClientEnv,
) -> Option<BTreeSet<String>> {
    let known = base.fetched.as_ref();
    if known.is_some_and(|table| !table.unseen_env(env)) {
        return Some(BTreeSet::new());
    }
    let Some(found) = watches(workspace, runner, startup_options).ok()? else {
        return Some(BTreeSet::new());
    };
    let live = found.fetched()?;
    let readers = live
        .env_readers()
        .filter(|repo| !known.is_some_and(|table| table.knows(repo)))
        .cloned()
        .collect();
    Some(live.with_dependents(readers))
}

fn repo_mapping<'base>(
    base: Option<&'base Baseline>,
    loaded: &RuleGraph,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Cow<'base, BTreeMap<String, String>>, ResolveError> {
    if let Some(base) = base {
        return Ok(Cow::Borrowed(&base.module.mapping));
    }
    if loaded
        .external_labels()
        .all(|label| label.starts_with("@@"))
    {
        return Ok(Cow::Owned(BTreeMap::new()));
    }
    main_mapping(workspace, runner, startup_options, [])
        .map(Cow::Owned)
        .map_err(|error| {
            ResolveError::query(
                "mod dump_repo_mapping",
                QueryFailure::Output {
                    detail: error.to_string(),
                },
            )
        })
}

fn changed_paths(changes: &[dx_adopt::GitChange]) -> Vec<(&str, bool)> {
    changes
        .iter()
        .flat_map(|change| {
            let lists = change.kind != dx_adopt::ChangeKind::Modified;
            iter::once(change.path.as_str())
                .chain(change.from.as_deref())
                .map(move |path| (path, lists))
        })
        .collect()
}

fn package_of(scope: &str) -> Option<&str> {
    scope.strip_prefix("//")?.strip_suffix(":all")
}

type Loaders<'a> = BTreeMap<&'a String, &'a Vec<String>>;

fn widen_evaluated(
    users: &Users<'_>,
    loaders: &BTreeMap<String, Vec<String>>,
    rules: &RuleDigests,
    head_groups: impl FnOnce() -> Result<BTreeMap<String, String>, ResolveError>,
    widened: &mut Vec<WidenedScope>,
    aspect_widened: &mut Vec<AspectWidening>,
    targets: &mut Vec<String>,
) -> (Vec<String>, Vec<WidenedScope>) {
    let mut named = Vec::new();
    let (whole, compared): (Loaders<'_>, Loaders<'_>) = loaders.iter().partition(|entry| {
        rules.package_groups.is_none()
            || package_of(entry.0).is_none_or(|package| {
                users.graph.is_unloaded(package) || sets_package_features(users.workspace, package)
            })
    });
    let whole_packages: BTreeSet<&str> =
        whole.keys().filter_map(|scope| package_of(scope)).collect();
    targets.extend(users.graph.inputs_in(&whole_packages));
    let whole = push_loaders(widened, whole);
    let files: BTreeMap<&str, String> = compared
        .into_iter()
        .filter_map(|(scope, files)| Some((package_of(scope)?, files.join(", "))))
        .collect();
    let loads = |label: &str| {
        Label::parse(label)
            .and_then(|label| files.get(label.package))
            .map(|paths| format!(" after changes to {paths}"))
            .unwrap_or_default()
    };
    let mut changed = users
        .graph
        .evaluated_differently(&whole_packages, &rules.digests);
    for rule in &changed {
        if users.graph.has_rule(rule) || users.graph.has_digest(rule) {
            named.push(WidenedScope {
                scope: rule.clone(),
                reason: format!("evaluates differently{}", loads(rule)),
                repos: Vec::new(),
            });
        } else if rules.toolchains.contains(rule) {
            push_widened(
                widened,
                "//...".to_owned(),
                format!("toolchain {rule} is gone{}", loads(rule)),
            );
        } else {
            named.push(WidenedScope {
                scope: rule.clone(),
                reason: format!("is gone{}", loads(rule)),
                repos: Vec::new(),
            });
        }
    }
    if let Some(base) = rules.package_groups.as_ref() {
        match head_groups() {
            Ok(head) => {
                let outside = |group: &&String| {
                    Label::parse(group).is_some_and(|label| !whole_packages.contains(label.package))
                };
                let groups: BTreeSet<&String> = head
                    .iter()
                    .filter(|(group, digest)| outside(group) && base.get(*group) != Some(*digest))
                    .map(|entry| entry.0)
                    .chain(
                        base.keys()
                            .filter(|group| outside(group) && !head.contains_key(*group)),
                    )
                    .collect();
                for group in groups {
                    named.push(WidenedScope {
                        scope: group.clone(),
                        reason: format!("package group differs{}", loads(group)),
                        repos: Vec::new(),
                    });
                    changed.push(group.clone());
                }
            }
            Err(error) => push_widened(
                widened,
                "//...".to_owned(),
                format!("cannot list package groups: {error}"),
            ),
        }
    }
    users.widen_repo_users(
        &changed,
        "targets that evaluate differently",
        widened,
        aspect_widened,
        targets,
    );
    targets.extend(changed);
    (whole, named)
}

#[inline]
pub fn resolve_affected(
    comparison: &Comparison,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    aspect_labels: &[String],
    base: Option<&Baseline>,
    module_inputs: &ModuleInputCache,
) -> Result<AffectedSelection, ResolveError> {
    let workspace = module_inputs.workspace();
    let mut targets: Vec<String> = Vec::new();
    let mut widened: Vec<WidenedScope> = Vec::new();
    let mut aspect_widened: Vec<AspectWidening> = Vec::new();
    let mut evaluated_rules: Vec<WidenedScope> = Vec::new();
    let mut candidates: Vec<(String, String, Fallback)> = Vec::new();
    let mut edited: Vec<(String, String, BTreeSet<String>)> = Vec::new();
    let mut reshaped: Vec<(String, String)> = Vec::new();
    let mut bzl_paths: Vec<String> = Vec::new();
    let mut fixtures: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut rules_dx_root = None;
    let mut cache = PackageCache::default();
    let inputs = module_inputs.current();
    let repos = &comparison.repos;
    let rc_files = workspace_rc_files(workspace, startup_options);
    for change in &comparison.changes {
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
            if path == ROOT_MODULE || path == ROOT_LOCK || inputs.contains(&path) {
                match cache.file_label(workspace, &path, &path) {
                    Ok(label) => candidates.push((path, label, Fallback::Keep)),
                    Err(ResolveError::NotAPackage { scope: _scope }) => {}
                    Err(error) => return Err(error),
                }
                continue;
            }
            if is_workspace_input(&path, &rc_files, &comparison.settled_rc) {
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
                        for scope in new_package_scopes(&path, workspace, base) {
                            push_widened(&mut widened, scope, reason.clone());
                        }
                    } else if let Some(names) = edited_build_targets(&path, workspace, base) {
                        edited.push((path.clone(), label.clone(), names));
                    } else if base.is_some_and(|known| {
                        known.rules.is_some() && edits_only_targets(&path, workspace, known)
                    }) {
                        reshaped.push((path.clone(), label.clone()));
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
    let mut loaders = BTreeMap::new();
    let evaluated = base.and_then(|known| known.rules.as_ref());
    if !bzl_paths.is_empty() {
        let impact = if base.is_some() {
            dx_adopt::compared_bzl_impact(workspace, &bzl_paths, aspect_labels)
        } else {
            dx_adopt::bzl_impact(workspace, &bzl_paths, aspect_labels)
        };
        let found = widen_impact(
            impact,
            "",
            &mut widened,
            &mut aspect_widened,
            &mut extensions,
        );
        if evaluated.is_none() {
            let _whole = push_loaders(&mut widened, &found);
        }
        if base.is_some() {
            loaders = found;
        }
    }
    candidates.sort();
    candidates.dedup();
    let mut graph = None;
    let implicit = Implicit::new();
    let toolchains = Toolchains::default();
    let watched = (!comparison.changes.is_empty()
        && !widened.iter().any(|entry| entry.scope == "//..."))
    .then(|| changed_paths(&comparison.changes));
    let mut repos = repos.clone();
    let fetched = base
        .and_then(|base| base.fetched.as_ref())
        .filter(|table| !table.is_partial());
    let before = match (&watched, fetched) {
        (Some(paths), Some(table)) => {
            repos.extend(table.watchers(paths.iter().copied()));
            repos = table.with_dependents(repos);
            None
        }
        (Some(_), None) => watches(workspace, runner, startup_options)?,
        (None, _) => None,
    };
    if let (Some(paths), Some(before)) = (&watched, &before) {
        repos.extend(before.watchers(paths.iter().copied()));
        repos = before.table().with_dependents(repos);
    }
    let load = !candidates.is_empty()
        || !repos.is_empty()
        || !extensions.is_empty()
        || !fixtures.is_empty()
        || !loaders.is_empty();
    let no_mapping = BTreeMap::new();
    let apparent = base.map_or(&no_mapping, |base| &base.module.mapping);
    let unsure = !load
        && watched.is_some()
        && fetched.is_none()
        && !before.is_some_and(|before| {
            RuleGraph::kept_repos(workspace, runner, startup_options).is_some_and(|kept| {
                kept.iter().all(|repo| {
                    canonical_name(repo, apparent)
                        .is_some_and(|repo| repo.is_empty() || before.holds(repo))
                })
            })
        });
    if load || unsure {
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
        let after = match (&watched, fetched) {
            (Some(paths), None) => {
                let after = watches(workspace, runner, startup_options)?;
                if let Some(after) = &after {
                    repos.extend(after.watchers(paths.iter().copied()));
                }
                Some(after)
            }
            _ => None,
        };
        let mapping = if after.is_some() || !repos.is_empty() {
            repo_mapping(base, &loaded, workspace, runner, startup_options)?
        } else {
            Cow::Owned(BTreeMap::new())
        };
        let mut unknown = Vec::new();
        if let Some(after) = &after {
            let holds = |repo: &str| after.as_ref().is_some_and(|after| after.holds(repo));
            for label in loaded.external_labels() {
                match canonical_repo(label, &mapping) {
                    Some("") => {}
                    Some(repo) if holds(repo) => {}
                    Some(repo) => {
                        let _unknown = repos.insert(repo.to_owned());
                    }
                    None => unknown.push(label.to_owned()),
                }
            }
        }
        let repos = &repos;
        let users = Users {
            workspace,
            aspect_labels,
            graph: &loaded,
            implicit: &implicit,
            toolchains: &toolchains,
        };
        let mut compared_builds = false;
        for entry in &reshaped {
            let (path, label) = (&entry.0, &entry.1);
            let scope = package_all(label);
            let whole = evaluated.is_none_or(|rules| rules.package_groups.is_none())
                || package_of(&scope).is_none_or(|package| {
                    loaded.is_unloaded(package) || sets_package_features(workspace, package)
                });
            if whole {
                push_widened(&mut widened, scope, format!("build file {path}"));
            } else {
                loaders.entry(scope).or_default().push(path.clone());
                compared_builds = true;
            }
        }
        let whole = match evaluated
            .filter(|_| !bzl_paths.is_empty() || !repos.is_empty() || compared_builds)
        {
            Some(rules) => {
                let (whole, exact) = widen_evaluated(
                    &users,
                    &loaders,
                    rules,
                    || package_group_digests(workspace, runner, startup_options),
                    &mut widened,
                    &mut aspect_widened,
                    &mut targets,
                );
                evaluated_rules = exact;
                whole
            }
            None => loaders.keys().cloned().collect(),
        };
        users.widen_toolchain(&whole, "packages that load changed .bzl files");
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
            let hub = vec![scope.display()];
            widened.push(WidenedScope {
                scope: rdeps_scope(&hub),
                reason: format!("changed module extension {name} in {}", files.join(", ")),
                repos: hub,
            });
        }
        if !repos.is_empty() || !unknown.is_empty() {
            let mut scope: Vec<String> = repos.iter().map(|repo| format!("@@{repo}")).collect();
            scope.extend(unknown.iter().cloned());
            let seeds: Vec<String> = loaded
                .external_labels()
                .filter(|label| {
                    canonical_repo(label, &mapping).is_some_and(|repo| repos.contains(repo))
                })
                .map(str::to_owned)
                .chain(unknown)
                .collect::<BTreeSet<String>>()
                .into_iter()
                .collect();
            users.widen_repo_users(
                &seeds,
                "changed external repos",
                &mut widened,
                &mut aspect_widened,
                &mut targets,
            );
            targets.extend(seeds);
            widened.push(WidenedScope {
                scope: rdeps_scope(&scope),
                reason: "changed external repos".to_owned(),
                repos: scope,
            });
        }
        if let Some(base) = base.filter(|_| !repos.is_empty()) {
            widen_toolchain_users(
                repos,
                base,
                &users,
                runner,
                startup_options,
                &mut widened,
                &mut targets,
            );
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
            toolchains: &toolchains,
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
    if let Some(loaded) = graph.as_ref() {
        widen_reached_toolchains(
            toolchains.take(),
            loaded,
            workspace,
            runner,
            startup_options,
            &mut widened,
            &mut targets,
        );
    }
    let wildcards: BTreeSet<&str> = widened
        .iter()
        .filter(|entry| entry.repos.is_empty())
        .map(|entry| entry.scope.as_str())
        .collect();
    let exact: BTreeSet<String> = targets
        .iter()
        .filter(|target| is_pattern(target) && !wildcards.contains(target.as_str()))
        .cloned()
        .collect();
    widened.extend(evaluated_rules);
    widened.sort_by(|left, right| {
        left.scope
            .cmp(&right.scope)
            .then_with(|| left.reason.cmp(&right.reason))
    });
    widened.dedup_by(|next, current| next.scope == current.scope && next.reason == current.reason);
    targets.extend(
        widened
            .iter()
            .filter(|entry| entry.repos.is_empty())
            .map(|entry| entry.scope.clone()),
    );
    targets.sort();
    targets.dedup();
    Ok(AffectedSelection {
        aspect_widened,
        exact,
        graph,
        targets,
        widened,
    })
}
