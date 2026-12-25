use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::{OnceCell, RefCell};
use core::iter;
use core::mem;
use dx_adopt::dependency_sets::{
    self, Ecosystem, HexBackend, ResolvedSet, ResolvedTarget, Selection, cargo_fetch_repository,
    hex_backend,
};
use dx_atomic_fs::path_io::if_exists;
use dx_ecosystems::Language;
use dx_error::notice::NoticeCode;
use dx_error::{DxError, Location};
use dx_exec_core::common::{check_stdout_write, emit_built};
use dx_module_bazel::ModuleFile;
use dx_output::{NoticeEvent, notice_event};
use dx_path::label::Label;
use dx_path::posix;
use dx_plan::resolve::{QueryRunner, direct_inputs, run_label_query_file};
use std::fs;
use std::io::Write;
use std::path::Path;

use crate::update_outdated::module_files;

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Unused {
    pub line: usize,
    pub manifest: String,
    pub name: String,
    pub set: String,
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

struct Graph<'q> {
    inputs: OnceCell<Option<BTreeMap<String, Vec<String>>>>,
    query: &'q dyn QueryRunner,
    seen: RefCell<BTreeMap<String, Option<Vec<String>>>>,
    startup: &'q [String],
    workspace: &'q Path,
}

impl<'q> Graph<'q> {
    fn new(workspace: &'q Path, query: &'q dyn QueryRunner, startup: &'q [String]) -> Self {
        Self {
            inputs: OnceCell::new(),
            query,
            seen: RefCell::default(),
            startup,
            workspace,
        }
    }

    fn inputs(&self) -> Option<&BTreeMap<String, Vec<String>>> {
        self.inputs
            .get_or_init(|| direct_inputs(self.workspace, self.query, self.startup).ok())
            .as_ref()
    }

    fn direct_deps(&self) -> Option<BTreeSet<&str>> {
        Some(
            self.inputs()?
                .iter()
                .flat_map(|(rule, inputs)| iter::once(rule).chain(inputs))
                .map(String::as_str)
                .collect(),
        )
    }

    fn first_user(&self, label: &str) -> Option<&str> {
        self.inputs()?
            .iter()
            .find(|(rule, inputs)| *rule != label && inputs.iter().any(|input| input == label))
            .map(|(rule, _)| rule.as_str())
    }

    fn labels(&self, expression: &str) -> Option<Vec<String>> {
        if let Some(known) = self.seen.borrow().get(expression) {
            return known.clone();
        }
        let labels = run_label_query_file(
            expression,
            expression,
            self.workspace,
            self.query,
            self.startup,
        )
        .ok();
        let _unused = self
            .seen
            .borrow_mut()
            .insert(expression.to_owned(), labels.clone());
        labels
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

fn graph_only(ecosystem: Ecosystem) -> bool {
    ecosystem.graph_only()
}

fn uv_hub(modules: &[ModuleFile], manifest: &str) -> Option<String> {
    modules
        .iter()
        .filter_map(|module| module.uv_projects().ok())
        .flatten()
        .find(|project| {
            dx_module_bazel::label_path(project.pyproject)
                .is_ok_and(|path_value| path_value == manifest)
        })
        .map(|project| project.hub_name.to_owned())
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

fn manifest_dir(manifest: &str) -> &str {
    manifest.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn hub_scope(
    workspace: &Path,
    set: &ResolvedSet,
    manifest: &str,
) -> Result<Option<String>, DxError> {
    Ok(match set.ecosystem {
        Ecosystem::Cargo => {
            cargo_fetch_repository(workspace, set).map(|hub| format!("@{hub}//..."))
        }
        Ecosystem::Maven => set.repository.as_deref().map(|hub| format!("@{hub}//:*")),
        Ecosystem::Uv => {
            uv_hub(&module_files(workspace)?, manifest).map(|hub| format!("@{hub}//..."))
        }
        Ecosystem::Npm => Some(format!("//{}:*", manifest_dir(manifest))),
        Ecosystem::Nuget => {
            let hubs = nuget_hubs(workspace, set)?;
            (!hubs.is_empty()).then(|| {
                hubs.iter()
                    .map(|hub| format!("{hub}//..."))
                    .collect::<Vec<_>>()
                    .join(" + ")
            })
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
        | Ecosystem::Bicep => None,
    })
}

fn used_labels(
    target: &ResolvedTarget,
    scope: &str,
    graph: &Graph<'_>,
) -> Option<BTreeMap<String, String>> {
    let deps = graph.direct_deps()?;
    let mut labels = graph.labels(scope)?;
    labels.retain(|label| deps.contains(label.as_str()));
    if target.set.ecosystem == Ecosystem::Cargo {
        let mut used = BTreeMap::new();
        for label in &labels {
            if let Some(name) = crate_name(label) {
                let _unused2 = used
                    .entry(format!(":{name}"))
                    .or_insert_with(|| label.clone());
            }
        }
        return (!used.is_empty()).then_some(used);
    }
    let mut used = BTreeMap::new();
    for label in &labels {
        if let Some(key) = label_key(label) {
            let _unused3 = used.entry(key).or_insert_with(|| label.clone());
        }
    }
    Some(used)
}

fn maven_declared(module: &ModuleFile, repository: &str) -> Option<Vec<dx_depcheck::DeclaredDep>> {
    let mut out = Vec::new();
    for artifact in module.maven_artifacts_of(repository).ok()? {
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
        out.push(dx_depcheck::DeclaredDep {
            name: coordinate.clone(),
            hub: coordinate,
            line,
        });
    }
    Some(out)
}

fn underscored(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect()
}

fn dep_keys(ecosystem: Ecosystem, dir: &str, dep: &dx_depcheck::DeclaredDep) -> Vec<String> {
    match ecosystem {
        Ecosystem::Cargo => vec![
            format!(":{}", dep.hub),
            format!(":{}", dep.hub.replace('-', "_")),
            format!(":{}", dep.hub.replace('_', "-")),
        ],
        Ecosystem::Uv => vec![dx_depcheck::normalize_py(&dep.hub)],
        Ecosystem::Npm => vec![format!("{dir}:node_modules/{}", dep.hub)],
        Ecosystem::Maven => vec![format!(":{}", underscored(&dep.hub))],
        Ecosystem::Nuget => vec![dep.hub.to_lowercase()],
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
        | Ecosystem::Bicep => Vec::new(),
    }
}

fn find_unused_in_graph(
    target: &ResolvedTarget,
    eco: Language,
    manifest: &str,
    path: &Path,
    workspace: &Path,
    used: &BTreeMap<String, String>,
) -> Result<Option<Vec<dx_depcheck::UnusedDep>>, DxError> {
    let ecosystem = target.set.ecosystem;
    let declared = if ecosystem == Ecosystem::Maven {
        let modules = module_files(workspace)?;
        target
            .set
            .repository
            .as_deref()
            .and_then(|repository| maven_declared(modules.first()?, repository))
    } else {
        let declared = dx_depcheck::declared(eco, path)
            .map_err(|error| depcheck_failed(workspace, manifest, None, error))?;
        Some(declared)
    };
    let dir = manifest_dir(manifest);
    Ok(declared.map(|deps| {
        deps.into_iter()
            .filter(|dep| {
                !dep_keys(ecosystem, dir, dep)
                    .iter()
                    .any(|key| used.contains_key(key))
            })
            .map(|dep| dx_depcheck::UnusedDep {
                name: dep.name,
                line: dep.line,
            })
            .collect()
    }))
}

fn go_repo_name(module: &str) -> String {
    let (host, rest) = module.split_once('/').unwrap_or((module, ""));
    let mut parts: Vec<&str> = host.split('.').collect();
    parts.reverse();
    underscored(&format!("{}/{rest}", parts.join(".")).replace('.', "_")).to_lowercase()
}

fn named_in_deps(
    target: &ResolvedTarget,
    eco: Language,
    manifest: &Path,
    graph: &Graph<'_>,
) -> Vec<String> {
    let Some(labels) = graph.direct_deps() else {
        return Vec::new();
    };
    let labels_next: Vec<String> = labels
        .iter()
        .map(|line_value| underscored(&line_value.to_lowercase()))
        .collect();
    let Ok(declared) = dx_depcheck::declared(eco, manifest) else {
        return Vec::new();
    };
    declared
        .into_iter()
        .filter(|dep| {
            let key = if target.set.ecosystem == Ecosystem::Go {
                go_repo_name(&dep.name)
            } else {
                underscored(&dep.name.to_lowercase())
            };
            labels_next.iter().any(|label| label.contains(&key))
        })
        .map(|dep| dep.name)
        .collect()
}

fn readable(resolved: &[ResolvedTarget]) -> impl Iterator<Item = &ResolvedTarget> {
    resolved.iter().filter(|target| target.set.unread.is_none())
}

pub(super) fn find(
    workspace: &Path,
    resolved: &[ResolvedTarget],
    query: &dyn QueryRunner,
    startup: &[String],
) -> Result<Vec<Unused>, DxError> {
    let graph = Graph::new(workspace, query, startup);
    let mut out = Vec::new();
    for target in readable(resolved) {
        let Some(eco) = depcheck_language(&target.set)? else {
            continue;
        };
        let set = target.set.name.as_str();
        for manifest in &target.set.manifests {
            let path = workspace.join(manifest);
            let root = path.parent().unwrap_or(workspace);
            let used = hub_scope(workspace, &target.set, manifest)?
                .and_then(|scope| used_labels(target, &scope, &graph));
            let from_graph = match used {
                Some(used) => find_unused_in_graph(target, eco, manifest, &path, workspace, &used)?,
                None => None,
            };
            let found = match from_graph {
                Some(found) => found,
                None if graph_only(target.set.ecosystem) => continue,
                None => dx_depcheck::find_unused(
                    eco,
                    &path,
                    root,
                    &named_in_deps(target, eco, &path, &graph),
                )
                .map_err(|error| depcheck_failed(workspace, manifest, None, error))?,
            };
            for dep in found {
                let wanted = match target.request {
                    Selection::Full => true,
                    Selection::Packages(ref names) => names.contains(&dep.name),
                };
                if wanted {
                    out.push(Unused {
                        set: set.to_owned(),
                        name: dep.name,
                        manifest: manifest.clone(),
                        line: dep.line,
                    });
                }
            }
        }
    }
    out.sort_by(|left_value, second| {
        (&left_value.set, &left_value.name).cmp(&(&second.set, &second.name))
    });
    out.dedup();
    Ok(out)
}

fn depcheck_failed(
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
            !graph_only(ecosystem)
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
                let wanted = match target.request {
                    Selection::Full => true,
                    Selection::Packages(ref names) => names.contains(&dep.name),
                };
                if !wanted {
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
    let workspace = graph.workspace;
    let ecosystem = target.set.ecosystem;
    let mut used = BTreeMap::new();
    let mut known = BTreeSet::new();
    for manifest in &target.set.manifests {
        let Some(labels) = hub_scope(workspace, &target.set, manifest)?
            .and_then(|scope| used_labels(target, &scope, graph))
        else {
            continue;
        };
        let declared = dx_depcheck::declared(eco, &workspace.join(manifest))
            .map_err(|error| depcheck_failed(workspace, manifest, None, error))?;
        let dir = manifest_dir(manifest);
        known.extend(
            declared
                .iter()
                .flat_map(|dep| dep_keys(ecosystem, dir, dep)),
        );
        used.extend(labels);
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
        let wanted = match target.request {
            Selection::Full => true,
            Selection::Packages(ref names) => names.iter().any(|n| n == name),
        };
        if !wanted {
            continue;
        }
        let consumer = graph.first_user(label).unwrap_or(label);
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

pub(super) fn emit_text(out: &mut dyn Write, unused: &[Unused]) -> Result<(), i32> {
    for item in unused {
        check_stdout_write(writeln!(
            out,
            "unused: {}: {} (declared in {}:{})",
            item.set, item.name, item.manifest, item.line
        ))?;
    }
    Ok(())
}

pub(super) fn emit_json(out: &mut dyn Write, unused: &[Unused]) -> Result<(), i32> {
    for item in unused {
        emit_built(
            out,
            notice_event(&NoticeEvent {
                scope: Some(vec![format!("{}:{}", item.set, item.name)]),
                ..NoticeEvent::warning(
                    NoticeCode::UpdateUnused,
                    format!(
                        "{} is unused (declared in {}:{})",
                        item.name, item.manifest, item.line
                    ),
                )
            }),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_env::NoBazel;
    use dx_adopt::dependency_sets::{DependencySet, DependencySetsError};
    use dx_adopt::lock_hubs;
    use dx_error::ErrorKind;
    use dx_plan::resolve::QueryResult;
    use dx_test_scratch::write_file;
    use std::io;
    use std::sync::Mutex;

    struct Labels<'input>(&'input str);

    struct HubAndRules<'input> {
        hub: &'input str,
        rules: &'input [(&'input str, &'input [&'input str])],
    }

    impl QueryRunner for HubAndRules<'_> {
        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            let stdout = if argv.iter().any(|arg| arg == "--output=streamed_jsonproto") {
                self.rules
                    .iter()
                    .map(|(name, inputs)| {
                        let rule = serde_json::json!({"name": name, "ruleInput": inputs});
                        serde_json::json!({"type": "RULE", "rule": rule}).to_string()
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                self.hub.to_owned()
            };
            Ok(QueryResult {
                code: Some(0),
                stdout: stdout.into_bytes(),
                stderr: Vec::new(),
            })
        }
    }

    impl QueryRunner for Labels<'_> {
        fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
            let inputs: Vec<&str> = self.0.lines().collect();
            HubAndRules {
                hub: self.0,
                rules: &[("//app:bin", &inputs)],
            }
            .run_query(argv, cwd)
        }
    }

    struct Recorded<'input>(Mutex<Vec<String>>, &'input str);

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
            Labels(self.1).run_query(argv, cwd)
        }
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
                scopes: Vec::new(),
                repository: None,
                unread: None,
            }),
            request: Selection::Full,
        }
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
        let query = Labels(
            "@@rules_rs++crate+crates//serde-1.0.229:serde-1.0.229\n@@rules_rs++crate+crates//cc:cc\n",
        );
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        let names: Vec<&str> = found.iter().map(|unit| unit.name.as_str()).collect();
        assert_eq!(names, ["regex"]);
    }

    #[test]
    fn a_crate_used_only_through_its_tool_label_is_used() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest =
            "[package]\nname = \"x\"\n\n[dependencies]\nripgrep = \"14\"\nregex = \"1\"\n";
        let resolved = cargo_set(root, manifest);
        let query = Labels("@@rules_rs++crate+crates//ripgrep__rg:ripgrep__rg\n");
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        let names: Vec<&str> = found.iter().map(|unit| unit.name.as_str()).collect();
        assert_eq!(names, ["regex"]);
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
        let query = Recorded(Mutex::default(), "@@rules_rs++crate+dx_crates//cc:cc\n");
        assert!(
            find(root, &resolved, &query, &[]).expect("hubs").is_empty(),
            "{:?}",
            find(root, &resolved, &query, &[]).expect("hubs")
        );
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
        let query = Recorded(Mutex::default(), "@@rules_rs++crate+dx_crates//cc:cc\n");
        let unused = find(root, &resolved, &query, &[]).expect("hubs");
        assert!(unused.is_empty(), "{unused:?}");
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
        let found = find_missing(root, &resolved, &Labels(&labels), &[]).expect("hubs");
        assert_eq!(found, Vec::<Missing>::new());
    }

    #[test]
    fn query_without_hub_labels_falls_back_to_import_scanning() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let resolved = cargo_set(
            root,
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\nregex = \"1\"\n",
        );
        write_file(root, "rs/src/lib.rs", "use serde::Serialize;\n");
        let found = find(root, &resolved, &Labels("//app:lib\n"), &[]).expect("hubs");
        let names: Vec<&str> = found.iter().map(|unit| unit.name.as_str()).collect();
        assert_eq!(names, ["regex"]);
    }

    #[test]
    fn graph_keeps_a_build_script_crate() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest = "[package]\nname = \"x\"\n\n[dependencies]\ncc = \"1\"\nregex = \"1\"\n";
        let resolved = cargo_set(root, manifest);
        let labels = at_hub("cargo", "@{hub}//cc:cc\n");
        let query = Labels(&labels);
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        let names: Vec<&str> = found.iter().map(|unit| unit.name.as_str()).collect();
        assert_eq!(names, ["regex"]);
    }

    fn unused_names(root: &Path, resolved: &[ResolvedTarget], labels: &str) -> Vec<String> {
        find(root, resolved, &Labels(labels), &[])
            .expect("hubs")
            .into_iter()
            .map(|unit| unit.name)
            .collect()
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
        assert_eq!(
            unused_names(root, &resolved, &at_hub("uv", "@@{hub}//numpy:numpy\n")),
            ["Requests"]
        );
    }

    #[test]
    fn npm_set_asks_its_manifest_directory() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        write_file(
            root,
            &format!("web/{}", manifest_of(Ecosystem::Npm)),
            "{\n  \"dependencies\": {\n    \"left-pad\": \"1.0.0\",\n    \"react\": \"18.0.0\"\n  }\n}\n",
        );
        let resolved = [target(
            "web",
            Ecosystem::Npm,
            &format!("web/{}", manifest_of(Ecosystem::Npm)),
        )];
        assert_eq!(
            unused_names(root, &resolved, "//web:node_modules/react\n"),
            ["left-pad"]
        );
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
        let labels = format!("@{hub}//:com_google_guava_guava\n");
        let found = find(root, &resolved, &Labels(&labels), &[]).expect("hubs");
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].name.as_str(), found[0].line),
            ("org.slf4j:slf4j-api", 6)
        );
        assert!(
            find(root, &resolved, &NoBazel, &[])
                .expect("hubs")
                .is_empty(),
            "{:?}",
            find(root, &resolved, &NoBazel, &[]).expect("hubs")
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
        assert_eq!(
            unused_names(
                root,
                &resolved,
                &at_hub("nuget", "@{hub}//newtonsoft.json:newtonsoft.json\n")
            ),
            ["Serilog"]
        );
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
            let found = find(root, &resolved, &Labels(&labels), &[]);
            match want {
                Some(path) => assert_unread(found, ErrorKind::Failure, path),
                None => assert_eq!(found.expect("no lock"), []),
            }
        }
    }

    #[test]
    fn failed_query_falls_back_to_import_scanning() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let resolved = cargo_set(
            root,
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\nregex = \"1\"\n",
        );
        write_file(root, "rs/src/lib.rs", "use serde::Serialize;\n");
        let found = find(root, &resolved, &NoBazel, &[]).expect("hubs");
        let names: Vec<&str> = found.iter().map(|unit| unit.name.as_str()).collect();
        assert_eq!(names, ["regex"]);
    }

    #[test]
    fn lists_an_unused_crate_and_an_unimported_package() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        write_file(
            root,
            &format!("rs/{}", manifest_of(Ecosystem::Cargo)),
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\nregex = \"1\"\n",
        );
        write_file(root, "rs/src/lib.rs", "use serde::Serialize;\n");
        write_file(
            root,
            &format!("web/{}", manifest_of(Ecosystem::Npm)),
            "{\n  \"dependencies\": {\n    \"left-pad\": \"1.0.0\",\n    \"react\": \"18.0.0\"\n  }\n}\n",
        );
        write_file(root, "web/index.js", "import React from 'react';\n");
        let resolved = [
            target(
                "crates",
                Ecosystem::Cargo,
                &format!("rs/{}", manifest_of(Ecosystem::Cargo)),
            ),
            target(
                "npm",
                Ecosystem::Npm,
                &format!("web/{}", manifest_of(Ecosystem::Npm)),
            ),
        ];
        let found = find(root, &resolved, &NoBazel, &[]).expect("hubs");
        let mut out = Vec::new();
        emit_text(&mut out, &found).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out),
            format!(
                "unused: crates: regex (declared in rs/{}:6)\nunused: npm: left-pad (declared in web/{}:3)\n",
                manifest_of(Ecosystem::Cargo),
                manifest_of(Ecosystem::Npm)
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
        let names = |query: &dyn QueryRunner| -> Vec<String> {
            find(root, &resolved, query, &[])
                .expect("hubs")
                .into_iter()
                .map(|unit| unit.name)
                .collect()
        };
        assert_eq!(names(&NoBazel), ["github.com/a/b", "github.com/c/d"]);
        let labeled = Labels("@@gazelle++go_deps+com_github_a_b//pkg:pkg\n");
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
        let query = HubAndRules {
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
        assert!(
            find_missing(root, &resolved, &NoBazel, &[])
                .expect("hubs")
                .is_empty(),
            "{:?}",
            find_missing(root, &resolved, &NoBazel, &[]).expect("hubs")
        );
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
        let query = HubAndRules {
            hub: &at_hub("cargo", "@{hub}//serde:serde\n@{hub}//regex:regex\n"),
            rules: &[("//app:bin", &["@other//regex:regex", &serde])],
        };
        let found = find(root, &resolved, &query, &[]).expect("hubs");
        let names: Vec<&str> = found.iter().map(|unit| unit.name.as_str()).collect();
        assert_eq!(names, ["regex"]);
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
        let by_import = find_missing(root, &resolved, &NoBazel, &[]).expect("hubs");
        assert_eq!(by_import.len(), 1);
        assert!(matches!(by_import[0].via, Via::Import { .. }));
        let labels = at_hub("cargo", "@{hub}//regex:regex\n");
        let query = Labels(&labels);
        let found = find_missing(root, &resolved, &query, &[]).expect("hubs");
        assert_eq!(found.len(), 1);
        assert!(matches!(found[0].via, Via::Label(_)));
    }

    fn assert_unread<T>(result: Result<T, DxError>, kind: ErrorKind, path: &str)
    where
        T: core::fmt::Debug,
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
            find_missing(root, &resolved, &NoBazel, &[]),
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
        let unused = find(root, &resolved, &NoBazel, &[]).expect("unused");
        let missing = find_missing(root, &resolved, &NoBazel, &[]).expect("missing");
        assert_eq!(
            unused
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
