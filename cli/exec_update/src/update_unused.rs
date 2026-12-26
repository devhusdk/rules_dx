use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::{self, Display, Formatter};
use core::mem;
use dx_adopt::dependency_sets::{
    self, Ecosystem, HexBackend, ResolvedSet, ResolvedTarget, Selection, cargo_fetch_repository,
    hex_backend,
};
use dx_atomic_fs::path_io::if_exists;
use dx_depcheck::{DeclaredDep, Origin, WorkspaceCrate};
use dx_ecosystems::Language;
use dx_error::notice::NoticeCode;
use dx_error::{DxError, Location};
use dx_exec_core::common::{check_stdout_write, emit_built};
use dx_lockfiles::pnpm::Doubt;
use dx_module_bazel::{MODULE_BAZEL, ModuleFile};
use dx_output::{NoticeEvent, notice_event};
use dx_path::label::Label;
use dx_path::posix;
use dx_plan::resolve::QueryRunner;
use std::fs;
use std::io::Write;
use std::path::Path;

use crate::update_graph::{Graph, package_link};
use crate::update_outdated::{invalid_module, module_files, named_module_files};
use crate::update_peers::{Peers, Suspect};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Unused {
    pub label: Option<String>,
    pub line: usize,
    pub manifest: String,
    pub name: String,
    pub set: String,
    pub source: Source,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Source {
    Manifest(Language),
    Maven(String),
}

impl Source {
    fn of(set: &ResolvedSet, language: Language) -> Self {
        if set.ecosystem == Ecosystem::Maven
            && let Some(ref repository) = set.repository
        {
            Self::Maven(repository.clone())
        } else {
            Self::Manifest(language)
        }
    }
}

#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Findings {
    pub unchecked: Vec<Unchecked>,
    pub unused: Vec<Unused>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Unchecked {
    pub manifest: String,
    pub reason: Lacking,
    pub set: String,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Lacking {
    Hub,
    Label {
        line: usize,
        name: String,
    },
    LockEntry {
        doubt: Doubt,
        line: usize,
        name: String,
    },
    Peer {
        doubt: Doubt,
        line: usize,
        name: String,
        user: String,
        user_manifest: String,
    },
    Targets,
}

const fn cause(doubt: Doubt) -> &'static str {
    match doubt {
        Doubt::Hook => "maybe because a pnpmfile hook removes it",
        Doubt::PatternOrder => {
            "and it matches both a pattern and a `!` pattern in ignoredOptionalDependencies"
        }
        Doubt::WorkspaceLink => {
            "maybe because pnpm links it to a workspace package and excludeLinksFromLockfile is on"
        }
    }
}

impl Display for Unchecked {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let Self {
            ref manifest,
            ref reason,
            ref set,
        } = *self;
        match *reason {
            Lacking::Hub => write!(f, "{set}: {manifest}: its packages have no Bazel labels"),
            Lacking::Label { ref line, ref name } => write!(
                f,
                "{set}: {name} (declared in {manifest}:{line}): it has no label in the hub"
            ),
            Lacking::LockEntry {
                ref doubt,
                ref line,
                ref name,
            } => write!(
                f,
                "{set}: {name} (declared in {manifest}:{line}): the lock has no entry for it, {}",
                cause(*doubt)
            ),
            Lacking::Peer {
                ref doubt,
                ref line,
                ref name,
                ref user,
                ref user_manifest,
            } => write!(
                f,
                "{set}: {name} (declared in {manifest}:{line}): {user} (declared in {user_manifest}) may need it, but the lock has no entry for {user}, {}",
                cause(*doubt)
            ),
            Lacking::Targets => match manifest_dir(manifest) {
                "" => write!(f, "{set}: {manifest}: no targets in the workspace"),
                dir => write!(f, "{set}: {manifest}: no targets under {dir}"),
            },
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Missing {
    pub name: String,
    pub set: String,
    pub via: Via,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Via {
    Import { file: String, line: usize },
    Label(String),
}

impl Via {
    fn describe(&self) -> String {
        match *self {
            Self::Import { ref file, ref line } => format!("imported in {file}:{line}"),
            Self::Label(ref label) => format!("used by {label}"),
        }
    }
}

fn depcheck_language(set: &ResolvedSet) -> Result<Option<Language>, DxError> {
    let prefer = match (
        set.ecosystem,
        hex_backend(set)
            .map_err(|error| DxError::failure(error.to_string()).with_location(error.location()))?,
    ) {
        (Ecosystem::Hex, Some(HexBackend::Rebar3)) => Some(Language::Erlang),
        _ => None,
    };
    Ok(Language::of_ecosystem(set.ecosystem, prefer))
}

fn crate_name(label: &str) -> Option<String> {
    let parsed = Label::parse(label)?;
    let _unused1 = parsed.repo_name()?;
    let target = parsed.name;
    let semver = |text: &str| {
        let core = text.split(['-', '+']).next().unwrap_or("");
        let parts: Vec<&str> = core.split('.').collect();
        parts.len() == 3
            && parts
                .iter()
                .all(|part| !part.is_empty() && part.bytes().all(|second| second.is_ascii_digit()))
    };
    let target_next = target.split_once("__").map_or(target, |(krate, _)| krate);
    let name = target_next
        .match_indices('-')
        .find_map(|(at, _)| {
            let (name, rest) = target_next.split_at_checked(at)?;
            semver(rest.strip_prefix('-')?).then_some(name)
        })
        .unwrap_or(target_next);
    (!name.is_empty()).then(|| name.to_owned())
}

fn uv_hub(modules: &[(String, ModuleFile)], manifest: &str) -> Result<Option<String>, DxError> {
    let mut found = None;
    for (path, module) in modules {
        let projects = module
            .uv_projects()
            .map_err(|error| invalid_module(path, &error))?;
        found = found.or_else(|| {
            projects
                .iter()
                .find(|project| {
                    dx_module_bazel::label_path(project.pyproject)
                        .is_ok_and(|path_value| path_value == manifest)
                })
                .map(|project| project.hub_name.to_owned())
        });
    }
    Ok(found)
}

fn nuget_hubs(workspace: &Path, set: &ResolvedSet) -> Result<Vec<String>, DxError> {
    let Some(lock) = set.locks.iter().find(|lock| lock.ends_with(".lock.json")) else {
        return Ok(Vec::new());
    };
    let Some(text) = if_exists(fs::read_to_string(workspace.join(lock))).map_err(|error| {
        DxError::from_io(format!("read {lock}: {error}"), &error)
            .with_location(Some(Location::new(lock.as_str())))
    })?
    else {
        return Ok(Vec::new());
    };
    let root: serde_json::Value = serde_json::from_str(&text).map_err(|error| {
        DxError::failure(format!("read {lock}: {error}")).with_location(Some(
            Location::new(lock.as_str()).with_line(Some(error.line())),
        ))
    })?;
    let Some(groups) = root.get("groups").and_then(serde_json::Value::as_object) else {
        return Ok(Vec::new());
    };
    Ok(groups
        .keys()
        .map(|group| {
            if group == "main" {
                format!("@{}", set.name)
            } else {
                format!("@{}.{group}", set.name)
            }
        })
        .collect())
}

fn label_key(label: &str) -> Option<String> {
    let Label {
        package,
        name,
        repo: _repo,
        relative: _relative,
    } = Label::parse(label).filter(|parsed| !parsed.relative)?;
    if package.is_empty() {
        return Some(format!(":{name}"));
    }
    if package.rsplit('/').next() == Some(name) {
        return Some(package.to_owned());
    }
    Some(format!("{package}:{name}"))
}

pub(super) fn manifest_dir(manifest: &str) -> &str {
    manifest.rsplit_once('/').map_or("", |(dir, _)| dir)
}

enum Hub {
    Absent,
    Labels { repo: Option<String>, scope: String },
    Links,
    Scanned,
}

impl Hub {
    fn whole(repo: Option<String>) -> Self {
        repo.map_or(Self::Absent, |name| Self::Labels {
            scope: format!("@{name}//..."),
            repo: Some(format!("@{name}")),
        })
    }
}

fn hub_of(workspace: &Path, set: &ResolvedSet, manifest: &str) -> Result<Hub, DxError> {
    Ok(match set.ecosystem {
        Ecosystem::Cargo => Hub::whole(
            cargo_fetch_repository(workspace, set).map_err(|error| DxError::from(&error))?,
        ),
        Ecosystem::Maven => set
            .repository
            .as_deref()
            .map_or(Hub::Absent, |hub| Hub::Labels {
                repo: Some(format!("@{hub}")),
                scope: format!("@{hub}//:*"),
            }),
        Ecosystem::Uv => Hub::whole(uv_hub(&named_module_files(workspace)?, manifest)?),
        Ecosystem::Npm => Hub::Links,
        Ecosystem::Nuget => {
            let hubs = nuget_hubs(workspace, set)?;
            if hubs.is_empty() {
                Hub::Absent
            } else {
                Hub::Labels {
                    scope: hubs
                        .iter()
                        .map(|hub| format!("{hub}//..."))
                        .collect::<Vec<_>>()
                        .join(" + "),
                    repo: <[String; 1]>::try_from(hubs).ok().map(|[hub]| hub),
                }
            }
        }
        Ecosystem::Bazel
        | Ecosystem::Ruby
        | Ecosystem::PowerShell
        | Ecosystem::Go
        | Ecosystem::Cpan
        | Ecosystem::Pub
        | Ecosystem::Julia
        | Ecosystem::Hex
        | Ecosystem::Composer
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible
        | Ecosystem::Bicep => Hub::Scanned,
    })
}

fn hub_labels(
    ecosystem: Ecosystem,
    scope: &str,
    graph: &Graph<'_>,
) -> Result<Vec<(String, String)>, DxError> {
    Ok(graph
        .labels(scope)?
        .into_iter()
        .filter_map(|label| {
            let key = if ecosystem == Ecosystem::Cargo {
                format!(":{}", crate_name(&label)?)
            } else {
                label_key(&label)?
            };
            Some((key, label))
        })
        .collect())
}

fn maven_declared(module: &ModuleFile, repository: &str) -> Result<Vec<DeclaredDep>, DxError> {
    let mut out = Vec::new();
    let artifacts = module
        .maven_artifacts_of(repository)
        .map_err(|error| invalid_module(MODULE_BAZEL, &error))?;
    for artifact in artifacts {
        let mut parts = artifact.value.split(':');
        let (Some(group), Some(name)) = (parts.next(), parts.next()) else {
            continue;
        };
        let line = module
            .source()
            .bytes()
            .take(artifact.span.start)
            .filter(|byte| *byte == b'\n')
            .count()
            + 1;
        let coordinate = format!("{group}:{name}");
        out.push(DeclaredDep {
            name: coordinate.clone(),
            hub: coordinate,
            line,
            origin: Origin::Registry,
        });
    }
    Ok(out)
}

pub(super) fn maven_artifacts(
    text: &str,
    repository: &str,
) -> Option<BTreeMap<String, Vec<String>>> {
    let module = ModuleFile::parse(text).ok()?;
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for artifact in module.maven_artifacts_of(repository).ok()? {
        let mut parts = artifact.value.split(':');
        if let (Some(group), Some(name)) = (parts.next(), parts.next()) {
            found
                .entry(format!("{group}:{name}"))
                .or_default()
                .push(artifact.value.clone());
        }
    }
    Some(found)
}

fn underscored(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect()
}

fn dep_keys(ecosystem: Ecosystem, dep: &DeclaredDep) -> Vec<String> {
    match ecosystem {
        Ecosystem::Cargo => vec![
            format!(":{}", dep.hub),
            format!(":{}", dep.hub.replace('-', "_")),
            format!(":{}", dep.hub.replace('_', "-")),
        ],
        Ecosystem::Uv => vec![dx_depcheck::normalize_py(&dep.hub)],
        Ecosystem::Maven => vec![format!(":{}", underscored(&dep.hub))],
        Ecosystem::Nuget => vec![dep.hub.to_lowercase()],
        Ecosystem::Bazel
        | Ecosystem::Npm
        | Ecosystem::Ruby
        | Ecosystem::PowerShell
        | Ecosystem::Go
        | Ecosystem::Cpan
        | Ecosystem::Pub
        | Ecosystem::Julia
        | Ecosystem::Hex
        | Ecosystem::Composer
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible
        | Ecosystem::Bicep => Vec::new(),
    }
}

fn inherited_crates(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<BTreeMap<String, WorkspaceCrate>, DxError> {
    let mut found = BTreeMap::new();
    if set.ecosystem == Ecosystem::Cargo {
        for manifest in &set.manifests {
            found.extend(
                dx_depcheck::workspace_crates(&workspace.join(manifest))
                    .map_err(|error| depcheck_failed(workspace, manifest, None, error))?,
            );
        }
    }
    Ok(found)
}

fn declared_deps(
    workspace: &Path,
    set: &ResolvedSet,
    eco: Language,
    manifest: &str,
    inherited: &BTreeMap<String, WorkspaceCrate>,
) -> Result<Vec<DeclaredDep>, DxError> {
    if set.ecosystem == Ecosystem::Maven {
        let modules = module_files(workspace)?;
        let (Some(module), Some(repository)) = (modules.first(), set.repository.as_deref()) else {
            return Ok(Vec::new());
        };
        return maven_declared(module, repository);
    }
    let mut declared = dx_depcheck::declared(eco, &workspace.join(manifest))
        .map_err(|error| depcheck_failed(workspace, manifest, None, error))?;
    for dep in &mut declared {
        if dep.origin == Origin::Workspace
            && let Some(found) = inherited.get(&dep.name)
        {
            dep.hub.clone_from(&found.package);
            dep.origin = if found.is_path {
                Origin::Path
            } else {
                Origin::Registry
            };
        }
    }
    Ok(declared)
}

fn wanted(target: &ResolvedTarget, name: &str) -> bool {
    match target.request {
        Selection::Full => true,
        Selection::Packages(ref names) => names.iter().any(|wanted| wanted == name),
    }
}

fn dep_label(repo: &str, key: &str) -> String {
    format!("{repo}//{key}")
}

fn find_in_graph(
    graph: &Graph<'_>,
    target: &ResolvedTarget,
    (hub, eco): (&Hub, Language),
    manifest: &str,
    declared: Vec<DeclaredDep>,
    peers: &Peers<'_>,
    out: &mut Findings,
) -> Result<(), DxError> {
    let ecosystem = target.set.ecosystem;
    let set = target.set.name.as_str();
    let dir = manifest_dir(manifest);
    let unchecked = |reason: Lacking| Unchecked {
        manifest: manifest.to_owned(),
        reason,
        set: set.to_owned(),
    };
    let unused = |dep: DeclaredDep, label: Option<String>| Unused {
        label,
        line: dep.line,
        manifest: manifest.to_owned(),
        name: dep.name,
        set: set.to_owned(),
        source: Source::of(&target.set, eco),
    };
    if declared.is_empty() {
        return Ok(());
    }
    if matches!(*hub, Hub::Absent) {
        out.unchecked.push(unchecked(Lacking::Hub));
        return Ok(());
    }
    if !graph.has_targets(dir)? {
        out.unchecked.push(unchecked(Lacking::Targets));
        return Ok(());
    }
    if let Hub::Labels {
        ref repo,
        ref scope,
    } = *hub
    {
        let deps = graph.direct_deps()?;
        let labels = hub_labels(ecosystem, scope, graph)?;
        for dep in declared {
            let keys = dep_keys(ecosystem, &dep);
            let known: Vec<&(String, String)> = labels
                .iter()
                .filter(|&(key, _)| keys.contains(key))
                .collect();
            let Some(&(key, _)) = known.first() else {
                out.unchecked.push(unchecked(Lacking::Label {
                    line: dep.line,
                    name: dep.name,
                }));
                continue;
            };
            if !known
                .iter()
                .any(|&(_, label)| deps.contains(label.as_str()))
            {
                let label = repo.as_deref().map(|name| {
                    dep_label(
                        name,
                        if ecosystem == Ecosystem::Cargo {
                            key.trim_start_matches(':')
                        } else {
                            key
                        },
                    )
                });
                out.unused.push(unused(dep, label));
            }
        }
        return Ok(());
    }
    let links = graph.links()?;
    if !links.any_in(dir) {
        out.unchecked.push(unchecked(Lacking::Hub));
        return Ok(());
    }
    let waiting: Vec<(DeclaredDep, String)> = declared
        .into_iter()
        .map(|dep| {
            let label = package_link(dir, &dep.hub);
            (dep, label)
        })
        .filter(|(_, label)| !links.knows(label) || !links.uses(label))
        .collect();
    if waiting.is_empty() {
        return Ok(());
    }
    let doubts = peers.doubts(manifest)?;
    let mut idle = Vec::new();
    for (dep, label) in waiting {
        let DeclaredDep { line, .. } = dep;
        if let Some(&doubt) = doubts.and_then(|found| found.get(&dep.hub)) {
            let name = dep.name;
            out.unchecked
                .push(unchecked(Lacking::LockEntry { doubt, line, name }));
        } else if links.knows(&label) {
            idle.push((dep, label));
        } else {
            let name = dep.name;
            out.unchecked.push(unchecked(Lacking::Label { line, name }));
        }
    }
    if idle.is_empty() {
        return Ok(());
    }
    let needs = peers.needed(dir, &links)?;
    for (dep, label) in idle {
        if needs.peers.contains(dep.hub.as_str()) {
            continue;
        }
        if let Some(Suspect {
            doubt,
            manifest: user_manifest,
            name: user,
        }) = needs.suspect
        {
            out.unchecked.push(unchecked(Lacking::Peer {
                doubt,
                line: dep.line,
                name: dep.name,
                user: user.to_owned(),
                user_manifest: user_manifest.to_owned(),
            }));
        } else {
            out.unused.push(unused(dep, Some(label)));
        }
    }
    Ok(())
}

fn named_in_deps(
    target: &ResolvedTarget,
    eco: Language,
    manifest: &str,
    graph: &Graph<'_>,
) -> Result<Vec<String>, DxError> {
    let workspace = graph.workspace();
    let declared = dx_depcheck::declared(eco, &workspace.join(manifest))
        .map_err(|error| depcheck_failed(workspace, manifest, None, error))?;
    if declared.is_empty() {
        return Ok(Vec::new());
    }
    let labels: Vec<String> = graph
        .direct_deps()?
        .into_iter()
        .map(|label| underscored(&label.to_lowercase()))
        .collect();
    Ok(declared
        .into_iter()
        .filter(|dep| {
            let key = if target.set.ecosystem == Ecosystem::Go {
                dx_gomod::repository_name(&dep.name)
            } else {
                underscored(&dep.name.to_lowercase())
            };
            labels.iter().any(|label| label.contains(&key))
        })
        .map(|dep| dep.name)
        .collect())
}

fn readable(resolved: &[ResolvedTarget]) -> impl Iterator<Item = &ResolvedTarget> {
    resolved.iter().filter(|target| target.set.unread.is_none())
}

pub(super) fn find(
    workspace: &Path,
    resolved: &[ResolvedTarget],
    query: &dyn QueryRunner,
    startup: &[String],
) -> Result<Findings, DxError> {
    let npm = readable(resolved).any(|target| target.set.ecosystem == Ecosystem::Npm);
    let graph = Graph::new(workspace, query, startup).with_tool_configs(npm);
    let mut out = Findings::default();
    for target in readable(resolved) {
        let Some(eco) = depcheck_language(&target.set)? else {
            continue;
        };
        let inherited = inherited_crates(workspace, &target.set)?;
        let peers = Peers::new(workspace, &target.set, eco);
        for manifest in &target.set.manifests {
            let hub = hub_of(workspace, &target.set, manifest)?;
            if matches!(hub, Hub::Scanned) {
                out.unused
                    .extend(find_by_scan(&graph, target, eco, manifest)?);
                continue;
            }
            let mut declared = declared_deps(workspace, &target.set, eco, manifest, &inherited)?;
            declared.retain(|dep| dep.origin == Origin::Registry && wanted(target, &dep.name));
            find_in_graph(
                &graph,
                target,
                (&hub, eco),
                manifest,
                declared,
                &peers,
                &mut out,
            )?;
        }
    }
    out.unused.sort_by(|left_value, second| {
        (&left_value.set, &left_value.name).cmp(&(&second.set, &second.name))
    });
    out.unused.dedup();
    Ok(out)
}

fn find_by_scan(
    graph: &Graph<'_>,
    target: &ResolvedTarget,
    eco: Language,
    manifest: &str,
) -> Result<Vec<Unused>, DxError> {
    let workspace = graph.workspace();
    let path = workspace.join(manifest);
    let root = path.parent().unwrap_or(workspace);
    let used = named_in_deps(target, eco, manifest, graph)?;
    let found = dx_depcheck::find_unused(eco, &path, root, &used)
        .map_err(|error| depcheck_failed(workspace, manifest, None, error))?;
    Ok(found
        .into_iter()
        .filter(|dep| wanted(target, &dep.name))
        .map(|dep| Unused {
            label: None,
            line: dep.line,
            manifest: manifest.to_owned(),
            name: dep.name,
            set: target.set.name.clone(),
            source: Source::Manifest(eco),
        })
        .collect())
}

pub(super) fn depcheck_failed(
    workspace: &Path,
    manifest: &str,
    lock: Option<&str>,
    error: dx_depcheck::DepcheckError,
) -> DxError {
    use dx_depcheck::DepcheckError::SourcesIo;
    let (path, detail) = match (&error, lock) {
        (SourcesIo { path, source }, _) => (
            posix(path.strip_prefix(workspace).unwrap_or(path)),
            format!("unreadable sources: {source}"),
        ),
        (_, Some(lock)) if error.is_in_lock() => (lock.to_owned(), error.to_string()),
        _ => (manifest.to_owned(), error.to_string()),
    };
    let line = error.line();
    DxError::new(
        DxError::from(error).kind(),
        format!("read {path}: {detail}"),
    )
    .with_location(Some(Location::new(path).with_line(line)))
}

fn lock_file_name(set: &ResolvedSet) -> Result<Option<&'static str>, DxError> {
    match set.ecosystem {
        Ecosystem::Opam => return Ok(None),
        Ecosystem::Dub => dependency_sets::dub_selections(),
        Ecosystem::Ruby => dependency_sets::gemfile_lock(),
        Ecosystem::Hex => dx_adopt::lock_hubs::lock_of("hex"),
        ecosystem => return Ok(ecosystem.lockfiles().first().map(String::as_str)),
    }
    .map(Some)
    .map_err(|error| DxError::failure(error.to_string()).with_location(error.location()))
}

pub(super) fn find_missing(
    workspace: &Path,
    resolved: &[ResolvedTarget],
    query: &dyn QueryRunner,
    startup: &[String],
) -> Result<Vec<Missing>, DxError> {
    let graph = Graph::new(workspace, query, startup);
    let mut out = Vec::new();
    for target in readable(resolved) {
        let Some(eco) = depcheck_language(&target.set)? else {
            continue;
        };
        let ecosystem = target.set.ecosystem;
        let set = target.set.name.as_str();
        let excepted: Vec<String> = Vec::new();
        if ecosystem == Ecosystem::Cargo {
            missing_hubs(&graph, target, eco, &excepted, &mut out)?;
        }
        let lock_name = lock_file_name(&target.set)?;
        let lock = target.set.locks.iter().find(|lock| {
            !ecosystem.graph_only()
                && lock_name.is_some_and(|name| Path::new(lock).ends_with(name))
                && workspace.join(lock.as_str()).is_file()
        });
        if ecosystem != Ecosystem::Go && lock.is_none() {
            continue;
        }
        for manifest in &target.set.manifests {
            let path = workspace.join(manifest);
            let root = path.parent().unwrap_or(workspace);
            let found = match lock {
                Some(lock_next) if ecosystem != Ecosystem::Go => dx_depcheck::find_missing(
                    eco,
                    &path,
                    &workspace.join(lock_next),
                    root,
                    &excepted,
                ),
                _ => dx_depcheck::find_missing_go(&path, root, &excepted),
            };
            let found_next = found.map_err(|error| {
                depcheck_failed(workspace, manifest, lock.map(String::as_str), error)
            })?;
            let dir = Path::new(manifest)
                .parent()
                .unwrap_or_else(|| Path::new(""));
            for dep in found_next {
                if !wanted(target, &dep.name) {
                    continue;
                }
                out.push(Missing {
                    set: set.to_owned(),
                    name: dep.name,
                    via: Via::Import {
                        file: posix(&dir.join(&dep.file)),
                        line: dep.line,
                    },
                });
            }
        }
    }
    out.sort_by(|left_value, second| {
        (&left_value.set, &left_value.name).cmp(&(&second.set, &second.name))
    });
    out.dedup_by(|later, kept| {
        let same = later.set == kept.set && later.name == kept.name;
        if same && matches!(later.via, Via::Label(_)) {
            mem::swap(later, kept);
        }
        same
    });
    Ok(out)
}

fn missing_hubs(
    graph: &Graph<'_>,
    target: &ResolvedTarget,
    eco: Language,
    excepted: &[String],
    out: &mut Vec<Missing>,
) -> Result<(), DxError> {
    let workspace = graph.workspace();
    let ecosystem = target.set.ecosystem;
    let inherited = inherited_crates(workspace, &target.set)?;
    let mut scopes = BTreeSet::new();
    let mut known = BTreeSet::new();
    for manifest in &target.set.manifests {
        let declared = declared_deps(workspace, &target.set, eco, manifest, &inherited)?;
        known.extend(declared.iter().flat_map(|dep| dep_keys(ecosystem, dep)));
        if let Hub::Labels { scope, .. } = hub_of(workspace, &target.set, manifest)? {
            let _new = scopes.insert(scope);
        }
    }
    let deps = graph.direct_deps()?;
    let mut used = BTreeMap::new();
    for scope in &scopes {
        for (key, label) in hub_labels(ecosystem, scope, graph)? {
            if deps.contains(label.as_str()) {
                let _kept = used.entry(key).or_insert(label);
            }
        }
    }
    for (key, label) in &used {
        let name = key.trim_start_matches(':');
        if known.contains(key)
            || Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("bzl"))
            || Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("bazel"))
            || excepted.iter().any(|err| err == name)
        {
            continue;
        }
        if !wanted(target, name) {
            continue;
        }
        let consumer = graph.first_user(label)?.unwrap_or(label);
        out.push(Missing {
            set: target.set.name.clone(),
            name: name.to_owned(),
            via: Via::Label(consumer.to_owned()),
        });
    }
    Ok(())
}

pub(super) fn emit_missing_text(out: &mut dyn Write, missing: &[Missing]) -> Result<(), i32> {
    for item in missing {
        check_stdout_write(writeln!(
            out,
            "missing: {}: {} ({})",
            item.set,
            item.name,
            item.via.describe()
        ))?;
    }
    Ok(())
}

pub(super) fn emit_missing_json(out: &mut dyn Write, missing: &[Missing]) -> Result<(), i32> {
    for item in missing {
        emit_built(
            out,
            notice_event(&NoticeEvent {
                scope: Some(vec![format!("{}:{}", item.set, item.name)]),
                ..NoticeEvent::warning(
                    NoticeCode::UpdateMissing,
                    format!(
                        "{} is {} but not declared ({})",
                        item.name,
                        match item.via {
                            Via::Import { .. } => "imported",
                            Via::Label(_) => "used",
                        },
                        item.via.describe()
                    ),
                )
            }),
        )?;
    }
    Ok(())
}

impl Unused {
    fn advice(&self) -> String {
        self.label.as_ref().map_or_else(String::new, |label| {
            format!(": no target uses it; if needed, add {label} to deps or data")
        })
    }

    pub(super) fn pruned_advice(&self) -> String {
        self.label.as_ref().map_or_else(String::new, |label| {
            format!(
                ": no target used it; if needed, declare it again and add {label} to deps or data"
            )
        })
    }
}

pub(super) fn emit_text(out: &mut dyn Write, found: &Findings) -> Result<(), i32> {
    for item in &found.unused {
        check_stdout_write(writeln!(
            out,
            "unused: {}: {} (declared in {}:{}){}",
            item.set,
            item.name,
            item.manifest,
            item.line,
            item.advice()
        ))?;
    }
    for item in &found.unchecked {
        check_stdout_write(writeln!(out, "not checked: {item}"))?;
    }
    Ok(())
}

pub(super) fn emit_json(out: &mut dyn Write, found: &Findings) -> Result<(), i32> {
    for item in &found.unused {
        emit_built(
            out,
            notice_event(&NoticeEvent {
                scope: Some(vec![format!("{}:{}", item.set, item.name)]),
                ..NoticeEvent::warning(
                    NoticeCode::UpdateUnused,
                    format!(
                        "{} is unused (declared in {}:{}){}",
                        item.name,
                        item.manifest,
                        item.line,
                        item.advice()
                    ),
                )
            }),
        )?;
    }
    for item in &found.unchecked {
        emit_built(
            out,
            notice_event(&NoticeEvent {
                scope: Some(vec![match item.reason {
                    Lacking::Label { ref name, .. }
                    | Lacking::LockEntry { ref name, .. }
                    | Lacking::Peer { ref name, .. } => {
                        format!("{}:{name}", item.set)
                    }
                    Lacking::Hub | Lacking::Targets => item.set.clone(),
                }]),
                ..NoticeEvent::info(NoticeCode::UpdateUnchecked, format!("not checked: {item}"))
            }),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_env::{GraphRules, NoBazel, NoQuery};
    use dx_adopt::dependency_sets::{DependencySet, DependencySetsError, RepoHub};
    use dx_adopt::lock_hubs;
    use dx_error::ErrorKind;
    use dx_plan::resolve::QueryResult;
    use dx_test_scratch::write_file;
    use std::io;
    use std::sync::Mutex;

    struct Labels<'input> {
        idle: &'input str,
        used: &'input str,
    }

    impl QueryRunner for Labels<'_> {
        fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
            let inputs: Vec<&str> = self.used.lines().collect();
            GraphRules {
                hub: &[self.used, self.idle].concat(),
                rules: &["//app:bin", "//dn:bin", "//py:bin", "//rs:bin"]
                    .map(|rule| (rule, inputs.as_slice())),
            }
            .run_query(argv, cwd)
        }
    }

    struct Recorded<'input>(Mutex<Vec<String>>, &'input dyn QueryRunner);

    impl QueryRunner for Recorded<'_> {
        fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
            let last = argv.last().cloned().unwrap_or_default();
            let text = match last.strip_prefix("--query_file=") {
                Some(file) => fs::read_to_string(file)?,
                None => last,
            };
            self.0
                .lock()
                .map_err(|poisoned| io::Error::other(poisoned.to_string()))?
                .push(text);
            self.1.run_query(argv, cwd)
        }
    }

    fn names(found: &Findings) -> Vec<&str> {
        found.unused.iter().map(|dep| dep.name.as_str()).collect()
    }

    fn manifest_of(ecosystem: Ecosystem) -> &'static str {
        ecosystem.manifest_name()
    }

    fn target(set: &str, ecosystem: Ecosystem, manifest: &str) -> ResolvedTarget {
        ResolvedTarget {
            set: ResolvedSet::of(&DependencySet {
                name: set.to_owned(),
                ecosystem,
                manifests: vec![manifest.to_owned()],
                locks: Vec::new(),
                repository: None,
                unread: None,
                hub: RepoHub::default(),
            }),
            request: Selection::Full,
        }
    }

    fn npm_target(root: &Path, dir: &str, lock: (&str, &str)) -> ResolvedTarget {
        write_file(root, lock.0, lock.1);
        let manifest = format!("{dir}/{}", manifest_of(Ecosystem::Npm));
        let mut found = target(dir, Ecosystem::Npm, &manifest);
        found.set.locks = vec![lock.0.to_owned()];
        found
    }

    fn at_hub(ecosystem: &str, text: &str) -> String {
        let hub = dx_families::hub(ecosystem)
            .unwrap_or_else(|| panic!("setup.hubs entry {ecosystem}"))
            .hub
            .as_str();
        text.replace("{hub}", hub)
    }

    fn cargo_set(root: &Path, manifest: &str) -> Vec<ResolvedTarget> {
        cargo_set_named(root, manifest, "crates")
    }

    fn cargo_set_named(root: &Path, manifest: &str, visible: &str) -> Vec<ResolvedTarget> {
        write_file(
            root,
            &format!("rs/{}", manifest_of(Ecosystem::Cargo)),
            manifest,
        );
        write_file(
            root,
            "MODULE.bazel",
            &format!(
                "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"dx_crates\", cargo_lock = \"//rs:{}\", cargo_toml = \"//rs:{}\")\nuse_repo(crate, {visible} = \"dx_crates\")\n",
                Ecosystem::Cargo.lockfile(),
                manifest_of(Ecosystem::Cargo),
            ),
        );
        let mut resolved = vec![target(
            "crates",
            Ecosystem::Cargo,
            &format!("rs/{}", manifest_of(Ecosystem::Cargo)),
        )];
        resolved[0].set.repository = Some("dx_crates".to_owned());
        resolved[0].set.locks = vec![format!("rs/{}", Ecosystem::Cargo.lockfile())];
        resolved
    }

    #[test]
    fn crate_name_strips_a_trailing_version() {
        let name = |label: &str| crate_name(label).unwrap();
        assert_eq!(
            name("@@rules_rs++crate+crates//serde-1.0.229:serde-1.0.229"),
            "serde"
        );
        assert_eq!(
            name("@@rules_rs++crate+crates//x-0.3.0-alpha.1:x-0.3.0-alpha.1"),
            "x"
        );
        assert_eq!(name("@@rules_rs++crate+crates//cc:cc"), "cc");
        assert_eq!(
            name(&at_hub("cargo", "@{hub}//sha-1-0.10.1:sha-1-0.10.1")),
            "sha-1"
        );
        assert_eq!(name(&at_hub("cargo", "@{hub}//sha-1:sha-1")), "sha-1");
        assert_eq!(
            name(&at_hub("cargo", "@{hub}//ripgrep__rg:ripgrep__rg")),
            "ripgrep"
        );
        assert_eq!(
            name(&at_hub(
                "cargo",
                "@{hub}//ripgrep-14.1.0__rg:ripgrep-14.1.0__rg"
            )),
            "ripgrep"
        );
    }

    #[test]
    fn graph_reads_per_crate_subpackage_labels() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest =
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\ncc = \"1\"\nregex = \"1\"\n";
        let resolved = cargo_set(root, manifest);
        let query = Labels {
            idle: "@@rules_rs++crate+crates//regex-1.0.0:regex-1.0.0\n",
            used: "@@rules_rs++crate+crates//serde-1.0.229:serde-1.0.229\n@@rules_rs++crate+crates//cc:cc\n",
        };
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(names(&found), ["regex"]);
    }

    #[test]
    fn a_crate_used_only_through_its_tool_label_is_used() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest =
            "[package]\nname = \"x\"\n\n[dependencies]\nripgrep = \"14\"\nregex = \"1\"\n";
        let resolved = cargo_set(root, manifest);
        let query = Labels {
            idle: "@@rules_rs++crate+crates//regex:regex\n",
            used: "@@rules_rs++crate+crates//ripgrep__rg:ripgrep__rg\n",
        };
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(names(&found), ["regex"]);
    }

    #[test]
    fn query_uses_the_use_repo_name() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let resolved = cargo_set_named(
            root,
            "[package]\nname = \"x\"\n\n[dependencies]\ncc = \"1\"\n",
            "deps",
        );
        let query = Recorded(
            Mutex::default(),
            &Labels {
                idle: "",
                used: "@@rules_rs++crate+dx_crates//cc:cc\n",
            },
        );
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(found, Findings::default());
        let argv = query.0.lock().unwrap().join(" ");
        assert!(argv.contains("@deps//..."), "{argv}");
    }

    #[test]
    fn a_set_with_many_manifests_queries_its_hub_once() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let mut resolved = cargo_set(
            root,
            "[workspace]\nmembers = [\"a\", \"b\", \"c\"]\n\n[package]\nname = \"x\"\n\n[dependencies]\ncc = \"1\"\n",
        );
        for member in ["a", "b", "c"] {
            let manifest = format!("rs/{member}/{}", manifest_of(Ecosystem::Cargo));
            write_file(
                root,
                &manifest,
                "[package]\nname = \"y\"\n\n[dependencies]\ncc = \"1\"\n",
            );
            resolved[0].set.manifests.push(manifest);
        }
        let cc = "@@rules_rs++crate+dx_crates//cc:cc";
        let inputs = [cc];
        let rules = GraphRules {
            hub: cc,
            rules: &["//rs/a:lib", "//rs/b:lib", "//rs/c:lib"]
                .map(|rule| (rule, inputs.as_slice())),
        };
        let query = Recorded(Mutex::default(), &rules);
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(found, Findings::default());
        let asked = query.0.lock().unwrap().clone();
        assert_eq!(asked, ["//...", "@crates//..."]);
    }

    #[test]
    fn a_crate_declared_by_another_member_is_not_missing() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let mut resolved = cargo_set(
            root,
            "[workspace]\nmembers = [\"a\"]\n\n[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\n",
        );
        let member = format!("rs/a/{}", manifest_of(Ecosystem::Cargo));
        write_file(
            root,
            &member,
            "[package]\nname = \"y\"\n\n[dependencies]\nregex = \"1\"\n",
        );
        resolved[0].set.manifests.push(member);
        let labels = at_hub("cargo", "@{hub}//serde:serde\n@{hub}//regex:regex\n");
        let query = Labels {
            idle: "",
            used: &labels,
        };
        let found = find_missing(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(found, Vec::<Missing>::new());
    }

    #[test]
    fn a_crate_without_a_hub_label_is_not_checked() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let resolved = cargo_set(
            root,
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\nregex = \"1\"\n",
        );
        let query = Labels {
            idle: &at_hub("cargo", "@{hub}//regex:regex\n"),
            used: "",
        };
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(names(&found), ["regex"]);
        assert_eq!(
            found.unchecked,
            [Unchecked {
                manifest: format!("rs/{}", manifest_of(Ecosystem::Cargo)),
                reason: Lacking::Label {
                    line: 5,
                    name: "serde".to_owned(),
                },
                set: "crates".to_owned(),
            }]
        );
    }

    #[test]
    fn a_path_crate_is_never_unused() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let mut resolved = cargo_set(
            root,
            "[workspace]\nmembers = [\"a\"]\n\n[workspace.dependencies]\nregex = \"1\"\nshared = { path = \"shared\" }\n",
        );
        let member = format!("rs/a/{}", manifest_of(Ecosystem::Cargo));
        write_file(
            root,
            &member,
            "[package]\nname = \"a\"\n\n[dependencies]\nlocal = { path = \"../local\" }\nregex.workspace = true\nshared.workspace = true\n",
        );
        resolved[0].set.manifests.push(member);
        let query = GraphRules {
            hub: &at_hub(
                "cargo",
                "@{hub}//local:local\n@{hub}//regex:regex\n@{hub}//shared:shared\n",
            ),
            rules: &[("//rs/a:lib", &[])],
        };
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(names(&found), ["regex"]);
        assert_eq!(found.unchecked, []);
    }

    #[test]
    fn graph_keeps_a_build_script_crate() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest = "[package]\nname = \"x\"\n\n[dependencies]\ncc = \"1\"\nregex = \"1\"\n";
        let resolved = cargo_set(root, manifest);
        let labels = at_hub("cargo", "@{hub}//cc:cc\n");
        let query = Labels {
            idle: &at_hub("cargo", "@{hub}//regex:regex\n"),
            used: &labels,
        };
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(names(&found), ["regex"]);
    }

    #[test]
    fn uv_set_asks_its_pip_hub() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let module = format!(
            "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi\", lock = \"//py:{}\", pyproject = \"//py:{}\")\n",
            Ecosystem::Uv.lockfile(),
            manifest_of(Ecosystem::Uv)
        );
        let bytes = [b"# caf\xe9\n".as_slice(), module.as_bytes()].concat();
        fs::write(root.join("MODULE.bazel"), bytes).expect("module");
        write_file(
            root,
            &format!("py/{}", manifest_of(Ecosystem::Uv)),
            "[project]\nname = \"x\"\nversion = \"1\"\ndependencies = [\"numpy>=1\", \"Requests\"]\n",
        );
        let resolved = [target(
            "pypi",
            Ecosystem::Uv,
            &format!("py/{}", manifest_of(Ecosystem::Uv)),
        )];
        let query = Labels {
            idle: &at_hub("uv", "@@{hub}//requests:requests\n"),
            used: &at_hub("uv", "@@{hub}//numpy:numpy\n"),
        };
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(names(&found), ["Requests"]);
    }

    #[test]
    fn an_npm_package_is_used_when_a_target_reaches_its_link_or_its_store() {
        const PAD: &str = "//web:node_modules/left-pad";
        const PAD_STORE: &str = "//:.aspect_rules_js/node_modules/left-pad@1.0.0";
        const TYPES: &str = "//web:node_modules/@types/node";
        const TYPES_STORE: &str = "//:.aspect_rules_js/node_modules/@types+node@1.0.0";
        type Case<'input> = (&'input str, &'input [&'input str], &'input [&'input str]);
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest = format!("web/{}", manifest_of(Ecosystem::Npm));
        write_file(
            root,
            &manifest,
            "{\n  \"dependencies\": {\n    \"@types/node\": \"1.0.0\",\n    \"left-pad\": \"1.0.0\"\n  }\n}\n",
        );
        let resolved = [npm_target(
            root,
            "web",
            (
                "web/pnpm-lock.yaml",
                "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      '@types/node': {specifier: 1.0.0, version: 1.0.0}\n      left-pad: {specifier: 1.0.0, version: 1.0.0}\npackages:\n  '@types/node@1.0.0': {}\n  left-pad@1.0.0: {}\nsnapshots:\n  '@types/node@1.0.0': {}\n  left-pad@1.0.0: {}\n",
            ),
        )];
        let cases: [Case<'_>; 7] = [
            (
                "linked only",
                &["//web:main.js"],
                &["@types/node", "left-pad"],
            ),
            ("a link", &[PAD], &["@types/node"]),
            ("a scoped link", &[TYPES], &["left-pad"]),
            ("a scope", &["//web:node_modules/@types"], &["left-pad"]),
            ("every link", &["//web:node_modules"], &[]),
            ("a store label", &[PAD_STORE], &["@types/node"]),
            ("a scoped store label", &[TYPES_STORE], &["left-pad"]),
        ];
        for (name, inputs, want) in cases {
            let query = GraphRules {
                hub: "",
                rules: &[
                    ("//web:bin", inputs),
                    ("//web:node_modules", &[PAD, "//web:node_modules/@types"]),
                    ("//web:node_modules/@types", &[TYPES]),
                    (PAD, &[PAD_STORE]),
                    (TYPES, &[TYPES_STORE]),
                    (PAD_STORE, &[]),
                    (TYPES_STORE, &[]),
                ],
            };
            let found = find(root, &resolved, &query, &[]).expect("links");
            assert_eq!(names(&found), want, "{name}");
            assert_eq!(found.unchecked, [], "{name}");
        }
    }

    #[test]
    fn a_workspace_package_uses_the_packages_it_brings_along() {
        const LIB_LINK: &str = "//app:node_modules/@acme/lib";
        const LIB_STORE: &str = "//:.aspect_rules_js/node_modules/@acme+lib@0.0.0";
        const DASH: &str = "//lib:node_modules/lodash";
        const DASH_STORE: &str = "//:.aspect_rules_js/node_modules/lodash@4.0.0";
        const REACT: &str = "//lib:node_modules/react";
        const REACT_STORE: &str = "//:.aspect_rules_js/node_modules/react@18.0.0";
        type Case<'input> = (&'input str, &'input [&'input str], &'input [&'input str]);
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest = format!("lib/{}", manifest_of(Ecosystem::Npm));
        write_file(
            root,
            &manifest,
            "{\n  \"dependencies\": {\n    \"lodash\": \"4.0.0\",\n    \"react\": \"18.0.0\"\n  }\n}\n",
        );
        let resolved = [npm_target(
            root,
            "lib",
            (
                "pnpm-lock.yaml",
                "lockfileVersion: '9.0'\nimporters:\n  app:\n    dependencies:\n      '@acme/lib': {specifier: 'workspace:*', version: 'link:../lib'}\n  lib:\n    dependencies:\n      lodash: {specifier: 4.0.0, version: 4.0.0}\n      react: {specifier: 18.0.0, version: 18.0.0}\npackages:\n  lodash@4.0.0: {}\n  react@18.0.0: {}\nsnapshots:\n  lodash@4.0.0: {}\n  react@18.0.0: {}\n",
            ),
        )];
        let cases: [Case<'_>; 4] = [
            ("its link", &[LIB_LINK], &["react"]),
            ("its scope", &["//app:node_modules/@acme"], &["react"]),
            ("its store", &[LIB_STORE], &["react"]),
            ("nothing", &["//app:main.js"], &["lodash", "react"]),
        ];
        for (name, inputs, want) in cases {
            let query = GraphRules {
                hub: "",
                rules: &[
                    ("//app:bin", inputs),
                    ("//app:node_modules/@acme", &[LIB_LINK]),
                    (LIB_LINK, &[LIB_STORE]),
                    (LIB_STORE, &["//lib:pkg", DASH_STORE]),
                    ("//lib:pkg", &["//lib:index.js"]),
                    (DASH, &[DASH_STORE]),
                    (DASH_STORE, &["@@npm//lodash:pkg", REACT_STORE]),
                    (REACT, &[REACT_STORE]),
                    (REACT_STORE, &["@@npm//react:pkg"]),
                ],
            };
            let found = find(root, &resolved, &query, &[]).expect("links");
            assert_eq!(names(&found), want, "{name}");
        }
    }

    const PEER_LOCK: &str = "\
lockfileVersion: '9.0'
settings: {autoInstallPeers: false}
importers:
  .:
    dependencies:
      react: {specifier: 18.0.0, version: 18.0.0}
      left-pad: {specifier: 1.0.0, version: 1.0.0}
  web:
    dependencies:
      left-pad: {specifier: 1.0.0, version: 1.0.0}
      react: {specifier: 18.0.0, version: 18.0.0}
      react-dom: {specifier: 18.0.0, version: 18.0.0(react@18.0.0)}
      typescript: {specifier: 5.0.0, version: 5.0.0}
      ui: {specifier: 1.0.0, version: 1.0.0(react-dom@18.0.0(react@18.0.0))(typescript@5.0.0)}
  docs:
    dependencies:
      react-dom: {specifier: 18.0.0, version: 18.0.0(react@18.0.0)}
packages:
  left-pad@1.0.0: {}
  react@18.0.0: {}
  react-dom@18.0.0:
    peerDependencies: {react: ^18.0.0}
  typescript@5.0.0: {}
  ui@1.0.0:
    peerDependencies: {react-dom: '*', typescript: '*'}
    peerDependenciesMeta: {typescript: {optional: true}}
snapshots:
  left-pad@1.0.0: {}
  react@18.0.0: {}
  react-dom@18.0.0(react@18.0.0): {}
  typescript@5.0.0: {}
  ui@1.0.0(react-dom@18.0.0(react@18.0.0))(typescript@5.0.0): {}
";

    #[test]
    fn a_declared_peer_of_a_used_package_is_used() {
        type Case<'input> = (
            &'input str,
            &'input str,
            &'input [&'input str],
            &'input [&'input str],
        );
        let links = [
            "//:node_modules/left-pad",
            "//:node_modules/react",
            "//docs:node_modules/react-dom",
            "//web:node_modules/left-pad",
            "//web:node_modules/react",
            "//web:node_modules/react-dom",
            "//web:node_modules/typescript",
            "//web:node_modules/ui",
        ];
        let web = "{\"dependencies\": {\"left-pad\": \"1.0.0\", \"react\": \"18.0.0\", \"react-dom\": \"18.0.0\", \"typescript\": \"5.0.0\", \"ui\": \"1.0.0\"}}\n";
        let top = "{\"dependencies\": {\"left-pad\": \"1.0.0\", \"react\": \"18.0.0\"}}\n";
        let cases: [Case<'_>; 6] = [
            (
                "a peer",
                "web/package.json",
                &["//web:node_modules/react-dom"],
                &["left-pad", "typescript", "ui"],
            ),
            (
                "a peer, its own peer and an optional peer",
                "web/package.json",
                &["//web:node_modules/ui"],
                &["left-pad"],
            ),
            (
                "a package that names no peer",
                "web/package.json",
                &["//web:node_modules/react"],
                &["left-pad", "react-dom", "typescript", "ui"],
            ),
            (
                "nothing",
                "web/package.json",
                &[],
                &["left-pad", "react", "react-dom", "typescript", "ui"],
            ),
            (
                "a peer only the root declares",
                "package.json",
                &["//docs:node_modules/react-dom"],
                &["left-pad"],
            ),
            (
                "a peer the package declares itself",
                "package.json",
                &["//web:node_modules/react-dom"],
                &["left-pad", "react"],
            ),
        ];
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        write_file(root, "pnpm-lock.yaml", PEER_LOCK);
        write_file(root, "package.json", top);
        write_file(root, "web/package.json", web);
        for (name, manifest, inputs, want) in cases {
            let mut resolved = target("web", Ecosystem::Npm, manifest);
            resolved.set.locks = vec!["pnpm-lock.yaml".to_owned()];
            let mut rules: Vec<(&str, &[&str])> = vec![("//web:bin", inputs)];
            rules.extend(links.iter().map(|&link| (link, &[][..])));
            let query = GraphRules {
                hub: "",
                rules: &rules,
            };
            let found = find(root, core::slice::from_ref(&resolved), &query, &[]).expect(name);
            assert_eq!(names(&found), want, "{name}");
            assert_eq!(found.unchecked, [], "{name}");
            resolved.request = Selection::Packages(vec!["react".to_owned()]);
            let selected = find(root, &[resolved], &query, &[]).expect(name);
            let react: Vec<&str> = want.iter().copied().filter(|dep| *dep == "react").collect();
            assert_eq!(names(&selected), react, "{name}");
        }
    }

    #[test]
    fn an_npm_lock_dx_cannot_use_is_an_error_and_not_an_unused_package() {
        enum Content {
            Directory,
            Missing,
            Text(&'static str),
        }
        const LOCK: &str = "web/pnpm-lock.yaml";
        const USED: &str = "//web:node_modules/react-dom";
        for (content, kind) in [
            (Content::Missing, ErrorKind::Failure),
            (Content::Directory, ErrorKind::Infra),
            (Content::Text(""), ErrorKind::Failure),
            (Content::Text("importers: [\n"), ErrorKind::Failure),
            (
                Content::Text("lockfileVersion: '9.0'\n"),
                ErrorKind::Failure,
            ),
            (
                Content::Text(
                    "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      react: {specifier: 18.0.0, version: 18.0.0}\n      react-dom: {specifier: 18.0.0, version: 18.0.0}\n",
                ),
                ErrorKind::Failure,
            ),
            (
                Content::Text(
                    "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      react: {specifier: 18.0.0, version: 18.0.0}\n      react-dom: {specifier: 18.0.0, version: 18.0.0}\npackages:\n  react@18.0.0: {}\n  react-dom@18.0.0: {}\n",
                ),
                ErrorKind::Failure,
            ),
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let root = dir.path();
            write_file(
                root,
                "web/package.json",
                "{\"dependencies\": {\"react\": \"18.0.0\", \"react-dom\": \"18.0.0\"}}\n",
            );
            match content {
                Content::Directory => fs::create_dir_all(root.join(LOCK)).unwrap(),
                Content::Missing => {}
                Content::Text(text) => write_file(root, LOCK, text),
            }
            let mut resolved = target("web", Ecosystem::Npm, "web/package.json");
            resolved.set.locks = vec![LOCK.to_owned()];
            let query = GraphRules {
                hub: "",
                rules: &[
                    ("//web:bin", &[USED]),
                    (USED, &[]),
                    ("//web:node_modules/react", &[]),
                ],
            };
            assert_unread(find(root, &[resolved], &query, &[]), kind, LOCK);
        }
    }

    #[test]
    fn a_declared_package_the_lock_lacks_is_an_error_that_says_how_to_refresh_it() {
        const TOP: &str = "package.json";
        const WEB: &str = "web/package.json";
        const REACT: &str = "{\"dependencies\": {\"react\": \"18.0.0\"}}\n";
        const DOM: &str = "{\"dependencies\": {\"react-dom\": \"18.0.0\"}}\n";
        const BOTH: &str =
            "{\"dependencies\": {\"react\": \"18.0.0\", \"react-dom\": \"18.0.0\"}}\n";
        const NO_ENTRY: &str = "no entry for react-dom, declared in web/package.json";
        const REACT_LOCKED: &str = "{dependencies: {react: {specifier: 18.0.0, version: 18.0.0}}}";
        let react_in = |place: &str| format!("  {place}: {REACT_LOCKED}\n");
        let full = Selection::Full;
        let only_react = Selection::Packages(vec!["react".to_owned()]);
        for (manifests, importers, request, detail) in [
            (&[(WEB, BOTH)][..], react_in("web"), &full, NO_ENTRY),
            (&[(WEB, BOTH)], react_in("web"), &only_react, NO_ENTRY),
            (
                &[(TOP, REACT), (WEB, DOM)],
                format!("{}  web: {{}}\n", react_in(".")),
                &full,
                NO_ENTRY,
            ),
            (
                &[(TOP, REACT), (WEB, DOM)],
                react_in("."),
                &full,
                "no importer for web/package.json",
            ),
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let root = dir.path();
            write_file(
                root,
                "pnpm-lock.yaml",
                &format!(
                    "lockfileVersion: '9.0'\nimporters:\n{importers}packages:\n  react@18.0.0: {{}}\nsnapshots:\n  react@18.0.0: {{}}\n"
                ),
            );
            let mut resolved = target("npm", Ecosystem::Npm, manifests[0].0);
            resolved.set.locks = vec!["pnpm-lock.yaml".to_owned()];
            resolved.set.manifests = manifests
                .iter()
                .map(|&(path, text)| {
                    write_file(root, path, text);
                    path.to_owned()
                })
                .collect();
            resolved.request = request.clone();
            let query = GraphRules {
                hub: "",
                rules: &[
                    ("//web:bin", &["//web:node_modules/react-dom"]),
                    ("//:node_modules/react", &[]),
                    ("//web:node_modules/react", &[]),
                ],
            };
            let error = find(root, &[resolved], &query, &[]).expect_err(detail);
            assert_eq!(error.kind(), ErrorKind::Failure, "{detail}");
            assert_eq!(
                error.message(),
                format!(
                    "read pnpm-lock.yaml: {detail}; refresh the lock with `dx update --apply npm`"
                )
            );
        }
    }

    const LABELLED: &[(&str, &[&str])] = &[
        ("//web:bin", &[]),
        ("//web:node_modules/left-pad", &[]),
        ("//web:node_modules/react", &[]),
    ];

    fn find_with_lock(
        manifest: &str,
        recorded: &str,
        rules: &[(&str, &[&str])],
    ) -> Result<Findings, DxError> {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        write_file(root, "web/package.json", manifest);
        let lock = format!(
            "lockfileVersion: '9.0'\n{recorded}\nimporters:\n  web:\n    dependencies:\n      react: {{specifier: 18.0.0, version: 18.0.0}}\npackages:\n  react@18.0.0: {{}}\nsnapshots:\n  react@18.0.0: {{}}\n"
        );
        let resolved = npm_target(root, "web", ("pnpm-lock.yaml", &lock));
        find(root, &[resolved], &GraphRules { hub: "", rules }, &[])
    }

    #[test]
    fn a_package_missing_from_the_lock_is_an_error_unless_the_lock_explains_it() {
        const PLAIN: &str = "{\"name\": \"web\", \"dependencies\": {\"react\": \"18.0.0\", \"left-pad\": \"1.0.0\"}, \"optionalDependencies\": {\"fsevents\": \"2.0.0\"}}\n";
        const LINK: &str =
            "{\"dependencies\": {\"react\": \"18.0.0\", \"left-pad\": \"link:../left-pad\"}}\n";
        for (manifest, recorded, lacking) in [
            (
                PLAIN,
                "overrides: {left-pad: '-', 'web>fsevents': '-'}",
                None,
            ),
            (
                PLAIN,
                "overrides: {left-pad: '-'}\nignoredOptionalDependencies: ['fs*']",
                None,
            ),
            (
                PLAIN,
                "overrides: {left-pad: '-', 'lib>fsevents': '-'}",
                Some("fsevents"),
            ),
            (
                PLAIN,
                "ignoredOptionalDependencies: ['fs*', left-pad]",
                Some("left-pad"),
            ),
            (LINK, "settings: {excludeLinksFromLockfile: true}", None),
            (
                LINK,
                "settings: {excludeLinksFromLockfile: false}",
                Some("left-pad"),
            ),
            (PLAIN, "pnpmfileChecksum: sha256-a", None),
            (PLAIN, "", Some("fsevents, left-pad")),
            (
                PLAIN,
                "overrides: {left-pad: '-'}\nignoredOptionalDependencies: ['!fsevents', '*']",
                None,
            ),
            (
                PLAIN,
                "overrides: {left-pad: '-'}\nignoredOptionalDependencies: ['!fsevents', 'left*']",
                Some("fsevents"),
            ),
        ] {
            assert_eq!(
                find_with_lock(manifest, recorded, LABELLED)
                    .err()
                    .map(|error| error.message().to_owned()),
                lacking.map(|name| format!(
                    "read pnpm-lock.yaml: no entry for {name}, declared in web/package.json; refresh the lock with `dx update --apply web`"
                )),
                "{recorded}"
            );
        }
    }

    #[test]
    fn a_package_the_lock_may_lack_on_purpose_is_not_checked_and_says_why() {
        const HOOK: &str = "maybe because a pnpmfile hook removes it";
        const ORDER: &str =
            "and it matches both a pattern and a `!` pattern in ignoredOptionalDependencies";
        const UNLABELLED: &[(&str, &[&str])] = &[
            ("//web:bin", &["//web:node_modules/react"]),
            ("//web:node_modules/react", &[]),
        ];
        for (section, recorded, reason, rules, unused) in [
            (
                "dependencies",
                "pnpmfileChecksum: sha256-a",
                HOOK,
                LABELLED,
                &["react"][..],
            ),
            (
                "dependencies",
                "pnpmfileChecksum: sha256-a",
                HOOK,
                UNLABELLED,
                &[],
            ),
            (
                "optionalDependencies",
                "ignoredOptionalDependencies: ['!left-pad', '*']",
                ORDER,
                LABELLED,
                &["react"],
            ),
        ] {
            let manifest = format!(
                "{{\n  \"devDependencies\": {{\"react\": \"18.0.0\"}},\n  \"{section}\": {{\n    \"left-pad\": \"1.0.0\"\n  }}\n}}\n"
            );
            let found = find_with_lock(&manifest, recorded, rules).expect(recorded);
            let names: Vec<&str> = found.unused.iter().map(|item| item.name.as_str()).collect();
            assert_eq!(names, unused, "{recorded}");
            let line = format!(
                "not checked: web: left-pad (declared in web/package.json:4): the lock has no entry for it, {reason}"
            );
            let mut text = Vec::new();
            emit_text(&mut text, &found).unwrap();
            assert_eq!(
                String::from_utf8_lossy(&text).lines().last(),
                Some(line.as_str())
            );
            let mut json = Vec::new();
            emit_json(&mut json, &found).unwrap();
            let events = String::from_utf8(json).unwrap();
            let event: serde_json::Value =
                serde_json::from_str(events.lines().last().unwrap()).unwrap();
            assert_eq!(event["code"], "update_unchecked", "{events}");
            assert_eq!(event["scope"], serde_json::json!(["web:left-pad"]));
            assert_eq!(event["message"], line);
        }
    }

    #[test]
    fn a_manifest_without_targets_or_labels_is_not_checked() {
        const LINK: &str = "//web:node_modules/left-pad";
        type Case<'input> = (&'input [(&'input str, &'input [&'input str])], Lacking);
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest = format!("web/{}", manifest_of(Ecosystem::Npm));
        write_file(
            root,
            &manifest,
            "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\"\n  }\n}\n",
        );
        let resolved = [target("web", Ecosystem::Npm, &manifest)];
        let cases: [Case<'_>; 3] = [
            (&[(LINK, &[]), ("//website:bin", &[])], Lacking::Targets),
            (&[("//web/app:bin", &[])], Lacking::Hub),
            (
                &[(LINK, &[]), ("//web:bin", &[])],
                Lacking::Label {
                    line: 3,
                    name: "react".to_owned(),
                },
            ),
        ];
        for (rules, reason) in cases {
            let query = GraphRules { hub: "", rules };
            let found = find(root, &resolved, &query, &[]).expect("links");
            let unchecked = vec![Unchecked {
                manifest: manifest.clone(),
                reason,
                set: "web".to_owned(),
            }];
            assert_eq!(
                found,
                Findings {
                    unchecked,
                    unused: Vec::new(),
                }
            );
        }
    }

    #[test]
    fn maven_set_reads_artifacts_and_asks_its_repository() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        write_file(
            root,
            "MODULE.bazel",
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(\n    name = \"maven\",\n    artifacts = [\n        \"com.google.guava:guava:33.0.0\",\n        \"org.slf4j:slf4j-api:2.0.0\",\n    ],\n)\n",
        );
        let mut resolved = [target("maven", Ecosystem::Maven, "MODULE.bazel")];
        resolved[0].set.repository = Some("maven".to_owned());
        let hub = &dx_families::hub("maven")
            .expect("setup.hubs entry maven")
            .hub;
        let query = Labels {
            idle: &format!("@{hub}//:org_slf4j_slf4j_api\n"),
            used: &format!("@{hub}//:com_google_guava_guava\n"),
        };
        let found = find(root, &resolved, &query, &[]).expect("hubs").unused;
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].name.as_str(), found[0].line),
            ("org.slf4j:slf4j-api", 6)
        );
    }

    #[test]
    fn nuget_set_asks_its_group_hubs() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        write_file(
            root,
            &format!("dn/{}", manifest_of(Ecosystem::Nuget)),
            "source https://api.nuget.org/v3/index.json\nnuget Newtonsoft.Json 13.0.1\nnuget Serilog 3.0.0\n",
        );
        let mut resolved = [target(
            "nuget",
            Ecosystem::Nuget,
            &format!("dn/{}", manifest_of(Ecosystem::Nuget)),
        )];
        write_file(
            root,
            &format!("dn/{}", Ecosystem::Nuget.lockfiles()[0]),
            "{\"groups\": {\"main\": {}, \"docs\": {}}}\n",
        );
        resolved[0].set.locks = vec![
            format!("dn/{}", lock_hubs::state_of("nuget").expect("hub")),
            format!("dn/{}", Ecosystem::Nuget.lockfiles()[0]),
        ];
        let query = Labels {
            idle: &at_hub("nuget", "@{hub}//serilog:serilog\n"),
            used: &at_hub("nuget", "@{hub}//newtonsoft.json:newtonsoft.json\n"),
        };
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(names(&found), ["Serilog"]);
    }

    type NugetCase<'input> = (&'input [u8], Option<&'input [u8]>, Option<&'input str>);

    #[test]
    fn a_nuget_file_it_cannot_read_fails_and_an_absent_lock_does_not() {
        let manifest = format!("dn/{}", manifest_of(Ecosystem::Nuget));
        let lock = format!("dn/{}", Ecosystem::Nuget.lockfiles()[0]);
        let good_manifest = "source https://api.nuget.org/v3/index.json\nnuget Serilog 3.0.0\n";
        let good_lock = "{\"groups\": {\"main\": {}}}\n";
        let cases: [NugetCase<'_>; 4] = [
            (good_manifest.as_bytes(), None, None),
            (
                good_manifest.as_bytes(),
                Some(b"<<<<<<< ours\n"),
                Some(&lock),
            ),
            (good_manifest.as_bytes(), Some(b"\xff"), Some(&lock)),
            (b"\xff", Some(good_lock.as_bytes()), Some(&manifest)),
        ];
        for (manifest_bytes, lock_bytes, want) in cases {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let root = dir.path();
            write_file(root, &manifest, "");
            fs::write(root.join(&manifest), manifest_bytes).expect("manifest");
            if let Some(bytes) = lock_bytes {
                fs::write(root.join(&lock), bytes).expect("lock");
            }
            let mut resolved = [target("nuget", Ecosystem::Nuget, &manifest)];
            resolved[0].set.locks = vec![lock.clone()];
            let labels = at_hub("nuget", "@{hub}//newtonsoft.json:newtonsoft.json\n");
            let query = Labels {
                idle: "",
                used: &labels,
            };
            let found = find(root, &resolved, &query, &[]);
            match want {
                Some(path) => assert_unread(found, ErrorKind::Failure, path),
                None => assert_eq!(found.expect("no lock").unused, []),
            }
        }
    }

    #[test]
    fn a_failed_query_is_an_error_for_every_hub() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let mut sets = cargo_set(
            root,
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\n",
        );
        for (ecosystem, manifest, text) in [
            (
                Ecosystem::Go,
                "svc",
                "module example.com/svc\n\ngo 1.22\n\nrequire github.com/a/b v1.0.0\n",
            ),
            (
                Ecosystem::Npm,
                "web",
                "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\"\n  }\n}\n",
            ),
        ] {
            let path = format!("{manifest}/{}", manifest_of(ecosystem));
            write_file(root, &path, text);
            sets.push(target(manifest, ecosystem, &path));
        }
        let unread = |error: DxError| {
            assert!(
                error.message().starts_with("cannot read the build graph"),
                "{error:?}"
            );
        };
        for set in &sets {
            unread(find(root, core::slice::from_ref(set), &NoBazel, &[]).expect_err("no graph"));
        }
        unread(find_missing(root, &sets, &NoBazel, &[]).expect_err("no graph"));
    }

    #[test]
    fn text_names_the_label_to_add_and_what_was_not_checked() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let cargo = manifest_of(Ecosystem::Cargo);
        let npm = manifest_of(Ecosystem::Npm);
        let mut resolved = cargo_set(
            root,
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\nregex = \"1\"\n",
        );
        for package in ["tools", "web"] {
            let manifest = format!("{package}/{npm}");
            write_file(
                root,
                &manifest,
                "{\n  \"dependencies\": {\n    \"left-pad\": \"1.0.0\",\n    \"react\": \"18.0.0\"\n  }\n}\n",
            );
            let mut set = target("npm", Ecosystem::Npm, &manifest);
            set.set.locks = vec!["pnpm-lock.yaml".to_owned()];
            resolved.push(set);
        }
        write_file(
            root,
            "pnpm-lock.yaml",
            "lockfileVersion: '9.0'\nimporters:\n  web:\n    dependencies:\n      left-pad: {specifier: 1.0.0, version: 1.0.0}\n      react: {specifier: 18.0.0, version: 18.0.0}\npackages:\n  left-pad@1.0.0: {}\n  react@18.0.0: {}\nsnapshots:\n  left-pad@1.0.0: {}\n  react@18.0.0: {}\n",
        );
        let serde = at_hub("cargo", "@{hub}//serde:serde");
        let query = GraphRules {
            hub: &at_hub("cargo", "@{hub}//serde:serde\n@{hub}//regex:regex\n"),
            rules: &[
                ("//rs:lib", &[&serde]),
                ("//web:bin", &["//web:node_modules/react"]),
                ("//web:node_modules/left-pad", &[]),
                ("//web:node_modules/react", &[]),
            ],
        };
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        let mut out = Vec::new();
        emit_text(&mut out, &found).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out),
            format!(
                "unused: crates: regex (declared in rs/{cargo}:6): no target uses it; if needed, add @crates//regex to deps or data\nunused: npm: left-pad (declared in web/{npm}:3): no target uses it; if needed, add //web:node_modules/left-pad to deps or data\nnot checked: npm: tools/{npm}: no targets under tools\n"
            )
        );
    }

    #[test]
    fn a_target_dep_keeps_the_go_modules_it_names() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        write_file(
            root,
            manifest_of(Ecosystem::Go),
            "module example.com/app\n\ngo 1.22\n\nrequire (\n\tgithub.com/a/b v1.0.0\n\tgithub.com/c/d v1.0.0\n)\n",
        );
        let resolved = [target("go", Ecosystem::Go, manifest_of(Ecosystem::Go))];
        let none = find(root, &resolved, &NoQuery, &[]).expect("graph");
        assert_eq!(names(&none), ["github.com/a/b", "github.com/c/d"]);
        let query = Labels {
            idle: "",
            used: "@@gazelle++go_deps+com_github_a_b//pkg:pkg\n",
        };
        let labeled = find(root, &resolved, &query, &[]).expect("graph");
        assert_eq!(names(&labeled), ["github.com/c/d"]);
    }

    #[test]
    fn lists_a_hub_label_the_manifest_does_not_declare() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let resolved = cargo_set(
            root,
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\n",
        );
        let labels = at_hub("cargo", "@{hub}//serde:serde\n@{hub}//regex:regex\n");
        let regex = at_hub("cargo", "@{hub}//regex:regex");
        let query = GraphRules {
            hub: &labels,
            rules: &[
                ("//web:bin", &[&regex]),
                ("//app:bin", &["//app:main.rs", &regex]),
                ("//app:aaa", &["//app:bin"]),
            ],
        };
        let found = find_missing(root, &resolved, &query, &[]).expect("hubs");
        let mut out = Vec::new();
        emit_missing_text(&mut out, &found).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out),
            "missing: crates: regex (used by //app:bin)\n"
        );
        let none = find_missing(root, &resolved, &NoQuery, &[]).expect("graph");
        assert_eq!(none, []);
    }

    #[test]
    fn a_hub_crate_no_rule_depends_on_is_unused() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let resolved = cargo_set(
            root,
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\nregex = \"1\"\n",
        );
        let serde = at_hub("cargo", "@{hub}//serde:serde");
        let query = GraphRules {
            hub: &at_hub("cargo", "@{hub}//serde:serde\n@{hub}//regex:regex\n"),
            rules: &[("//rs:bin", &["@other//regex:regex", &serde])],
        };
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(names(&found), ["regex"]);
    }

    #[test]
    fn a_crate_found_by_import_and_by_label_is_listed_once() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let resolved = cargo_set(
            root,
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\n",
        );
        write_file(
            root,
            &format!("rs/{}", Ecosystem::Cargo.lockfile()),
            "version = 3\n\n[[package]]\nname = \"regex\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n",
        );
        write_file(root, "rs/src/lib.rs", "use regex::Regex;\n");
        let by_import = find_missing(root, &resolved, &NoQuery, &[]).expect("hubs");
        assert_eq!(by_import.len(), 1);
        assert!(matches!(by_import[0].via, Via::Import { .. }));
        let labels = at_hub("cargo", "@{hub}//regex:regex\n");
        let query = Labels {
            idle: "",
            used: &labels,
        };
        let found = find_missing(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(found.len(), 1);
        assert!(matches!(found[0].via, Via::Label(_)));
    }

    fn assert_unread<T>(result: Result<T, DxError>, kind: ErrorKind, path: &str)
    where
        T: fmt::Debug,
    {
        let error = result.expect_err("a file dx cannot use");
        assert_eq!(error.kind(), kind, "{error:?}");
        assert!(
            error.message().starts_with(&format!("read {path}: ")),
            "{error:?}"
        );
    }

    #[test]
    fn a_file_dx_cannot_use_is_named_and_exits_by_cause() {
        enum Content {
            Directory,
            Missing,
            Text(&'static str),
        }
        let manifest = format!("rs/{}", manifest_of(Ecosystem::Cargo));
        let lock = format!("rs/{}", Ecosystem::Cargo.lockfile());
        for (content, kind) in [
            (Content::Text("[[package\n"), ErrorKind::Failure),
            (Content::Missing, ErrorKind::Failure),
            (Content::Directory, ErrorKind::Infra),
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let root = dir.path();
            let resolved = cargo_set(root, "[package]\nname = \"x\"\n");
            write_file(root, &lock, "version = 3\n");
            let path = root.join(&manifest);
            fs::remove_file(&path).unwrap();
            match content {
                Content::Directory => fs::create_dir_all(&path).unwrap(),
                Content::Missing => {}
                Content::Text(text) => fs::write(&path, text).unwrap(),
            }
            assert_unread(find(root, &resolved, &NoBazel, &[]), kind, &manifest);
            assert_unread(
                find_missing(root, &resolved, &NoBazel, &[]),
                kind,
                &manifest,
            );
        }
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let resolved = cargo_set(root, "[package]\nname = \"x\"\n");
        write_file(root, &lock, "[[package\n");
        assert_unread(
            find_missing(root, &resolved, &NoQuery, &[]),
            ErrorKind::Failure,
            &lock,
        );
    }

    #[test]
    fn a_set_dx_could_not_read_leaves_the_others_checked() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let mut resolved = cargo_set(root, "[package\n");
        resolved[0].set.unread = Some(DependencySetsError::InvalidToml {
            detail: "line 1".to_owned(),
            line: Some(1),
            rel: "rs/Cargo.toml".to_owned(),
        });
        write_file(root, &format!("rs/{}", Ecosystem::Cargo.lockfile()), "");
        let go = format!("svc/{}", manifest_of(Ecosystem::Go));
        write_file(
            root,
            &go,
            "module example.com/svc\n\ngo 1.22\n\nrequire github.com/a/b v1.0.0\n",
        );
        write_file(
            root,
            "svc/main.go",
            "package main\n\nimport \"github.com/c/d\"\n",
        );
        resolved.push(target("go", Ecosystem::Go, &go));
        let unused = find(root, &resolved, &NoQuery, &[]).expect("unused");
        let missing = find_missing(root, &resolved, &NoQuery, &[]).expect("missing");
        assert_eq!(
            unused
                .unused
                .iter()
                .map(|dep| (dep.set.as_str(), dep.name.as_str()))
                .chain(
                    missing
                        .iter()
                        .map(|dep| (dep.set.as_str(), dep.name.as_str()))
                )
                .collect::<Vec<_>>(),
            [("go", "github.com/a/b"), ("go", "github.com/c/d")]
        );
    }

    #[test]
    fn an_unreadable_source_fails_naming_the_source_not_the_manifest() {
        let workspace = Path::new("ws");
        let error = dx_depcheck::DepcheckError::SourcesIo {
            path: workspace.join("rs").join("src").join("lib.rs"),
            source: io::Error::other("denied"),
        };
        assert_eq!(
            depcheck_failed(workspace, "rs/Cargo.toml", Some("rs/Cargo.lock"), error),
            DxError::infra("read rs/src/lib.rs: unreadable sources: denied")
                .with_location(Some(Location::new("rs/src/lib.rs")))
        );
    }

    #[test]
    fn lists_a_d_import_that_only_the_selections_file_names() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest = format!("d/{}", manifest_of(Ecosystem::Dub));
        let locks = ["d/dub.lock.json", "d/dub.selections.json"];
        write_file(root, &manifest, "{}\n");
        write_file(root, locks[0], "{\"packages\": []}\n");
        write_file(root, locks[1], "{\"versions\": {\"semver\": \"0.8.0\"}}\n");
        write_file(root, "d/source/app.d", "module app;\n\nimport semver;\n");
        let mut resolved = target("d", Ecosystem::Dub, &manifest);
        resolved.set.locks = locks.map(str::to_owned).to_vec();
        let found = find_missing(root, &[resolved], &NoBazel, &[]).expect("missing");
        let named: Vec<&str> = found.iter().map(|dep| dep.name.as_str()).collect();
        assert_eq!(named, ["semver"]);
    }

    #[test]
    fn a_hub_whose_module_file_cannot_be_read_fails_instead_of_having_no_unused_dep() {
        let uv = "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = HUB)\n";
        let maven = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"maven\", artifacts = ARTIFACTS)\n";
        let cargo = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = HUB)\n";
        for (ecosystem, manifest, computed) in [
            (Ecosystem::Uv, "py/pyproject.toml", uv),
            (Ecosystem::Maven, "MODULE.bazel", maven),
            (Ecosystem::Cargo, "rs/Cargo.toml", cargo),
        ] {
            for module in [Some(computed), Some("module(\n"), None] {
                let dir = dx_test_scratch::tempdir("dx-exec-update-");
                let root = dir.path();
                match module {
                    Some(text) => write_file(root, "MODULE.bazel", text),
                    None => fs::create_dir_all(root.join("MODULE.bazel")).expect("folder"),
                }
                let mut set = target("set", ecosystem, manifest);
                set.set.repository = Some("maven".to_owned());
                let wanted = declared_deps(
                    root,
                    &set.set,
                    depcheck_language(&set.set)
                        .expect("known")
                        .expect("covered"),
                    manifest,
                    &BTreeMap::new(),
                );
                let error = hub_of(root, &set.set, manifest)
                    .err()
                    .or_else(|| wanted.err())
                    .unwrap_or_else(|| panic!("{ecosystem:?} {module:?} is no error"));
                assert!(
                    error.to_string().contains("MODULE.bazel")
                        || error
                            .location()
                            .is_some_and(|at| at.file() == "MODULE.bazel")
                        || module == Some(computed),
                    "{ecosystem:?} {module:?}: {error}"
                );
            }
        }
    }

    #[test]
    fn an_opam_set_is_not_checked_for_missing_packages() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let locks = ["app/opam.lock.json", "app/app.opam.locked"];
        write_file(root, "app/app.opam", "depends: [\n  \"astring\"\n]\n");
        write_file(root, locks[0], "{\"packages\": []}\n");
        write_file(
            root,
            locks[1],
            "depends: [\n  \"astring\" {= \"0.8.5\"}\n  \"either\" {= \"1.0.0\"}\n]\n",
        );
        write_file(root, "app/main.ml", "open Astring\nopen Either\n");
        let mut resolved = target("app", Ecosystem::Opam, "app/app.opam");
        resolved.set.locks = locks.map(str::to_owned).to_vec();
        let found = find_missing(root, &[resolved], &NoBazel, &[]).expect("missing");
        assert_eq!(found.len(), 0);
    }

    #[test]
    fn lists_a_go_import_that_no_require_covers() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        write_file(
            root,
            &format!("svc/{}", manifest_of(Ecosystem::Go)),
            "module example.com/svc\n\ngo 1.22\n",
        );
        write_file(
            root,
            "svc/main.go",
            "package main\n\nimport (\n\t\"fmt\"\n\t\"github.com/c/d\"\n)\n",
        );
        let resolved = [target(
            "go",
            Ecosystem::Go,
            &format!("svc/{}", manifest_of(Ecosystem::Go)),
        )];
        let found = find_missing(root, &resolved, &NoBazel, &[]).expect("hubs");
        let mut out = Vec::new();
        emit_missing_text(&mut out, &found).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out),
            "missing: go: github.com/c/d (imported in svc/main.go:5)\n"
        );
    }
}
