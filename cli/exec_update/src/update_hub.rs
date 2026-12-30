use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::OnceCell;
use dx_adopt::dependency_sets::{
    self, DependencySet, Ecosystem, GO_CONFIG_REPOSITORY, ResolvedSet, go_repository_names,
    json_locks,
};
use dx_depcheck::{DeclaredDep, HubLabels, Origin, WorkspaceCrate, depcheck_failed};
use dx_ecosystems::Language;
use dx_error::DxError;
use dx_exec_core::lock_files::match_length;
use dx_lock::check::MAVEN_ADDED_BY_DX;
use dx_path::label::{Label, Repo};
use std::path::Path;

use crate::guard::package_manifests;
use crate::update_graph::Graph;
use crate::update_outdated::named_module_files;
use crate::update_registries::manifest_for;

const BAZELRC: &str = ".bazelrc";

pub(super) enum HubState {
    Absent,
    Ready(Box<Hub>),
    Unlocked(Option<String>),
}

pub(super) struct Hub {
    alias: Option<String>,
    declared: Vec<DeclaredDep>,
    manifests: Vec<String>,
    named: BTreeMap<String, String>,
    own: Vec<HubLabels>,
    pinned: BTreeSet<String>,
    siblings: Vec<Table>,
    unknown: Option<String>,
    used: BTreeSet<String>,
    vouched: BTreeSet<String>,
    visible: BTreeMap<String, String>,
}

struct Table {
    labels: Vec<HubLabels>,
    manifests: Vec<String>,
}

struct Named {
    file: String,
    text: String,
}

pub(super) struct Hubs<'q> {
    graph: &'q Graph<'q>,
    named: OnceCell<Result<Vec<Named>, DxError>>,
    sets: OnceCell<Result<Vec<DependencySet>, DxError>>,
}

impl Hub {
    pub(super) fn locked(&self, dep: &DeclaredDep) -> Option<&str> {
        self.own.iter().find_map(|table| table.locked(dep))
    }

    pub(super) fn is_local(&self, package: &str) -> bool {
        self.own.iter().any(|table| table.is_local(package))
    }

    pub(super) fn uses(&self, package: &str) -> bool {
        self.used.contains(package)
    }

    pub(super) fn named_in(&self, package: &str) -> Option<&str> {
        self.named.get(package).map(String::as_str)
    }

    pub(super) fn unknown(&self) -> Option<&str> {
        self.unknown.as_deref()
    }

    pub(super) fn label_of(&self, package: &str) -> Option<String> {
        let label = self.own.iter().find_map(|table| table.label_of(package))?;
        if label.starts_with('@') {
            return Some(label.to_owned());
        }
        let alias = self.alias.as_deref()?;
        Some(format!("@{alias}{label}"))
    }

    pub(super) fn undeclared(&self) -> impl Iterator<Item = (&str, &str)> {
        let brought: BTreeSet<String> = self
            .vouched
            .iter()
            .flat_map(|package| self.brought_by(package))
            .collect();
        self.visible
            .iter()
            .map(|(package, label)| (package.as_str(), label.as_str()))
            .filter(move |&(package, _)| {
                self.may_add(package)
                    && !self.pinned.contains(package)
                    && !self.is_declared(package)
                    && !brought.contains(package)
                    && !MAVEN_ADDED_BY_DX.contains(&package)
            })
    }

    fn declared_packages(&self) -> impl Iterator<Item = &str> {
        self.declared.iter().filter_map(|dep| self.locked(dep))
    }

    fn requires(&self, package: &str) -> impl Iterator<Item = &str> {
        self.own.iter().flat_map(|table| table.requires(package))
    }

    fn brought_by(&self, package: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut queue = vec![package];
        while let Some(from) = queue.pop() {
            for wanted in self.requires(from) {
                if found.insert(wanted.to_owned()) {
                    queue.push(wanted);
                }
            }
        }
        found
    }

    fn providers(&self, package: &str) -> Vec<String> {
        if self.is_declared(package) {
            return Vec::new();
        }
        let added = MAVEN_ADDED_BY_DX.contains(&package);
        let bringing: Vec<&str> = self
            .declared_packages()
            .filter(|declared| {
                self.brought_by(declared).contains(package)
                    || (added && self.requires(package).any(|wanted| wanted == *declared))
            })
            .collect();
        if bringing
            .iter()
            .any(|declared| self.used.contains(*declared))
        {
            return Vec::new();
        }
        bringing.into_iter().map(str::to_owned).collect()
    }

    // Why: a target depends on the artifact with the classes, not on the one that brings it in.
    fn use_providers(&mut self) {
        let used: Vec<String> = self
            .used
            .iter()
            .flat_map(|package| self.providers(package))
            .collect();
        let named: Vec<(String, String)> = self
            .named
            .iter()
            .flat_map(|(package, file)| {
                self.providers(package)
                    .into_iter()
                    .map(|provider| (provider, file.clone()))
            })
            .collect();
        self.vouched = used
            .iter()
            .chain(named.iter().map(|(provider, _)| provider))
            .filter(|provider| !self.used.contains(*provider))
            .cloned()
            .collect();
        self.used.extend(used);
        for (provider, file) in named {
            let _first = self.named.entry(provider).or_insert(file);
        }
    }

    pub(super) fn may_add(&self, package: &str) -> bool {
        self.own.iter().any(|table| table.knows(package)) && !self.is_local(package)
    }

    fn is_declared(&self, package: &str) -> bool {
        let siblings = self.siblings.iter().flat_map(|table| &table.labels);
        self.own.iter().chain(siblings).any(|table| {
            self.declared
                .iter()
                .any(|dep| table.locked(dep) == Some(package))
        })
    }

    // Why: sets that share a hub all know the package, and only one of them should gain it.
    pub(super) fn is_nearest(&self, package: &str, user: &str) -> bool {
        let others = self
            .siblings
            .iter()
            .filter(|table| table.labels.iter().any(|labels| labels.knows(package)))
            .flat_map(|table| &table.manifests);
        let mut manifests: Vec<String> = self.manifests.iter().chain(others).cloned().collect();
        manifests.sort();
        manifest_for(&manifests, user).is_some_and(|nearest| self.manifests.contains(nearest))
    }

    // Why: go_deps lets a bazel_dep provide a required module, so its labels name the dep.
    fn use_provided_by(&mut self, modules: &BTreeMap<String, String>, label: &Label<'_>) {
        let Some(module) = module_of(modules, label) else {
            return;
        };
        let provided: Vec<String> = self
            .declared
            .iter()
            .filter_map(|dep| self.locked(dep))
            .filter(|package| provides(module, package))
            .map(str::to_owned)
            .collect();
        self.used.extend(provided);
    }

    fn twins(&self, package: &str) -> Vec<String> {
        self.own
            .iter()
            .flat_map(|table| table.twins(package))
            .map(str::to_owned)
            .collect()
    }

    pub(super) fn may_be_for_features(&self, dep: &DeclaredDep) -> bool {
        dep.features
            && self
                .locked(dep)
                .is_some_and(|package| self.own.iter().any(|table| table.is_indirect(package)))
    }

    fn bundled(&self, label: &Label<'_>, repo: &str) -> BTreeSet<String> {
        self.own
            .iter()
            .flat_map(|table| table.bundled(label, repo))
            .map(str::to_owned)
            .collect()
    }

    fn package(&self, label: &Label<'_>, repo: &str, hub: Option<&str>) -> Option<String> {
        let siblings = self.siblings.iter().flat_map(|table| &table.labels);
        self.own
            .iter()
            .chain(siblings)
            .find_map(|table| package_in(table, label, repo, hub))
            .map(str::to_owned)
    }
}

impl<'q> Hubs<'q> {
    pub(super) const fn new(graph: &'q Graph<'q>) -> Self {
        Self {
            graph,
            named: OnceCell::new(),
            sets: OnceCell::new(),
        }
    }

    pub(super) fn of(&self, set: &ResolvedSet) -> Result<HubState, DxError> {
        let workspace = self.graph.workspace();
        let sets = self.sets()?;
        let Some(own) = sets.iter().find(|candidate| {
            candidate.name == set.name
                && candidate.ecosystem == set.ecosystem
                && !candidate.hub.imports.is_empty()
        }) else {
            return Ok(HubState::Absent);
        };
        let mut declared = declared_in(workspace, own)?;
        let tables = match read_tables(workspace, own, &declared)? {
            Ok(tables) => tables,
            Err(lock) => return Ok(HubState::Unlocked(lock)),
        };
        let mut siblings = Vec::new();
        for other in sets.iter().filter(|other| shares_hub(own, other)) {
            let deps = declared_in(workspace, other)?;
            if let Ok(labels) = read_tables(workspace, other, &deps)? {
                siblings.push(Table {
                    labels,
                    manifests: other.manifests.clone(),
                });
            }
            declared.extend(deps);
        }
        let hub_name = own.hub.name.as_deref();
        let alias = own
            .hub
            .imports
            .iter()
            .find(|import| hub_name == Some(import.repo.as_str()))
            .map(|import| import.alias.clone());
        let mut hub = Hub {
            alias,
            declared,
            manifests: own.manifests.clone(),
            named: BTreeMap::new(),
            own: tables,
            pinned: BTreeSet::new(),
            siblings,
            unknown: None,
            used: BTreeSet::new(),
            vouched: BTreeSet::new(),
            visible: BTreeMap::new(),
        };
        let modules = if own.ecosystem == Ecosystem::Go {
            bazel_modules(workspace)?
        } else {
            BTreeMap::new()
        };
        for text in self.graph.direct_deps()? {
            let Some(label) = Label::parse(text) else {
                continue;
            };
            hub.use_provided_by(&modules, &label);
            let Some(repo) = repo_in(sets, own, &label) else {
                continue;
            };
            let bundled = hub.bundled(&label, repo);
            if !bundled.is_empty() {
                hub.used.extend(bundled);
                continue;
            }
            if let Some(package) = hub.package(&label, repo, hub_name) {
                if matches!(label.repo, Repo::Apparent(_)) {
                    let _first = hub
                        .visible
                        .entry(package.clone())
                        .or_insert_with(|| text.to_owned());
                }
                hub.used.extend(hub.twins(&package));
                let _new = hub.used.insert(package);
            } else if is_unknown(own, &label) {
                let _first = hub.unknown.get_or_insert_with(|| text.to_owned());
            }
        }
        for Named { file, text } in self.named()? {
            let Some(label) =
                Label::parse(text).filter(|_| text.contains("//") || text.starts_with('@'))
            else {
                if own.ecosystem == Ecosystem::Maven {
                    hub.pinned.extend(maven_package(text));
                }
                continue;
            };
            hub.use_provided_by(&modules, &label);
            let Some(repo) = repo_in(sets, own, &label) else {
                continue;
            };
            let bundled = hub.bundled(&label, repo);
            if !bundled.is_empty() {
                for package in bundled {
                    let _first = hub.named.entry(package).or_insert_with(|| file.clone());
                }
                continue;
            }
            if let Some(package) = hub.package(&label, repo, hub_name) {
                for twin in hub.twins(&package) {
                    let _first = hub.named.entry(twin).or_insert_with(|| file.clone());
                }
                let _first = hub.named.entry(package).or_insert_with(|| file.clone());
            } else if is_unknown(own, &label) {
                let _first = hub.unknown.get_or_insert_with(|| text.clone());
            }
        }
        if own.ecosystem == Ecosystem::Maven {
            hub.use_providers();
        }
        Ok(HubState::Ready(Box::new(hub)))
    }

    pub(super) fn file_naming(&self, dir: &str, target: &str) -> Result<Option<&str>, DxError> {
        Ok(self
            .named()?
            .iter()
            .find(|named| {
                named.text.contains("//")
                    && Label::parse(&named.text).is_some_and(|label| {
                        matches!(
                            label.repo,
                            Repo::Local | Repo::Apparent("") | Repo::Canonical("")
                        ) && label.package == dir
                            && label.name == target
                    })
            })
            .map(|named| named.file.as_str()))
    }

    fn sets(&self) -> Result<&[DependencySet], DxError> {
        self.sets
            .get_or_init(|| {
                dependency_sets::load(self.graph.workspace())
                    .map(|found| found.map(|registry| registry.sets).unwrap_or_default())
                    .map_err(|error| DxError::from(&error))
            })
            .as_deref()
            .map_err(Clone::clone)
    }

    fn named(&self) -> Result<&[Named], DxError> {
        self.named
            .get_or_init(|| {
                let workspace = self.graph.workspace();
                let mut found = Vec::new();
                for (file, module) in named_module_files(workspace)? {
                    found.extend(module.strings().into_iter().map(|text| Named {
                        file: file.clone(),
                        text: text.to_owned(),
                    }));
                }
                let flags = dx_adopt::bazelrc_flag_labels(workspace)?;
                found.extend(flags.into_iter().map(|text| Named {
                    file: BAZELRC.to_owned(),
                    text,
                }));
                let scripts = dx_adopt::script_labels(workspace)?;
                found.extend(scripts.into_iter().map(|(file, text)| Named { file, text }));
                Ok(found)
            })
            .as_deref()
            .map_err(Clone::clone)
    }
}

fn package_in<'table>(
    table: &'table HubLabels,
    label: &Label<'_>,
    repo: &str,
    hub: Option<&str>,
) -> Option<&'table str> {
    let within = Label {
        repo: Repo::Canonical(repo),
        ..*label
    };
    let suffix = hub.and_then(|name| repo.strip_prefix(name)).unwrap_or("");
    let Some(package) = suffix.strip_prefix("__") else {
        return table.package(&within);
    };
    let whole = |folder, name| Label {
        name,
        package: folder,
        ..within
    };
    table
        .package(&whole("", package))
        .or_else(|| table.package(&whole(package, package)))
}

fn repo_of<'name>(set: &'name DependencySet, label: &Label<'name>) -> Option<&'name str> {
    match label.repo {
        Repo::Apparent(name) => set
            .hub
            .imports
            .iter()
            .find(|import| import.alias == name)
            .map(|import| import.repo.as_str()),
        Repo::Canonical(name) => name.rsplit('+').next(),
        Repo::Local => None,
    }
}

fn repo_in<'name>(
    sets: &'name [DependencySet],
    own: &'name DependencySet,
    label: &Label<'name>,
) -> Option<&'name str> {
    let repo = repo_of(own, label).filter(|repo| *repo != GO_CONFIG_REPOSITORY)?;
    let length = match_length(&own.hub, repo)?;
    let has_closer = sets
        .iter()
        .filter(|other| other.ecosystem == own.ecosystem && other.hub.name != own.hub.name)
        .filter_map(|other| match_length(&other.hub, repo_of(other, label)?))
        .any(|other| other > length);
    (!has_closer).then_some(repo)
}

// Why: a canonical name does not say its hub when the hub has none, as with Go modules.
fn is_unknown(own: &DependencySet, label: &Label<'_>) -> bool {
    let is_file = [".bzl", ".bazel"]
        .iter()
        .any(|suffix| label.name.ends_with(suffix));
    !is_file && (own.hub.name.is_some() || matches!(label.repo, Repo::Apparent(_)))
}

fn bazel_modules(workspace: &Path) -> Result<BTreeMap<String, String>, DxError> {
    let mut found = BTreeMap::new();
    for (_, file) in named_module_files(workspace)? {
        for call in file.calls_named("bazel_dep") {
            if let Some(name) = call.str("name") {
                let repo = call.str("repo_name").unwrap_or(name);
                let _first = found.insert(repo.to_owned(), name.to_owned());
            }
        }
    }
    Ok(found)
}

fn module_of<'modules>(
    modules: &'modules BTreeMap<String, String>,
    label: &Label<'_>,
) -> Option<&'modules str> {
    match label.repo {
        Repo::Apparent(repo) => modules.get(repo).map(String::as_str),
        Repo::Canonical(repo) => {
            let (name, version) = repo.split_once('+')?;
            modules
                .values()
                .find(|module| *module == name && !version.contains('+'))
                .map(String::as_str)
        }
        Repo::Local => None,
    }
}

fn provides(module: &str, package: &str) -> bool {
    let major = |part: &str| {
        part.strip_prefix('v')
            .is_some_and(|number| number.parse::<u32>().is_ok())
    };
    let Some(last) = package.rsplit('/').find(|part| !major(part)) else {
        return false;
    };
    let last = last.replace(['-', '.'], "_");
    last == module || last.strip_prefix("bazel_") == Some(module)
}

fn shares_hub(own: &DependencySet, other: &DependencySet) -> bool {
    other.ecosystem == own.ecosystem
        && other.name != own.name
        && own.hub.name.is_some()
        && other.hub.name == own.hub.name
        && other.unread.is_none()
}

fn maven_package(text: &str) -> Option<String> {
    let mut parts = text.split(':');
    let (group, artifact) = (parts.next()?, parts.next()?);
    (!group.is_empty() && !artifact.is_empty()).then(|| format!("{group}:{artifact}"))
}

fn lock_of(set: &ResolvedSet) -> Option<&str> {
    json_locks(set)
        .find(|lock| lock.ends_with(".lock.json"))
        .or_else(|| json_locks(set).next())
        .or_else(|| set.locks.first())
        .map(String::as_str)
}

fn read_tables(
    workspace: &Path,
    own: &DependencySet,
    declared: &[DeclaredDep],
) -> Result<Result<Vec<HubLabels>, Option<String>>, DxError> {
    let set = ResolvedSet::of(own);
    let read = |lock: &str, names: &BTreeMap<&str, &str>| {
        HubLabels::read(set.ecosystem, workspace, lock, declared, names)
            .map_err(|error| depcheck_failed(lock, Some(lock), error))
    };
    if set.ecosystem == Ecosystem::Go {
        let names =
            go_repository_names(workspace, &set.name).map_err(|error| DxError::from(&error))?;
        let names = names
            .iter()
            .map(|(module, name)| (module.as_str(), name.as_str()))
            .collect();
        return set
            .manifests
            .iter()
            .map(|manifest| read(manifest, &names))
            .collect::<Result<_, _>>()
            .map(Ok);
    }
    let Some(lock) = lock_of(&set) else {
        return Ok(Err(None));
    };
    if !workspace.join(lock).exists() {
        return Ok(Err(Some(lock.to_owned())));
    }
    Ok(Ok(vec![read(lock, &BTreeMap::new())?]))
}

pub(super) struct Inherited {
    crates: BTreeMap<String, WorkspaceCrate>,
    modules: BTreeSet<String>,
}

impl Inherited {
    pub(super) fn read(
        workspace: &Path,
        ecosystem: Ecosystem,
        manifests: &[String],
    ) -> Result<Self, DxError> {
        let mut crates = BTreeMap::new();
        let mut modules = BTreeSet::new();
        for manifest in manifests {
            let path = workspace.join(manifest);
            let unreadable = |error| depcheck_failed(manifest, None, error);
            match ecosystem {
                Ecosystem::Cargo => {
                    crates.extend(dx_depcheck::workspace_crates(&path).map_err(unreadable)?);
                }
                Ecosystem::Go => {
                    let _new = modules.insert(dx_depcheck::go_module(&path).map_err(unreadable)?);
                }
                _ => {}
            }
        }
        Ok(Self { crates, modules })
    }

    pub(super) fn declared(
        &self,
        workspace: &Path,
        language: Language,
        manifest: &str,
    ) -> Result<Vec<DeclaredDep>, DxError> {
        let mut declared = dx_depcheck::declared(language, &workspace.join(manifest))
            .map_err(|error| depcheck_failed(manifest, None, error))?;
        for dep in &mut declared {
            if self.modules.contains(&dep.hub) {
                dep.origin = Origin::Path;
            }
            if dep.origin == Origin::Workspace
                && let Some(found) = self.crates.get(&dep.name)
            {
                dep.hub.clone_from(&found.package);
                dep.features |= found.has_features;
                dep.origin = if found.is_path {
                    Origin::Path
                } else {
                    Origin::Registry
                };
            }
        }
        Ok(declared)
    }
}

// Why: a member can belong to another set, so its packages count as declared but are never judged.
fn declared_in(workspace: &Path, set: &DependencySet) -> Result<Vec<DeclaredDep>, DxError> {
    let Some(language) = dx_depcheck::manifest_language(set.ecosystem) else {
        return Ok(Vec::new());
    };
    let mut manifests = package_manifests(workspace, set.ecosystem, &set.manifests)?;
    let members =
        dependency_sets::locked_members(workspace, set).map_err(|error| DxError::from(&error))?;
    for member in members {
        if !manifests.contains(&member) && workspace.join(&member).is_file() {
            manifests.push(member);
        }
    }
    let inherited = Inherited::read(workspace, set.ecosystem, &manifests)?;
    let mut found = Vec::new();
    for manifest in &manifests {
        found.extend(inherited.declared(workspace, language, manifest)?);
    }
    Ok(found)
}

#[cfg(test)]
#[path = "update_hub_tests.rs"]
mod tests;
