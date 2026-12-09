mod creators;

use crate::families::{self, Listed};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use alloc::sync::Arc;
use core::cell::RefCell;
use core::slice;
use core::str;
use core::time::Duration;
use dx_error::DxError;
use dx_module_bazel::flow::{self, Binding, Function};
use dx_module_bazel::{Call, Globals, ModuleFile, Value, load_labels};
use dx_path::label::{Label, repo_of};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

const MULTI_CHAR_OPS: [&str; 19] = [
    "//=", ">>=", "<<=", "**=", "==", "!=", "<=", ">=", "+=", "-=", "*=", "/=", "%=", "|=", "&=",
    "^=", "//", "**", "->",
];
const READ_FOLLOWERS: [&str; 7] = [")", ",", "]", "}", "+", "==", "!="];
const UNSCANNED_CALLS: &[&str] = &[
    "module",
    "bazel_dep",
    "use_extension",
    "use_repo_rule",
    "use_repo",
    "inject_repo",
    "override_repo",
    "register_toolchains",
    "register_execution_platforms",
    "include",
];

const RACY_WINDOW: Duration = Duration::from_secs(2);

type Stamp = (u64, SystemTime);
type CachedFiles = BTreeMap<PathBuf, (Stamp, Arc<[u8]>)>;
type Memo<K, V> = RefCell<BTreeMap<K, V>>;

/// Bzl impact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BzlImpact {
    /// Aspect.
    Aspect {
        /// Reason.
        reason: String,
        /// Labels of the aspects the change reaches.
        aspects: BTreeSet<String>,
        /// Names.
        names: BTreeSet<String>,
        /// Packages.
        packages: BTreeSet<String>,
    },
    /// Extensions.
    Extensions {
        /// Names.
        names: BTreeSet<String>,
        /// Packages.
        packages: BTreeSet<String>,
    },
    /// Global.
    Global(String),
    /// Packages.
    Packages(BTreeSet<String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tok<'src> {
    Newline,
    Op(&'src str),
    Str,
    Word(&'src str, bool),
}

struct BazelrcRoots {
    aspects: Vec<String>,
    flag_labels: Vec<(String, String)>,
    repos: BTreeSet<String>,
    toolchains: Vec<String>,
}

struct ExtensionClosure {
    aspect: bool,
    global: BTreeSet<String>,
    imports: BTreeSet<String>,
    inputs: BTreeSet<String>,
    name: Option<String>,
}

struct ExtensionRoot {
    aliased: bool,
    imports: BTreeSet<String>,
    name: Option<String>,
    package: String,
    rel: String,
    symbol: Option<String>,
    tags: Vec<Call>,
}

struct ExtensionSlice {
    creators: Option<Vec<creators::Creator>>,
    inputs: BTreeSet<String>,
}

struct AspectClosure {
    computed: BTreeSet<String>,
    inputs: BTreeSet<String>,
    labels: BTreeSet<String>,
    repos: BTreeSet<String>,
}

struct ImpactGraph<'a> {
    aspect_closures: Vec<AspectClosure>,
    aspect_inputs: BTreeSet<String>,
    aspect_repos: BTreeSet<String>,
    aspects: Vec<String>,
    bazelrc_aspect_inputs: BTreeSet<String>,
    bazelrc_aspect_repos: BTreeSet<String>,
    bazelrc_flag_labels: Vec<(String, String)>,
    bazelrc_repos: BTreeSet<String>,
    extensions: Vec<ExtensionClosure>,
    graph: LoadGraph<'a>,
    input_repos: BTreeSet<String>,
    loaders: BTreeMap<String, Vec<String>>,
    module_repos: Option<BTreeSet<String>>,
    packages: BTreeMap<String, String>,
    toolchain_inputs: BTreeSet<String>,
}

/// Implicit dependencies.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImplicitDependencies {
    /// Aspect tools, with the labels of the aspects that use each.
    pub aspect_tools: BTreeMap<String, BTreeSet<String>>,
    /// Global.
    pub global: BTreeSet<String>,
    /// Settings.
    pub settings: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Default)]
struct Imports {
    aliased: BTreeSet<String>,
    by_binding: BTreeMap<String, BTreeSet<String>>,
    complete: bool,
    passes_computed: bool,
    unknown: BTreeSet<String>,
}

struct LoadGraph<'a> {
    external: BTreeMap<String, BTreeSet<String>>,
    loads: BTreeMap<String, Vec<String>>,
    names: Vec<String>,
    parsed: Parsed,
    workspace: &'a Path,
}

/// Module input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleInput {
    /// Extension.
    pub extension: Option<(String, String)>,
    /// Hub.
    pub hub: Option<String>,
    /// Path.
    pub path: String,
    /// Tag.
    pub tag: String,
}

/// Module inputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleInputs {
    /// Complete.
    pub complete: bool,
    /// Files.
    pub files: Vec<ModuleInput>,
}

struct ModuleRoots {
    deps: BTreeSet<String>,
    extensions: Vec<ExtensionRoot>,
    inputs: ModuleInputs,
    names: Vec<String>,
    passes_computed: bool,
    referenced: BTreeSet<String>,
    toolchains: Vec<(String, String)>,
}

#[derive(Default)]
struct Parsed {
    bindings: Memo<String, Rc<BTreeMap<String, Binding>>>,
    closures: Memo<(String, String, String), BTreeSet<String>>,
    functions: Memo<(String, String), Option<Rc<Function>>>,
    globals: Memo<String, Option<Rc<Globals>>>,
    literals: Memo<String, Rc<BTreeSet<String>>>,
    named: Memo<String, Rc<BTreeSet<String>>>,
    prefixes: Memo<String, Rc<BTreeSet<String>>>,
}

struct Span {
    body_len: usize,
    start: usize,
    width: usize,
}

impl LoadGraph<'_> {
    fn add(&mut self, start_rel: &str, start_package: &str) -> Result<(), DxError> {
        let mut pending: Vec<(String, String)> =
            vec![(start_rel.to_owned(), start_package.to_owned())];
        while let Some((rel, package)) = pending.pop() {
            if self.loads.contains_key(&rel) {
                continue;
            }
            let Some(source) = read(self.workspace, &rel)? else {
                let _inserted = self.loads.insert(rel, Vec::new());
                continue;
            };
            let labels = load_labels(&source)
                .map_err(|error| DxError::failure(format!("{rel}: {error}")))?;
            let mut targets = Vec::new();
            for label in labels {
                if let Some(target) = label_path(&label, &package, &self.names) {
                    targets.push(target.0.clone());
                    pending.push(target);
                } else if let Some(repo) = repo_of(&label) {
                    let _newly = self
                        .external
                        .entry(rel.clone())
                        .or_default()
                        .insert(repo.to_owned());
                }
            }
            let _inserted = self.loads.insert(rel, targets);
        }
        Ok(())
    }

    fn bindings_of(&self, rel: &str) -> Result<Rc<BTreeMap<String, Binding>>, DxError> {
        if let Some(cached) = self.parsed.bindings.borrow().get(rel) {
            return Ok(Rc::clone(cached));
        }
        let parsed = Rc::new(match read(self.workspace, rel)? {
            Some(source) => flow::bindings(&source)
                .map_err(|error| DxError::failure(format!("{rel}: {error}")))?,
            None => BTreeMap::new(),
        });
        let _previous = self
            .parsed
            .bindings
            .borrow_mut()
            .insert(rel.to_owned(), Rc::clone(&parsed));
        Ok(parsed)
    }

    fn closure(&self, roots: &[String]) -> BTreeSet<String> {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut pending: Vec<&str> = roots.iter().map(String::as_str).collect();
        while let Some(rel) = pending.pop() {
            if !seen.insert(rel.to_owned()) {
                continue;
            }
            if let Some(targets) = self.loads.get(rel) {
                pending.extend(targets.iter().map(String::as_str));
            }
        }
        seen
    }

    fn function_of(&self, rel: &str, name: &str) -> Result<Option<Rc<Function>>, DxError> {
        let key = (rel.to_owned(), name.to_owned());
        if let Some(cached) = self.parsed.functions.borrow().get(&key) {
            return Ok(cached.clone());
        }
        let source = read(self.workspace, rel)?
            .ok_or_else(|| DxError::failure(format!("{rel} is loaded but missing")))?;
        let parsed = flow::function(&source, name)
            .map_err(|error| DxError::failure(format!("{rel}: {error}")))?
            .map(Rc::new);
        let _previous = self
            .parsed
            .functions
            .borrow_mut()
            .insert(key, parsed.clone());
        Ok(parsed)
    }

    fn globals_of(&self, rel: &str) -> Result<Option<Rc<Globals>>, DxError> {
        if let Some(cached) = self.parsed.globals.borrow().get(rel) {
            return Ok(cached.clone());
        }
        let parsed = match read(self.workspace, rel)? {
            Some(source) => Some(Rc::new(
                dx_module_bazel::globals(&source)
                    .map_err(|error| DxError::failure(format!("{rel}: {error}")))?,
            )),
            None => None,
        };
        let _previous = self
            .parsed
            .globals
            .borrow_mut()
            .insert(rel.to_owned(), parsed.clone());
        Ok(parsed)
    }

    fn literals_in(&self, rel: &str) -> Result<Rc<BTreeSet<String>>, DxError> {
        if let Some(cached) = self.parsed.literals.borrow().get(rel) {
            return Ok(Rc::clone(cached));
        }
        let found = Rc::new(match read(self.workspace, rel)? {
            Some(text) => dx_module_bazel::string_literals(&text)
                .map_err(|error| DxError::failure(format!("{rel}: {error}")))?
                .into_iter()
                .collect(),
            None => BTreeSet::new(),
        });
        drop(
            self.parsed
                .literals
                .borrow_mut()
                .insert(rel.to_owned(), Rc::clone(&found)),
        );
        Ok(found)
    }

    fn named_in(&self, rel: &str) -> Result<Rc<BTreeSet<String>>, DxError> {
        if let Some(cached) = self.parsed.named.borrow().get(rel) {
            return Ok(Rc::clone(cached));
        }
        let repos = Rc::new(
            read(self.workspace, rel)?.map_or_else(BTreeSet::new, |text| {
                string_literals(&text)
                    .into_iter()
                    .filter(|literal| literal.starts_with('@') && !is_starlark_file(literal))
                    .filter_map(repo_of)
                    .filter(|repo| !main_repo(repo, &self.names))
                    .map(str::to_owned)
                    .collect()
            }),
        );
        drop(
            self.parsed
                .named
                .borrow_mut()
                .insert(rel.to_owned(), Rc::clone(&repos)),
        );
        Ok(repos)
    }

    fn prefixes_in(&self, rel: &str) -> Result<Rc<BTreeSet<String>>, DxError> {
        if let Some(cached) = self.parsed.prefixes.borrow().get(rel) {
            return Ok(Rc::clone(cached));
        }
        let prefixes = Rc::new(
            read(self.workspace, rel)?.map_or_else(BTreeSet::new, |text| computed_prefixes(&text)),
        );
        drop(
            self.parsed
                .prefixes
                .borrow_mut()
                .insert(rel.to_owned(), Rc::clone(&prefixes)),
        );
        Ok(prefixes)
    }

    fn symbol_closure(
        &self,
        rel: &str,
        package: &str,
        symbol: &str,
    ) -> Result<BTreeSet<String>, DxError> {
        let key = (rel.to_owned(), package.to_owned(), symbol.to_owned());
        if let Some(cached) = self.parsed.closures.borrow().get(&key) {
            return Ok(cached.clone());
        }
        let mut files = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut pending = vec![(rel.to_owned(), package.to_owned(), symbol.to_owned())];
        while let Some((cur_rel, cur_package, cur_symbol)) = pending.pop() {
            if !seen.insert((cur_rel.clone(), cur_symbol.clone())) {
                continue;
            }
            let _inserted = files.insert(cur_rel.clone());
            let Some(globals) = self.globals_of(&cur_rel)? else {
                continue;
            };
            for (module, needed) in globals.needs(&cur_symbol) {
                if let Some((target, target_package)) =
                    label_path(module, &cur_package, &self.names)
                {
                    pending.push((target, target_package, needed.to_owned()));
                }
            }
        }
        let _previous = self.parsed.closures.borrow_mut().insert(key, files.clone());
        Ok(files)
    }
}

impl ImpactGraph<'_> {
    fn aspects_using_repos_of(&self, extensions: &[&ExtensionClosure]) -> BTreeSet<String> {
        let closed: BTreeSet<&String> = self
            .aspect_closures
            .iter()
            .flat_map(|entry| &entry.labels)
            .collect();
        let mut aspects: BTreeSet<String> = self
            .aspects
            .iter()
            .filter(|label| !closed.contains(label))
            .cloned()
            .collect();
        for extension in extensions.iter().filter(|extension| extension.aspect) {
            let Some(name) = extension.name.as_ref() else {
                continue;
            };
            for entry in &self.aspect_closures {
                if computed_matches(&entry.computed, &extension.imports)
                    || entry
                        .repos
                        .iter()
                        .any(|repo| extension_repo(name, &extension.imports, repo))
                {
                    aspects.extend(entry.labels.iter().cloned());
                }
            }
        }
        aspects
    }

    fn aspects_whose(&self, uses: impl Fn(&BTreeSet<String>) -> bool) -> BTreeSet<String> {
        self.aspect_closures
            .iter()
            .filter(|entry| uses(&entry.inputs))
            .flat_map(|entry| entry.labels.iter().cloned())
            .collect()
    }

    fn effect(
        &self,
        extensions: &[&ExtensionClosure],
        packages: BTreeSet<String>,
        aspect: Option<(String, BTreeSet<String>)>,
    ) -> BzlImpact {
        let names: BTreeSet<String> = extensions
            .iter()
            .filter_map(|extension| extension.name.clone())
            .collect();
        let from_extension = extensions
            .iter()
            .filter(|extension| extension.aspect)
            .find_map(|extension| extension.name.as_ref())
            .map(|name| {
                (
                    format!("aspects use repos of module extension {name}"),
                    self.aspects_using_repos_of(extensions),
                )
            });
        let aspect_reason = match (aspect, from_extension) {
            (Some((reason, mut aspects)), Some((extension_reason, every))) => {
                aspects.extend(every);
                Some((format!("{reason}; {extension_reason}"), aspects))
            }
            (found, fallback) => found.or(fallback),
        };
        let (named, all_packages) = self.with_extensions(names, packages);
        match aspect_reason {
            Some((reason, aspects)) => BzlImpact::Aspect {
                reason,
                aspects,
                names: named,
                packages: all_packages,
            },
            None if named.is_empty() => BzlImpact::Packages(all_packages),
            None => BzlImpact::Extensions {
                names: named,
                packages: all_packages,
            },
        }
    }

    fn extensions_using(
        &self,
        uses: impl Fn(&BTreeSet<String>) -> bool,
    ) -> Option<Vec<&ExtensionClosure>> {
        self.extensions
            .iter()
            .filter(|extension| uses(&extension.inputs))
            .map(|extension| {
                (extension.name.is_some() && !uses(&extension.global)).then_some(extension)
            })
            .collect()
    }

    fn loading_packages(&self, starts: Vec<&str>) -> BTreeSet<String> {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut pending = starts;
        let mut selected = BTreeSet::new();
        while let Some(rel) = pending.pop() {
            if !seen.insert(rel) {
                continue;
            }
            if let Some(package) = self.packages.get(rel) {
                let _inserted = selected.insert(format!("//{package}:all"));
            }
            if let Some(from) = self.loaders.get(rel) {
                pending.extend(from.iter().map(String::as_str));
            }
        }
        selected
    }

    fn loads_repo(&self, inputs: &BTreeSet<String>, repo: &str) -> bool {
        inputs.iter().any(|rel| {
            self.graph
                .external
                .get(rel)
                .is_some_and(|repos| repos.iter().any(|name| repo_matches(name, repo)))
        })
    }

    fn with_extensions(
        &self,
        names: BTreeSet<String>,
        mut packages: BTreeSet<String>,
    ) -> (BTreeSet<String>, BTreeSet<String>) {
        if names.is_empty() {
            return (names, packages);
        }
        let starts = self
            .graph
            .external
            .iter()
            .filter(|entry| {
                entry.1.iter().any(|repo| {
                    self.extensions.iter().any(|extension| {
                        extension.name.as_ref().is_some_and(|name| {
                            names.contains(name) && extension_repo(name, &extension.imports, repo)
                        })
                    })
                })
            })
            .map(|entry| entry.0.as_str())
            .collect();
        packages.extend(self.loading_packages(starts));
        (names, packages)
    }
}

impl Span {
    const fn body_start(&self) -> usize {
        self.start.saturating_add(self.width)
    }

    const fn end(&self) -> usize {
        self.body_start()
            .saturating_add(self.body_len)
            .saturating_add(self.width)
    }
}

fn aspect_file(aspect: &str) -> &str {
    aspect.split('%').next().unwrap_or(aspect)
}

/// Bazelrc flag targets.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn assigns_name(segment: &[Tok<'_>], name: &str) -> bool {
    if matches!(segment, [Tok::Word(word, true), Tok::Op("="), Tok::Str] if *word == name) {
        return false;
    }
    let mut depth = 0u32;
    let mut last = None;
    for (index, tok) in segment.iter().copied().enumerate() {
        if depth == 0 && matches!(tok, Tok::Op(op) if is_assignment(op)) {
            last = Some(index);
        }
        depth = depth_after(depth, tok);
    }
    last.is_some_and(|end| names_in(segment.get(..end).unwrap_or_default(), name))
}

/// Returns the targets named by label flags in the workspace's rc files.
///
/// # Errors
///
/// Fails when an rc file or `MODULE.bazel` cannot be read.
#[inline]
pub fn bazelrc_flag_targets(workspace: &Path) -> Result<BTreeSet<String>, DxError> {
    let names = module_roots(workspace)?.names;
    Ok(bazelrc_roots(workspace)?
        .flag_labels
        .iter()
        .filter_map(|entry| main_repo_label(&entry.1, &names))
        .collect())
}

fn bazelrc_roots(workspace: &Path) -> Result<BazelrcRoots, DxError> {
    let mut pending: Vec<String> = Vec::new();
    let entries = fs::read_dir(workspace)
        .map_err(|error| DxError::infra(format!("cannot read workspace: {error}")))?;
    for item in entries {
        let entry =
            item.map_err(|error| DxError::infra(format!("cannot read workspace: {error}")))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(".bazelrc") && workspace.join(&name).is_file() {
            pending.push(name);
        }
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut roots = BazelrcRoots {
        aspects: Vec::new(),
        toolchains: Vec::new(),
        repos: BTreeSet::new(),
        flag_labels: Vec::new(),
    };
    while let Some(rel) = pending.pop() {
        if !seen.insert(rel.clone()) {
            continue;
        }
        let Some(text) = read(workspace, &rel)? else {
            continue;
        };
        for raw in text.lines() {
            let code = raw.split('#').next().unwrap_or_default();
            let words: Vec<&str> = code.split_whitespace().collect();
            if let [verb, path] = words[..]
                && matches!(verb, "import" | "try-import")
            {
                if let Some(rest) = path.strip_prefix("%workspace%/") {
                    pending.push(rest.to_owned());
                }
                continue;
            }
            for word in words.iter().skip(1) {
                let bare = word.strip_prefix("--").unwrap_or(word);
                let named = bare
                    .split(['=', ','])
                    .map(|item| item.trim_matches(|ch| ch == '"' || ch == '\''))
                    .filter_map(repo_of)
                    .filter(|repo| !repo.is_empty())
                    .map(str::to_owned);
                roots.repos.extend(named);
            }
            for (index, word) in words.iter().enumerate() {
                let Some(flag) = word.strip_prefix("--") else {
                    continue;
                };
                let (name, value) = match flag.split_once('=') {
                    Some(pair) => pair,
                    None => match words.get(index + 1) {
                        Some(value) => (flag, *value),
                        None => continue,
                    },
                };
                roots.flag_labels.extend(
                    value
                        .split(',')
                        .map(|item| item.trim_matches(|ch| ch == '"' || ch == '\''))
                        .filter(|item| item.starts_with("//") || item.starts_with('@'))
                        .map(|item| (name.to_owned(), item.to_owned())),
                );
                let list = match name {
                    "aspects" => &mut roots.aspects,
                    "extra_toolchains"
                    | "extra_execution_platforms"
                    | "platforms"
                    | "host_platform" => &mut roots.toolchains,
                    _ => continue,
                };
                list.extend(
                    value
                        .split(',')
                        .map(|item| item.trim_matches(|ch| ch == '"' || ch == '\''))
                        .filter(|item| !item.is_empty())
                        .map(str::to_owned),
                );
            }
        }
    }
    Ok(roots)
}

fn binding_arg(call: &Call, index: usize, key: &str) -> Option<String> {
    match call.positional.get(index).or_else(|| call.arg(key)) {
        Some(Value::Str(literal)) => Some(literal.value.clone()),
        _ => None,
    }
}

/// Build file labels.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn binds_after(
    toks: &[Tok<'_>],
    keyword: &str,
    name: &str,
    stops: fn(Tok<'_>, u32) -> bool,
) -> bool {
    toks.iter().copied().enumerate().any(|(index, tok)| {
        if !matches!(tok, Tok::Word(word, _) if word == keyword) {
            return false;
        }
        let tail = toks.get(index.saturating_add(1)..).unwrap_or_default();
        let mut depth = 0u32;
        let end = tail
            .iter()
            .copied()
            .position(|each| {
                depth = depth_after(depth, each);
                stops(each, depth)
            })
            .unwrap_or(tail.len());
        names_in(tail.get(..end).unwrap_or_default(), name)
    })
}

/// Returns the external labels that BUILD files load.
///
/// # Errors
///
/// Fails when a BUILD file cannot be read or parsed.
#[inline]
pub fn build_file_labels(workspace: &Path) -> Result<BTreeSet<String>, DxError> {
    let names = module_roots(workspace)?.names;
    let mut out = BTreeSet::new();
    for (rel, _) in build_files(workspace)? {
        let Some(source) = read(workspace, &rel)? else {
            continue;
        };
        let labels =
            load_labels(&source).map_err(|error| DxError::failure(format!("{rel}: {error}")))?;
        for label in labels {
            if repo_of(&label).is_some_and(|repo| !main_repo(repo, &names)) {
                let _inserted = out.insert(label);
            }
        }
    }
    Ok(out)
}

/// Build file repos.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn build_file_repos(workspace: &Path) -> Result<BTreeSet<String>, DxError> {
    Ok(build_file_labels(workspace)?
        .iter()
        .filter_map(|label| repo_of(label).map(str::to_owned))
        .collect())
}

fn build_files(workspace: &Path) -> Result<Vec<(String, String)>, DxError> {
    let mut found: Vec<(String, String)> = Vec::new();
    walk_workspace(workspace, &[".git"], |name, rel, dir| {
        if matches!(name, "BUILD" | "BUILD.bazel") && workspace.join(rel).is_file() {
            found.push((rel.to_owned(), dir.to_owned()));
        }
        false
    })?;
    found.sort();
    Ok(found)
}

fn build_setting(flag: &str, names: &[String]) -> Option<String> {
    if !flag.starts_with("//") && !flag.starts_with('@') {
        return None;
    }
    let _label = Label::parse(flag)?;
    Some(main_repo_label(flag, names).unwrap_or_else(|| flag.to_owned()))
}

/// Bzl impact, widening a file to every aspect whose aspect file loads it.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn bzl_impact(
    workspace: &Path,
    changed_bzl: &[String],
    aspect_labels: &[String],
) -> Result<BTreeMap<String, BzlImpact>, DxError> {
    let graph = impact_graph(workspace, aspect_labels)?;
    let mut impact = BTreeMap::new();
    for path in changed_bzl {
        let extensions = graph.extensions_using(|inputs| inputs.contains(path));
        let effect = match extensions {
            None => BzlImpact::Global(format!("module extension input {path}")),
            Some(_) if graph.toolchain_inputs.contains(path) => {
                BzlImpact::Global(format!("toolchain input {path}"))
            }
            Some(_) if graph.bazelrc_aspect_inputs.contains(path) => {
                BzlImpact::Global(format!("bazelrc aspect input {path}"))
            }
            Some(matched) => graph.effect(
                &matched,
                graph.loading_packages(vec![path.as_str()]),
                graph
                    .aspect_inputs
                    .contains(path)
                    .then(|| graph.aspects_whose(|inputs| inputs.contains(path)))
                    .map(|users| (format!("aspect input {path}"), users)),
            ),
        };
        let _inserted = impact.insert(path.clone(), effect);
    }
    Ok(impact)
}

fn depth_after(depth: u32, tok: Tok<'_>) -> u32 {
    match tok {
        Tok::Op("(" | "[" | "{") => depth.saturating_add(1),
        Tok::Op(")" | "]" | "}") => depth.saturating_sub(1),
        Tok::Newline | Tok::Op(_) | Tok::Str | Tok::Word(..) => depth,
    }
}

fn extension_repo(name: &str, imports: &BTreeSet<String>, repo: &str) -> bool {
    imports.contains(repo)
        || repo
            .strip_prefix('+')
            .and_then(|rest| rest.strip_prefix(name))
            .map(|rest| rest.trim_start_matches(|ch: char| ch.is_ascii_digit()))
            .is_some_and(|rest| rest.starts_with('+'))
}

fn extension_slices(
    graph: &LoadGraph<'_>,
    roots: &[ExtensionRoot],
) -> Result<Vec<ExtensionSlice>, DxError> {
    let mut tags: BTreeMap<(&str, &str), BTreeMap<String, Vec<&Call>>> = BTreeMap::new();
    for root in roots {
        let Some(symbol) = root.symbol.as_ref() else {
            continue;
        };
        let classes = tags
            .entry((root.rel.as_str(), symbol.as_str()))
            .or_default();
        for call in &root.tags {
            if let Some((_, class)) = call.name.split_once('.') {
                classes.entry(class.to_owned()).or_default().push(call);
            }
        }
    }
    let empty = BTreeMap::new();
    roots
        .iter()
        .map(|root| {
            let Some(symbol) = root.symbol.as_ref() else {
                return Ok(ExtensionSlice {
                    creators: None,
                    inputs: graph.closure(slice::from_ref(&root.rel)),
                });
            };
            let classes = tags
                .get(&(root.rel.as_str(), symbol.as_str()))
                .unwrap_or(&empty);
            let creators = creators::Creators::new(graph, classes).extension(
                &root.rel,
                &root.package,
                symbol,
            )?;
            let inputs = match creators.as_ref() {
                Some(found) => found
                    .iter()
                    .flat_map(|creator| creator.files.iter().cloned())
                    .collect(),
                None => graph.symbol_closure(&root.rel, &root.package, symbol)?,
            };
            Ok(ExtensionSlice { creators, inputs })
        })
        .collect()
}

/// External repos.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn external_repos(
    workspace: &Path,
    roots: &[String],
) -> Result<BTreeMap<String, BTreeSet<String>>, DxError> {
    let mut graph = LoadGraph {
        external: BTreeMap::new(),
        loads: BTreeMap::new(),
        names: module_roots(workspace)?.names,
        parsed: Parsed::default(),
        workspace,
    };
    for rel in roots {
        let package = rel.rsplit_once('/').map_or("", |(package, _)| package);
        graph.add(rel, package)?;
    }
    let reachable = graph.closure(roots);
    Ok(graph
        .external
        .into_iter()
        .filter(|entry| reachable.contains(&entry.0))
        .collect())
}

fn global_inputs(
    graph: &LoadGraph<'_>,
    root: &ExtensionRoot,
    name: &str,
    global_repos: &BTreeSet<String>,
    slice_creators: Option<&[creators::Creator]>,
) -> Result<Option<BTreeSet<String>>, DxError> {
    let Some(creators) = slice_creators else {
        return Ok(None);
    };
    if root.aliased {
        return Ok(None);
    }
    let global_names: BTreeSet<&str> = global_repos
        .iter()
        .filter(|repo| extension_repo(name, &root.imports, repo))
        .map(|repo| {
            repo.rsplit_once('+')
                .map_or(repo.as_str(), |(_, internal)| internal)
        })
        .collect();
    let mut global: Vec<bool> = creators
        .iter()
        .map(|creator| {
            creator.names.as_ref().is_none_or(|names| {
                names
                    .iter()
                    .any(|candidate| global_names.contains(candidate.as_str()))
            })
        })
        .collect();
    loop {
        let mut files = BTreeSet::new();
        for (creator, _) in creators.iter().zip(&global).filter(|pair| *pair.1) {
            files.extend(creator.files.iter().cloned());
        }
        let mut named = BTreeSet::new();
        for rel in &files {
            named.extend(graph.literals_in(rel)?.iter().cloned());
        }
        let mut changed = false;
        for (creator, flag) in creators.iter().zip(global.iter_mut()) {
            if *flag {
                continue;
            }
            let names = creator.names.iter().flatten();
            if names.into_iter().any(|repo| names_repo(&named, repo)) {
                *flag = true;
                changed = true;
            }
        }
        if !changed {
            return Ok(Some(files));
        }
    }
}

fn has_unmatched_closer(toks: &[Tok<'_>]) -> bool {
    let mut depth = 0u32;
    toks.iter().copied().any(|tok| {
        let unmatched = depth == 0 && matches!(tok, Tok::Op(")" | "]" | "}"));
        depth = depth_after(depth, tok);
        unmatched
    })
}

fn impact_graph<'a>(
    workspace: &'a Path,
    aspect_labels: &[String],
) -> Result<ImpactGraph<'a>, DxError> {
    let roots = module_roots(workspace)?;
    let module_repos = (!roots.passes_computed).then(|| roots.referenced.clone());
    let mut graph = LoadGraph {
        workspace,
        names: roots.names.clone(),
        loads: BTreeMap::new(),
        external: BTreeMap::new(),
        parsed: Parsed::default(),
    };
    for root in &roots.extensions {
        graph.add(&root.rel, &root.package)?;
    }
    let mut aspect_roots = Vec::new();
    let mut aspect_files = Vec::new();
    let bazelrc = bazelrc_roots(workspace)?;
    let mut aspects = aspect_labels.to_vec();
    aspects.extend(bazelrc.aspects.iter().cloned());
    let mut global_repos = roots.referenced.clone();
    global_repos.extend(bazelrc.repos.iter().cloned());
    global_repos.extend(
        bazelrc
            .aspects
            .iter()
            .chain(roots.toolchains.iter().map(|entry| &entry.0))
            .chain(&bazelrc.toolchains)
            .filter_map(|label| repo_of(label.trim_start_matches('-')))
            .map(str::to_owned),
    );
    for aspect in &aspects {
        if let Some((rel, package)) = label_path(aspect_file(aspect), "", &roots.names) {
            graph.add(&rel, &package)?;
            aspect_files.push((aspect.clone(), rel.clone()));
            aspect_roots.push(rel);
        }
    }
    let builds = build_files(workspace)?;
    for entry in &builds {
        let (rel, package) = (&entry.0, &entry.1);
        graph.add(rel, package)?;
    }
    let toolchain_roots = toolchain_build_roots(&mut graph, &roots, &bazelrc, &builds)?;
    let aspect_inputs = graph.closure(&aspect_roots);
    let mut labels_by_file: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (label, rel) in aspect_files {
        let _inserted = labels_by_file.entry(rel).or_default().insert(label);
    }
    let aspect_closures: Vec<AspectClosure> = labels_by_file
        .into_iter()
        .map(|(rel, labels)| {
            let inputs = graph.closure(slice::from_ref(&rel));
            let mut repos = named_repos(&graph, &inputs)?;
            repos.extend(
                labels
                    .iter()
                    .filter_map(|label| repo_of(label))
                    .map(str::to_owned),
            );
            repos.extend(
                inputs
                    .iter()
                    .filter_map(|input| graph.external.get(input))
                    .flatten()
                    .cloned(),
            );
            let mut computed = computed_repo_prefixes(&graph, &inputs)?;
            if loads_ours(&graph, &inputs, &roots.extensions) {
                let _inserted = computed.insert(String::new());
            }
            Ok(AspectClosure {
                computed,
                inputs,
                labels,
                repos,
            })
        })
        .collect::<Result<_, DxError>>()?;
    let computed_prefixes: BTreeSet<String> = aspect_closures
        .iter()
        .flat_map(|entry| entry.computed.iter().cloned())
        .collect();
    let bazelrc_aspect_roots: Vec<String> = bazelrc
        .aspects
        .iter()
        .filter_map(|aspect| label_path(aspect_file(aspect), "", &graph.names))
        .map(|(rel, _)| rel)
        .collect();
    let bazelrc_aspect_inputs = graph.closure(&bazelrc_aspect_roots);
    let aspect_repos = named_repos(&graph, &aspect_inputs)?;
    let bazelrc_aspect_repos = named_repos(&graph, &bazelrc_aspect_inputs)?;
    global_repos.extend(bazelrc_aspect_repos.iter().cloned());
    let mut bazelrc_computed = computed_repo_prefixes(&graph, &bazelrc_aspect_inputs)?;
    if loads_ours(&graph, &bazelrc_aspect_inputs, &roots.extensions) {
        let _inserted = bazelrc_computed.insert(String::new());
    }
    global_repos.extend(
        roots
            .extensions
            .iter()
            .filter(|root| computed_matches(&bazelrc_computed, &root.imports))
            .flat_map(|root| root.imports.iter().cloned()),
    );
    let mut aspect_used_repos = aspect_repos.clone();
    aspect_used_repos.extend(
        aspects
            .iter()
            .filter_map(|label| repo_of(label))
            .map(str::to_owned),
    );
    aspect_used_repos.extend(
        aspect_inputs
            .iter()
            .filter_map(|rel| graph.external.get(rel))
            .flatten()
            .cloned(),
    );
    let toolchain_inputs = graph.closure(&toolchain_roots);
    let slices = extension_slices(&graph, &roots.extensions)?;
    let closures: Vec<BTreeSet<String>> = slices.iter().map(|slice| slice.inputs.clone()).collect();
    let input_repos = input_repos_of(
        workspace,
        &graph,
        closures.iter().flatten().chain(&toolchain_inputs),
    )?;
    global_repos.extend(
        closures
            .iter()
            .flatten()
            .chain(&bazelrc_aspect_inputs)
            .chain(&toolchain_inputs)
            .filter_map(|rel| graph.external.get(rel))
            .flatten()
            .cloned(),
    );
    let extensions = extension_closures(
        &graph,
        roots.extensions,
        slices,
        &global_repos,
        &aspect_used_repos,
        &computed_prefixes,
        module_repos.is_some(),
    )?;
    let loaders = loaders_of(&graph);
    let packages = builds.into_iter().collect();
    Ok(ImpactGraph {
        aspect_closures,
        aspect_inputs,
        aspect_repos,
        aspects,
        bazelrc_aspect_inputs,
        bazelrc_aspect_repos,
        bazelrc_flag_labels: bazelrc.flag_labels,
        bazelrc_repos: bazelrc.repos,
        extensions,
        graph,
        input_repos,
        loaders,
        module_repos,
        packages,
        toolchain_inputs,
    })
}

fn extension_closures(
    graph: &LoadGraph<'_>,
    roots: Vec<ExtensionRoot>,
    slices: Vec<ExtensionSlice>,
    global_repos: &BTreeSet<String>,
    aspect_repos: &BTreeSet<String>,
    computed_prefixes: &BTreeSet<String>,
    named: bool,
) -> Result<Vec<ExtensionClosure>, DxError> {
    roots
        .into_iter()
        .zip(slices)
        .map(|(root, slice)| {
            let makes = |repos: &BTreeSet<String>, name: &str| {
                repos
                    .iter()
                    .any(|repo| extension_repo(name, &root.imports, repo))
            };
            let global = match &root.name {
                Some(name) if makes(global_repos, name) => {
                    global_inputs(graph, &root, name, global_repos, slice.creators.as_deref())?
                        .unwrap_or_else(|| slice.inputs.clone())
                }
                _ => BTreeSet::new(),
            };
            Ok(ExtensionClosure {
                aspect: computed_matches(computed_prefixes, &root.imports)
                    || root
                        .name
                        .as_ref()
                        .is_some_and(|name| makes(aspect_repos, name)),
                global,
                imports: root.imports,
                inputs: slice.inputs,
                name: root.name.clone().filter(|_| named),
            })
        })
        .collect()
}

fn is_assignment(op: &str) -> bool {
    op.ends_with('=') && !matches!(op, "==" | "!=" | "<=" | ">=")
}

fn is_binding_statement(from_name: &[Tok<'_>]) -> bool {
    matches!(
        from_name,
        [Tok::Word(_, true), Tok::Op("="), Tok::Str]
            | [Tok::Word(_, true), Tok::Op("="), Tok::Str, Tok::Newline, ..]
    )
}

fn is_name(tok: Option<Tok<'_>>, name: &str) -> bool {
    matches!(tok, Some(Tok::Word(word, _)) if word == name)
}

fn is_shadowed(source: &str, name: &str) -> bool {
    let normalized = source.replace("\r\n", "\n");
    let toks = tokens(&normalized);
    if has_unmatched_closer(&toks) {
        return true;
    }
    let signature: fn(Tok<'_>, u32) -> bool = |tok, depth| depth == 0 && tok == Tok::Op(")");
    let lambda: fn(Tok<'_>, u32) -> bool =
        |tok, depth| depth == 0 && matches!(tok, Tok::Newline | Tok::Op(":"));
    let target: fn(Tok<'_>, u32) -> bool =
        |tok, _| matches!(tok, Tok::Newline | Tok::Op(":") | Tok::Word("in", _));
    if binds_after(&toks, "def", name, signature)
        || binds_after(&toks, "lambda", name, lambda)
        || binds_after(&toks, "for", name, target)
    {
        return true;
    }
    let mut depth = 0u32;
    let mut start = 0;
    for (index, tok) in toks.iter().copied().enumerate() {
        depth = depth_after(depth, tok);
        if depth == 0 && matches!(tok, Tok::Newline | Tok::Op(";" | ":")) {
            if assigns_name(toks.get(start..index).unwrap_or_default(), name) {
                return true;
            }
            start = index.saturating_add(1);
        }
    }
    assigns_name(toks.get(start..).unwrap_or_default(), name)
        || toks.iter().copied().enumerate().any(|(index, tok)| {
            let Tok::Word(word, _) = tok else {
                return false;
            };
            let next = toks.get(index.saturating_add(1)).copied();
            let read = match next {
                None | Some(Tok::Newline) => true,
                Some(Tok::Op(op)) => READ_FOLLOWERS.contains(&op),
                Some(Tok::Str | Tok::Word(..)) => false,
            };
            word == name && !read && !is_binding_statement(toks.get(index..).unwrap_or_default())
        })
}

fn loaders_of(graph: &LoadGraph<'_>) -> BTreeMap<String, Vec<String>> {
    let mut loaders: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (rel, targets) in &graph.loads {
        for target in targets {
            loaders.entry(target.clone()).or_default().push(rel.clone());
        }
    }
    loaders
}

fn names_in(toks: &[Tok<'_>], name: &str) -> bool {
    toks.iter().any(|tok| is_name(Some(*tok), name))
}

fn next_token<'src>(source: &'src str, pos: usize, spans: &[Span]) -> (Option<Tok<'src>>, usize) {
    let rest = source.get(pos..).unwrap_or_default();
    let Some(ch) = rest.chars().next() else {
        return (None, source.len());
    };
    let after = pos.saturating_add(ch.len_utf8());
    if ch == '"' || ch == '\'' {
        return spans
            .iter()
            .find(|span| span.start == pos)
            .map_or((None, after), |span| (Some(Tok::Str), span.end()));
    }
    if ch == '\\' && rest.starts_with("\\\n") {
        return (None, pos.saturating_add(2));
    }
    if ch == '#' {
        return (
            None,
            pos.saturating_add(rest.find('\n').unwrap_or(rest.len())),
        );
    }
    if ch == '\n' {
        return (Some(Tok::Newline), after);
    }
    if ch.is_whitespace() {
        return (None, after);
    }
    let word = ch.is_alphanumeric() || ch == '_';
    let len = if word {
        rest.find(|each: char| !(each.is_alphanumeric() || each == '_'))
            .unwrap_or(rest.len())
    } else {
        MULTI_CHAR_OPS
            .iter()
            .find(|op| rest.starts_with(**op))
            .map_or_else(|| ch.len_utf8(), |op| op.len())
    };
    let text = rest.get(..len).unwrap_or_default();
    let tok = if word {
        let at_line_start = source
            .get(..pos)
            .is_none_or(|before| before.is_empty() || before.ends_with('\n'));
        Tok::Word(text, at_line_start)
    } else {
        Tok::Op(text)
    };
    (Some(tok), pos.saturating_add(len))
}

fn string_literals(source: &str) -> Vec<&str> {
    string_spans(source)
        .iter()
        .filter_map(|span| {
            source.get(span.body_start()..span.body_start().saturating_add(span.body_len))
        })
        .collect()
}

fn string_spans(source: &str) -> Vec<Span> {
    let mut found = Vec::new();
    let mut pos = 0;
    while let Some(rest) = source.get(pos..) {
        let Some(offset) = rest.find(['#', '"', '\'']) else {
            break;
        };
        let at = pos.saturating_add(offset);
        let tail = source.get(at..).unwrap_or_default();
        let Some(opener) = tail.chars().next() else {
            break;
        };
        if opener == '#' {
            pos = at.saturating_add(tail.find('\n').unwrap_or(tail.len()));
            continue;
        }
        let triple = tail.starts_with(&opener.to_string().repeat(3));
        let width = if triple { 3 } else { 1 };
        let quote = tail.get(..width).unwrap_or_default();
        let body_start = at.saturating_add(width);
        let body = source.get(body_start..).unwrap_or_default();
        let mut escaped = false;
        let mut closing = None;
        for (index, each) in body.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            if each == '\\' {
                escaped = true;
                continue;
            }
            if each == '\n' && !triple {
                break;
            }
            if body
                .get(index..)
                .is_some_and(|text| text.starts_with(quote))
            {
                closing = Some(index);
                break;
            }
        }
        let Some(end) = closing else {
            pos = body_start;
            continue;
        };
        found.push(Span {
            start: at,
            width,
            body_len: end,
        });
        pos = body_start.saturating_add(end).saturating_add(width);
    }
    found
}

fn tokens(source: &str) -> Vec<Tok<'_>> {
    let spans = string_spans(source);
    let mut toks = Vec::new();
    let mut depth = 0u32;
    let mut pos = 0;
    while pos < source.len() {
        let (tok, next) = next_token(source, pos, &spans);
        if let Some(each) = tok {
            depth = depth_after(depth, each);
            if each != Tok::Newline || depth == 0 {
                toks.push(each);
            }
        }
        pos = next;
    }
    toks
}

fn toolchain_build_roots(
    graph: &mut LoadGraph<'_>,
    roots: &ModuleRoots,
    bazelrc: &BazelrcRoots,
    builds: &[(String, String)],
) -> Result<Vec<String>, DxError> {
    let patterns = roots
        .toolchains
        .iter()
        .map(|entry| {
            let (pattern, package) = (&entry.0, &entry.1);
            (pattern.as_str(), package.as_str())
        })
        .chain(
            bazelrc
                .toolchains
                .iter()
                .map(|pattern| (pattern.as_str(), "")),
        );
    let mut found = Vec::new();
    for (pattern, package) in patterns {
        found.extend(pattern_builds(pattern, package, &roots.names, builds));
    }
    let implementation = implementation_roots(graph, &found, &roots.deps)?;
    found.extend(implementation);
    Ok(found)
}

fn input_repos_of<'a>(
    workspace: &Path,
    graph: &LoadGraph<'_>,
    inputs: impl Iterator<Item = &'a String>,
) -> Result<BTreeSet<String>, DxError> {
    let mut repos = BTreeSet::new();
    for rel in inputs {
        let Some(text) = read(workspace, rel)? else {
            continue;
        };
        repos.extend(
            repo_literals(&text, &graph.names)
                .map_err(|error| DxError::failure(format!("{rel}: {error}")))?,
        );
    }
    Ok(repos)
}

fn implementation_roots(
    graph: &mut LoadGraph<'_>,
    toolchain_builds: &[String],
    deps: &BTreeSet<String>,
) -> Result<Vec<String>, DxError> {
    let mut roots = Vec::new();
    let mut repos: BTreeSet<String> = BTreeSet::new();
    for rel in toolchain_builds {
        let Some(source) = read(graph.workspace, rel)? else {
            continue;
        };
        let package = rel.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
        for label in toolchain_attr_labels(&source) {
            if let Some((target, _)) = label_path(label, &package, &graph.names) {
                let dir = target.rsplit_once('/').map_or("", |(dir, _)| dir);
                for name in ["BUILD.bazel", "BUILD"] {
                    let build = if dir.is_empty() {
                        name.to_owned()
                    } else {
                        format!("{dir}/{name}")
                    };
                    if graph.workspace.join(&build).is_file() {
                        graph.add(&build, dir)?;
                        roots.push(build);
                    }
                }
            } else if let Some(repo) = repo_of(label).filter(|repo| !deps.contains(*repo)) {
                let _inserted = repos.insert(repo.to_owned());
            }
        }
    }
    if repos.is_empty() {
        return Ok(roots);
    }
    let candidates: Vec<String> = graph
        .loads
        .keys()
        .filter(|rel| {
            Path::new(rel)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("bzl"))
        })
        .cloned()
        .collect();
    for rel in candidates {
        let Some(source) = read(graph.workspace, &rel)? else {
            continue;
        };
        let literals = string_literals(&source);
        if !literals
            .iter()
            .any(|lit| repos.iter().any(|repo| repo_matches(lit, repo)))
        {
            continue;
        }
        let dir = rel.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
        roots.push(rel.clone());
        for lit in literals {
            if !Path::new(lit)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("bzl"))
            {
                continue;
            }
            if let Some((target, package)) = label_path(lit, &dir, &graph.names) {
                graph.add(&target, &package)?;
                roots.push(target);
            }
        }
    }
    Ok(roots)
}

/// Implicit dependencies.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn implicit_dependencies(
    workspace: &Path,
    aspect_labels: &[String],
) -> Result<ImplicitDependencies, DxError> {
    let graph = impact_graph(workspace, aspect_labels)?;
    let names = &graph.graph.names;
    let mut implicit = ImplicitDependencies::default();
    for entry in &graph.bazelrc_flag_labels {
        let (flag, label) = (&entry.0, &entry.1);
        let Some(value) = main_repo_label(label, names) else {
            continue;
        };
        match build_setting(flag, names) {
            Some(setting) => {
                let _inserted = implicit.settings.entry(value).or_default().insert(setting);
            }
            None => {
                let _inserted = implicit.global.insert(value);
            }
        }
    }
    for rel in &graph.aspect_inputs {
        let Some(text) = read(workspace, rel)? else {
            continue;
        };
        let labels = string_literals(&text)
            .into_iter()
            .filter(|literal| literal.starts_with("//") || literal.starts_with('@'))
            .filter(|literal| !is_starlark_file(literal))
            .filter_map(|literal| main_repo_label(literal, names));
        if graph.bazelrc_aspect_inputs.contains(rel) {
            implicit.global.extend(labels);
        } else {
            let users = graph.aspects_whose(|inputs| inputs.contains(rel));
            for label in labels {
                implicit
                    .aspect_tools
                    .entry(label)
                    .or_default()
                    .extend(users.iter().cloned());
            }
        }
    }
    let global = &implicit.global;
    implicit
        .aspect_tools
        .retain(|value, _| !global.contains(value));
    implicit.settings.retain(|value, _| !global.contains(value));
    Ok(implicit)
}

fn imports_of(file: &ModuleFile, referenced: &mut BTreeSet<String>) -> Imports {
    let rules: BTreeSet<&str> = file
        .calls_named("use_repo_rule")
        .filter_map(|call| call.binding.as_deref())
        .collect();
    let mut imports = Imports {
        complete: true,
        ..Imports::default()
    };
    for call in file.calls() {
        if matches!(call.name.as_str(), "inject_repo" | "override_repo") {
            match passed_repos(call) {
                Some(repos) => referenced.extend(repos),
                None => imports.passes_computed = true,
            }
        }
        let (binding, found) = if call.name == "use_repo" {
            let Some(Value::Ident(binding)) = call.positional.first() else {
                imports.complete = false;
                continue;
            };
            if !call.named.is_empty() {
                let _inserted = imports.aliased.insert(binding.clone());
            }
            (binding.as_str(), literal_names(call))
        } else if rules.contains(call.name.as_str()) {
            (
                call.name.as_str(),
                call.str("name").map(|name| vec![name.to_owned()]),
            )
        } else {
            continue;
        };
        match found {
            Some(found) => imports
                .by_binding
                .entry(binding.to_owned())
                .or_default()
                .extend(found),
            None => {
                let _inserted = imports.unknown.insert(binding.to_owned());
            }
        }
    }
    imports
}

fn is_ignored(rel: &str, ignores: &[String]) -> bool {
    ignores.iter().any(|prefix| {
        rel == prefix
            || rel
                .strip_prefix(prefix.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

fn is_main_label(text: &str, names: &[String]) -> bool {
    if text.starts_with("//") || text.starts_with(':') {
        return true;
    }
    Label::parse(text)
        .and_then(|label| label.repo_name())
        .is_some_and(|repo| main_repo(repo, names))
}

fn is_starlark_file(label: &str) -> bool {
    label.ends_with(".bzl") || label.ends_with(".scl")
}

fn label_path(label: &str, package: &str, names: &[String]) -> Option<(String, String)> {
    let (package, target) = match Label::parse(label) {
        Some(parsed) if parsed.relative => (package, parsed.name),
        Some(parsed) => {
            if parsed
                .repo_name()
                .is_some_and(|repo| !main_repo(repo, names))
            {
                return None;
            }
            (parsed.package, parsed.name)
        }
        None if label.starts_with('@') || label.starts_with("//") => return None,
        None => (package, label.strip_prefix(':').unwrap_or(label)),
    };
    if target.is_empty()
        || format!("{package}/{target}")
            .split('/')
            .any(|part| part == "..")
    {
        return None;
    }
    let path = if package.is_empty() {
        target.to_owned()
    } else {
        format!("{package}/{target}")
    };
    Some((path, package.to_owned()))
}

fn literal_arg<'a>(call: &'a Call, key: &str) -> Result<&'a str, DxError> {
    match call.positional.first().or_else(|| call.arg(key)) {
        Some(Value::Str(literal)) => Ok(&literal.value),
        _ => Err(DxError::failure(format!(
            "{} at line {} has no literal file label",
            call.name, call.line
        ))),
    }
}

fn literal_names(call: &Call) -> Option<Vec<String>> {
    if call.unpacked {
        return None;
    }
    let mut names: Vec<String> = call.named.iter().map(|entry| entry.0.clone()).collect();
    for value in call.positional.iter().skip(1) {
        let Value::Str(literal) = value else {
            return None;
        };
        names.push(literal.value.clone());
    }
    Some(names)
}

fn main_repo(repo: &str, names: &[String]) -> bool {
    repo.is_empty() || names.iter().any(|name| name == repo)
}

fn main_repo_label(label: &str, names: &[String]) -> Option<String> {
    let parsed = Label::parse(label)?;
    if parsed.relative
        || parsed
            .repo_name()
            .is_some_and(|repo| !main_repo(repo, names))
    {
        return None;
    }
    Some(format!("//{}:{}", parsed.package, parsed.name))
}

/// Module inputs.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn module_inputs(workspace: &Path) -> Result<ModuleInputs, DxError> {
    module_roots(workspace).map(|roots| roots.inputs)
}

fn module_roots(workspace: &Path) -> Result<ModuleRoots, DxError> {
    let mut roots = ModuleRoots {
        deps: BTreeSet::new(),
        extensions: Vec::new(),
        inputs: ModuleInputs {
            complete: true,
            files: Vec::new(),
        },
        names: Vec::new(),
        passes_computed: false,
        referenced: BTreeSet::new(),
        toolchains: Vec::new(),
    };
    let mut modules: Vec<(String, String)> = vec![("MODULE.bazel".to_owned(), String::new())];
    let mut seen_modules: BTreeSet<String> = BTreeSet::new();
    while let Some((rel, package)) = modules.pop() {
        if !seen_modules.insert(rel.clone()) {
            continue;
        }
        let Some(source) = read(workspace, &rel)? else {
            if rel == "MODULE.bazel" {
                roots.inputs.complete = false;
                return Ok(roots);
            }
            return Err(DxError::failure(format!("{rel} is included but missing")));
        };
        let file = ModuleFile::parse(&source)
            .map_err(|error| DxError::failure(format!("{rel}: {error}")))?;
        if rel == "MODULE.bazel" {
            roots.names = own_names(&file);
        }
        scan_inputs(&file, &package, &roots.names, &mut roots.inputs);
        roots.deps.extend(dep_repos(&file));
        roots.referenced.extend(
            repo_literals(&source, &roots.names)
                .map_err(|error| DxError::failure(format!("{rel}: {error}")))?,
        );
        let imports = imports_of(&file, &mut roots.referenced);
        roots.passes_computed |= imports.passes_computed;
        for call in file.calls() {
            module_call(
                &mut roots,
                &mut modules,
                &file,
                &imports,
                &rel,
                &package,
                call,
            )?;
        }
    }
    Ok(roots)
}

fn module_call(
    roots: &mut ModuleRoots,
    modules: &mut Vec<(String, String)>,
    file: &ModuleFile,
    imports: &Imports,
    rel: &str,
    package: &str,
    call: &Call,
) -> Result<(), DxError> {
    if matches!(
        call.name.as_str(),
        "register_toolchains" | "register_execution_platforms"
    ) {
        if call.unpacked {
            return Err(no_pattern(rel, call));
        }
        for value in &call.positional {
            let Value::Str(pattern) = value else {
                return Err(no_pattern(rel, call));
            };
            roots
                .toolchains
                .push((pattern.value.clone(), package.to_owned()));
        }
        return Ok(());
    }
    let (key, name_key) = match call.name.as_str() {
        "use_extension" => ("extension_bzl_file", "extension_name"),
        "use_repo_rule" => ("repo_rule_bzl_file", "repo_rule_name"),
        "include" => ("label", ""),
        _ => return Ok(()),
    };
    let label =
        literal_arg(call, key).map_err(|error| DxError::failure(format!("{rel}: {error}")))?;
    let Some(target) = label_path(label, package, &roots.names) else {
        if call.name == "include" {
            return Err(DxError::failure(format!(
                "{rel}: include {label:?} is not in the main repository"
            )));
        }
        return Ok(());
    };
    if call.name == "include" {
        roots.inputs.files.push(ModuleInput {
            extension: None,
            hub: None,
            path: target.0.clone(),
            tag: "include".to_owned(),
        });
        modules.push(target);
        return Ok(());
    }
    let binding = call.binding.as_deref().unwrap_or_default();
    let known =
        imports.complete && !imports.unknown.contains(binding) && call.arg("isolate").is_none();
    let symbol = binding_arg(call, 1, name_key);
    let prefix = format!("{binding}.");
    roots.extensions.push(ExtensionRoot {
        aliased: imports.aliased.contains(binding),
        imports: imports.by_binding.get(binding).cloned().unwrap_or_default(),
        name: symbol.clone().filter(|_| known),
        package: target.1,
        rel: target.0,
        symbol,
        tags: file
            .calls()
            .iter()
            .filter(|other| other.name.starts_with(&prefix))
            .cloned()
            .collect(),
    });
    Ok(())
}

fn named_repos(
    graph: &LoadGraph<'_>,
    rels: &BTreeSet<String>,
) -> Result<BTreeSet<String>, DxError> {
    let mut repos = BTreeSet::new();
    for rel in rels {
        repos.extend(graph.named_in(rel)?.iter().cloned());
    }
    Ok(repos)
}

fn computed_repo_prefixes(
    graph: &LoadGraph<'_>,
    rels: &BTreeSet<String>,
) -> Result<BTreeSet<String>, DxError> {
    let mut prefixes = BTreeSet::new();
    for rel in rels {
        prefixes.extend(graph.prefixes_in(rel)?.iter().cloned());
    }
    Ok(prefixes)
}

fn loads_ours(graph: &LoadGraph<'_>, inputs: &BTreeSet<String>, roots: &[ExtensionRoot]) -> bool {
    inputs
        .iter()
        .filter_map(|input| graph.external.get(input))
        .flatten()
        .any(|repo| {
            repo == "rules_dx"
                || repo.starts_with(['+', '~'])
                || roots.iter().any(|root| {
                    root.imports.contains(repo)
                        || root
                            .name
                            .as_ref()
                            .is_some_and(|name| extension_repo(name, &root.imports, repo))
                })
        })
}

fn computed_matches(prefixes: &BTreeSet<String>, imports: &BTreeSet<String>) -> bool {
    prefixes.iter().any(|prefix| {
        prefix.is_empty()
            || prefix.contains(['+', '~'])
            || imports
                .iter()
                .any(|import| import.starts_with(prefix.as_str()))
    })
}

fn literal_constant(source: &str, tail: &str) -> bool {
    let trimmed = tail.trim_start();
    let name: String = trimmed
        .chars()
        .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
        .collect();
    let closes = trimmed
        .strip_prefix(name.as_str())
        .is_some_and(|rest| rest.trim_start().starts_with(')'));
    if name.is_empty() || !closes || is_shadowed(source, &name) {
        return false;
    }
    let mut bound = source.lines().filter(|line| {
        line.strip_prefix(name.as_str())
            .is_some_and(|rest| rest.trim_start().starts_with(['=', '+', '|']))
    });
    let literal = bound
        .next()
        .and_then(|line| line.strip_prefix(name.as_str()))
        .and_then(|rest| rest.trim_start().strip_prefix("= "))
        .is_some_and(|value| {
            value.starts_with('"') && value.ends_with('"') && value.matches('"').count() == 2
        });
    literal && bound.next().is_none()
}

fn computed_prefixes(text: &str) -> BTreeSet<String> {
    let scanned = text
        .replace("use_param_file(\"@%s\"", "use_param_file(0")
        .replace("startswith(\"@@\")", "")
        .replace("startswith(\"@\")", "");
    let mut prefixes = BTreeSet::new();
    for literal in string_literals(&scanned) {
        let Some(rest) = literal.strip_prefix('@') else {
            continue;
        };
        let canonical = rest.strip_prefix('@').unwrap_or(rest);
        let literal_part = canonical.split(['%', '{']).next().unwrap_or_default();
        if literal_part.contains("//") || literal_part.contains(':') {
            continue;
        }
        let _inserted = prefixes.insert(literal_part.to_owned());
    }
    for tail in scanned.split("Label(").skip(1) {
        let first = tail.trim_start().chars().next();
        if first.is_some_and(|ch| ch != '"' && ch != '\'') && !literal_constant(&scanned, tail) {
            let _inserted = prefixes.insert(String::new());
        }
    }
    prefixes
}

fn names_repo(literals: &BTreeSet<String>, repo: &str) -> bool {
    let label = format!("@{repo}//");
    literals
        .iter()
        .any(|literal| literal.contains(&label) || literal.strip_prefix('@') == Some(repo))
}

fn no_pattern(rel: &str, call: &Call) -> DxError {
    DxError::failure(format!(
        "{rel}: {} at line {} has no literal target pattern",
        call.name, call.line
    ))
}

fn dep_repos(file: &ModuleFile) -> impl Iterator<Item = String> + '_ {
    file.calls_named("bazel_dep")
        .filter_map(Call::dep_repo_name)
        .map(str::to_owned)
}

fn own_names(file: &ModuleFile) -> Vec<String> {
    file.calls_named("module")
        .flat_map(|call| [call.str("name"), call.str("repo_name")])
        .flatten()
        .map(str::to_owned)
        .collect()
}

fn passed_repos(call: &Call) -> Option<Vec<String>> {
    if call.unpacked {
        return None;
    }
    call.positional
        .iter()
        .skip(1)
        .chain(call.named.iter().map(|entry| &entry.1))
        .map(|value| {
            if let Value::Str(literal) = value {
                Some(literal.value.clone())
            } else {
                None
            }
        })
        .collect()
}

fn pattern_builds(
    pattern: &str,
    package: &str,
    names: &[String],
    builds: &[(String, String)],
) -> Vec<String> {
    if pattern.starts_with('-') {
        return Vec::new();
    }
    let spec = match Label::parse(pattern) {
        Some(label) if label.relative => package,
        Some(label) => {
            if label
                .repo_name()
                .is_some_and(|repo| !main_repo(repo, names))
            {
                return Vec::new();
            }
            label.package
        }
        None if pattern.starts_with(['@', ':']) || pattern.starts_with("//") => {
            return Vec::new();
        }
        None => {
            let joined = if package.is_empty() {
                pattern.to_owned()
            } else {
                format!("{package}/{pattern}")
            };
            let mut found = pattern_builds(&format!("//{joined}"), "", names, builds);
            if !pattern.contains('/') && !pattern.contains(':') {
                found.extend(pattern_builds(&format!("//{package}"), "", names, builds));
            }
            return found;
        }
    };
    if spec.split('/').any(|part| part == "..") {
        return Vec::new();
    }
    let recursive = if spec == "..." {
        Some("")
    } else {
        spec.strip_suffix("/...")
    };
    builds
        .iter()
        .filter(|entry| {
            let build_package = entry.1.as_str();
            match recursive {
                Some("") => true,
                Some(prefix) => {
                    build_package == prefix
                        || build_package
                            .strip_prefix(prefix)
                            .is_some_and(|tail| tail.starts_with('/'))
                }
                None => build_package == spec,
            }
        })
        .map(|entry| entry.0.clone())
        .collect()
}

/// Whether a file last modified at `modified` is racy: an edit of the same size within the mtime
/// granularity could leave its size and mtime unchanged, so they cannot vouch for its content.
#[inline]
#[must_use]
pub fn is_racy(modified: SystemTime) -> bool {
    !SystemTime::now()
        .duration_since(modified)
        .is_ok_and(|age| age >= RACY_WINDOW)
}

/// Reads a file, serving repeat reads in this process from memory while its size and mtime hold.
///
/// # Errors
///
/// Returns an error when the file cannot be read.
#[inline]
pub fn read_cached(path: &Path) -> io::Result<Arc<[u8]>> {
    static FILES: OnceLock<Mutex<CachedFiles>> = OnceLock::new();
    let meta = fs::metadata(path)?;
    if meta.is_dir() {
        return Err(io::ErrorKind::IsADirectory.into());
    }
    let settled = meta.modified().ok().filter(|modified| !is_racy(*modified));
    let Some(modified) = settled else {
        return fs::read(path).map(Arc::from);
    };
    let key: Stamp = (meta.len(), modified);
    let files = FILES.get_or_init(Mutex::default);
    let hit = files.lock().ok().and_then(|held| {
        held.get(path)
            .filter(|entry| entry.0 == key)
            .map(|entry| Arc::clone(&entry.1))
    });
    if let Some(bytes) = hit {
        return Ok(bytes);
    }
    let bytes: Arc<[u8]> = Arc::from(fs::read(path)?);
    if let Ok(mut held) = files.lock() {
        drop(held.insert(path.to_path_buf(), (key, Arc::clone(&bytes))));
    }
    Ok(bytes)
}

fn read(workspace: &Path, rel: &str) -> Result<Option<String>, DxError> {
    let decoded = read_cached(&workspace.join(rel)).and_then(|bytes| {
        str::from_utf8(&bytes).map(str::to_owned).map_err(|_utf8| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "stream did not contain valid UTF-8",
            )
        })
    });
    match decoded {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::IsADirectory => Ok(None),
        Err(error) => Err(DxError::infra(format!("cannot read {rel}: {error}"))),
    }
}

/// Read bazelignore.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn read_bazelignore(workspace: &Path) -> Result<Vec<String>, DxError> {
    let Some(text) = read(workspace, ".bazelignore")? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("./").unwrap_or(line);
        let line = line.trim_end_matches('/');
        if line.is_empty() || line == "." {
            continue;
        }
        out.push(line.to_owned());
    }
    Ok(out)
}

/// Repo impact.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn repo_impact(
    workspace: &Path,
    repos: &[String],
    aspect_labels: &[String],
) -> Result<BTreeMap<String, BzlImpact>, DxError> {
    let graph = impact_graph(workspace, aspect_labels)?;
    let mut impact = BTreeMap::new();
    for repo in repos {
        let Some(extensions) = graph.extensions_using(|inputs| graph.loads_repo(inputs, repo))
        else {
            let _inserted = impact.insert(
                repo.clone(),
                BzlImpact::Global(format!("module extension input loads @{repo}")),
            );
            continue;
        };
        let named = |names: &BTreeSet<String>| names.iter().any(|name| repo_matches(name, repo));
        let effect = if graph.loads_repo(&graph.bazelrc_aspect_inputs, repo) {
            BzlImpact::Global(format!("bazelrc aspect loads @{repo}"))
        } else if named(&graph.bazelrc_aspect_repos) {
            BzlImpact::Global(format!("bazelrc aspect attribute names @{repo}"))
        } else if graph.loads_repo(&graph.toolchain_inputs, repo) {
            BzlImpact::Global(format!("toolchain input loads @{repo}"))
        } else if named(&graph.input_repos) {
            BzlImpact::Global(format!("module extension or toolchain input names @{repo}"))
        } else if graph.module_repos.as_ref().is_none_or(named) {
            BzlImpact::Global(format!("MODULE.bazel call names @{repo}"))
        } else if named(&graph.bazelrc_repos) {
            BzlImpact::Global(format!("bazelrc names @{repo}"))
        } else {
            let mut loading = graph.aspects_whose(|inputs| graph.loads_repo(inputs, repo));
            loading.extend(
                graph
                    .aspects
                    .iter()
                    .filter(|label| repo_of(label).is_some_and(|name| repo_matches(name, repo)))
                    .cloned(),
            );
            let aspect = if loading.is_empty() {
                named(&graph.aspect_repos).then(|| {
                    (
                        format!("aspect attribute names @{repo}"),
                        graph.aspects.iter().cloned().collect(),
                    )
                })
            } else {
                Some((format!("aspect loads @{repo}"), loading))
            };
            let starts = graph
                .graph
                .external
                .iter()
                .filter(|entry| entry.1.iter().any(|name| repo_matches(name, repo)))
                .map(|(rel, _)| rel.as_str())
                .collect();
            graph.effect(&extensions, graph.loading_packages(starts), aspect)
        };
        let _inserted = impact.insert(repo.clone(), effect);
    }
    Ok(impact)
}

fn repo_literals(
    source: &str,
    names: &[String],
) -> Result<BTreeSet<String>, dx_module_bazel::ModuleError> {
    Ok(dx_module_bazel::string_literals(source)?
        .iter()
        .filter(|literal| literal.starts_with('@') && !is_starlark_file(literal))
        .filter_map(|literal| repo_of(literal))
        .filter(|repo| !main_repo(repo, names))
        .map(str::to_owned)
        .collect())
}

fn repo_matches(name: &str, repo: &str) -> bool {
    name == repo || (repo.ends_with('+') && name.starts_with(repo))
}

fn scan_inputs(file: &ModuleFile, package: &str, names: &[String], inputs: &mut ModuleInputs) {
    let mut extensions: BTreeMap<&str, (String, String)> = BTreeMap::new();
    let mut rules: BTreeMap<&str, (String, String)> = BTreeMap::new();
    for call in file.calls() {
        let Some(binding) = call.binding.as_deref() else {
            continue;
        };
        let (bindings, file_key, name_key) = match call.name.as_str() {
            "use_extension" => (&mut extensions, "extension_bzl_file", "extension_name"),
            "use_repo_rule" => (&mut rules, "repo_rule_bzl_file", "repo_rule_name"),
            _ => continue,
        };
        let bzl = binding_arg(call, 0, file_key).unwrap_or_default();
        let name = binding_arg(call, 1, name_key).unwrap_or_default();
        let _inserted = bindings.insert(binding, (bzl, name));
    }
    for call in file.calls() {
        if UNSCANNED_CALLS.contains(&call.name.as_str()) {
            continue;
        }
        let (extension, tag) = if let Some(rule) = rules.get(call.name.as_str()) {
            (Some(rule.clone()), call.name.clone())
        } else if let Some((binding, tag)) = call.name.split_once('.') {
            match extensions.get(binding) {
                Some(extension) => (Some(extension.clone()), tag.to_owned()),
                None => continue,
            }
        } else if call.name.ends_with("_override") {
            (None, call.name.clone())
        } else {
            continue;
        };
        if call.unpacked {
            inputs.complete = false;
        }
        let mut labels = Vec::new();
        for value in call
            .positional
            .iter()
            .chain(call.named.iter().map(|entry| &entry.1))
        {
            value_labels(value, &mut labels, &mut inputs.complete);
        }
        let hub = call
            .str("hub_name")
            .or_else(|| call.str("name"))
            .map(str::to_owned);
        for label in labels {
            if !is_main_label(label, names) {
                continue;
            }
            if let Some((path, _)) = label_path(label, package, names) {
                inputs.files.push(ModuleInput {
                    path,
                    extension: extension.clone(),
                    tag: tag.clone(),
                    hub: hub.clone(),
                });
            }
        }
    }
}

fn toolchain_attr_labels(source: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for (at, _) in source.match_indices("toolchain") {
        let Some((head, from_at)) = source.split_at_checked(at) else {
            continue;
        };
        let before = head.chars().next_back();
        if before.is_some_and(|ch| ch.is_alphanumeric() || ch == '_') {
            continue;
        }
        let Some(tail) = from_at.strip_prefix("toolchain") else {
            continue;
        };
        let tail = tail.trim_start();
        let Some(tail) = tail.strip_prefix('=') else {
            continue;
        };
        let Some(tail) = tail.trim_start().strip_prefix('"') else {
            continue;
        };
        if let Some((label, _)) = tail.split_once('"') {
            found.push(label);
        }
    }
    found
}

fn value_labels<'a>(value: &'a Value, labels: &mut Vec<&'a str>, complete: &mut bool) {
    match value {
        Value::Str(literal) => labels.push(&literal.value),
        Value::List(items) => {
            for item in items {
                value_labels(item, labels, complete);
            }
        }
        Value::Dict(entries) => {
            for entry in entries {
                let (key, item) = (&entry.0, &entry.1);
                value_labels(key, labels, complete);
                value_labels(item, labels, complete);
            }
        }
        Value::Ident(name) if matches!(name.as_str(), "True" | "False" | "None") => {}
        Value::Ident(_) | Value::Computed { .. } => *complete = false,
    }
}

/// Walk workspace. Inside a [`crate::FileSnapshot`] the listing is taken once per root.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn walk_workspace(
    workspace: &Path,
    skip: &[&str],
    mut visit: impl FnMut(&str, &str, &str) -> bool,
) -> Result<(), DxError> {
    let listed = families::snapshot_walk(workspace, skip, || list_workspace(workspace, skip))?;
    for file in listed.iter() {
        if visit(&file.name, &file.rel, &file.dir) {
            break;
        }
    }
    Ok(())
}

fn list_workspace(workspace: &Path, skip: &[&str]) -> Result<Vec<Listed>, DxError> {
    let ignores = read_bazelignore(workspace)?;
    let mut listed = Vec::new();
    let mut dirs: Vec<String> = vec![String::new()];
    while let Some(dir) = dirs.pop() {
        let shown = if dir.is_empty() { "." } else { dir.as_str() };
        let entries = fs::read_dir(workspace.join(&dir))
            .map_err(|error| DxError::infra(format!("cannot read {shown}: {error}")))?;
        for entry in entries {
            let entry =
                entry.map_err(|error| DxError::infra(format!("cannot read {shown}: {error}")))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if dir.is_empty() {
                name.clone()
            } else {
                format!("{dir}/{name}")
            };
            let kind = entry
                .file_type()
                .map_err(|error| DxError::infra(format!("cannot read {rel}: {error}")))?;
            if kind.is_dir() {
                if !skip.contains(&name.as_str()) && !is_ignored(&rel, &ignores) {
                    dirs.push(rel);
                }
            } else {
                listed.push(Listed {
                    dir: dir.clone(),
                    name,
                    rel,
                });
            }
        }
    }
    Ok(listed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock_hubs::{lock_of, manifest_of};
    use dx_error::ErrorKind;
    use dx_test_scratch::write;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    #[test]
    fn a_settled_file_is_read_once_and_a_fresh_one_every_time() {
        let scratch = dx_test_scratch::scratch("dx-load-graph-read-cached-").unwrap();
        let path = scratch.path().join("a.bzl");
        let stamped = |text: &str, at: SystemTime| {
            fs::write(&path, text).unwrap();
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(at)
                .unwrap();
        };
        let old = SystemTime::now() - Duration::from_secs(3600);
        stamped("a\n", old);
        assert_eq!(&*read_cached(&path).unwrap(), b"a\n");
        stamped("b\n", old);
        assert_eq!(&*read_cached(&path).unwrap(), b"a\n");
        stamped("bb\n", old);
        assert_eq!(&*read_cached(&path).unwrap(), b"bb\n");

        let now = SystemTime::now();
        stamped("c\n", now);
        assert_eq!(&*read_cached(&path).unwrap(), b"c\n");
        stamped("d\n", now);
        assert_eq!(&*read_cached(&path).unwrap(), b"d\n");
    }

    #[test]
    fn a_directory_named_like_a_bzl_file_reads_as_absent() {
        let scratch = dx_test_scratch::scratch("dx-load-graph-bzl-dir-").unwrap();
        write(scratch.path(), "patches/tar.bzl/BUILD.bazel", "").unwrap();
        assert_eq!(read(scratch.path(), "patches/tar.bzl").unwrap(), None);
    }

    #[test]
    fn a_graph_parses_each_file_once_however_often_it_is_asked() {
        let scratch = dx_test_scratch::scratch("dx-load-graph-parse-once-").unwrap();
        let root = scratch.path();
        write(
            root,
            "a.bzl",
            "load(\"//:b.bzl\", \"helper\")\ndef run():\n    helper()\n",
        )
        .unwrap();
        write(root, "b.bzl", "def helper():\n    pass\n").unwrap();
        let graph = graph_over(root);
        let first = graph.symbol_closure("a.bzl", "", "run").unwrap();
        assert_eq!(
            first,
            BTreeSet::from(["a.bzl".to_owned(), "b.bzl".to_owned()])
        );
        let first_function = graph.function_of("a.bzl", "run").unwrap().unwrap();
        let first_bindings = graph.bindings_of("a.bzl").unwrap();
        write(
            root,
            "a.bzl",
            "def run():\n    pass\ndef other():\n    pass\n",
        )
        .unwrap();
        assert_eq!(graph.symbol_closure("a.bzl", "", "run").unwrap(), first);
        assert_eq!(
            *graph.function_of("a.bzl", "run").unwrap().unwrap(),
            *first_function
        );
        assert_eq!(graph.bindings_of("a.bzl").unwrap(), first_bindings);
        assert_eq!(
            graph_over(root).symbol_closure("a.bzl", "", "run").unwrap(),
            BTreeSet::from(["a.bzl".to_owned()])
        );
    }

    #[test]
    fn shared_aspect_core_widens_every_aspect_file_that_loads_it() {
        let scratch = dx_test_scratch::scratch("dx-load-shared-aspect-core-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(root, "core/quality/core.bzl", "CORE = 1\n").unwrap();
        write(
            root,
            "core/quality/a.bzl",
            "load(\":core.bzl\", \"CORE\")\nload(\":only_a.bzl\", \"A\")\n",
        )
        .unwrap();
        write(root, "core/quality/only_a.bzl", "A = 1\n").unwrap();
        write(
            root,
            "core/quality/b.bzl",
            "load(\":core.bzl\", \"CORE\")\n",
        )
        .unwrap();
        write(
            root,
            "core/quality/BUILD.bazel",
            "load(\":core.bzl\", \"CORE\")\n",
        )
        .unwrap();
        write(
            root,
            "fixtures/BUILD.bazel",
            "load(\"//core/quality:b.bzl\", \"CORE\")\n",
        )
        .unwrap();
        let aspects = [
            "//core/quality:a.bzl%format",
            "//core/quality:a.bzl%lint",
            "//core/quality:b.bzl%lint",
        ];
        assert_eq!(
            impact(root, &["core/quality/core.bzl"], &aspects),
            [(
                "core/quality/core.bzl".to_owned(),
                aspect(
                    "aspect input core/quality/core.bzl",
                    &aspects,
                    &[],
                    &["//core/quality:all", "//fixtures:all"]
                )
            )]
        );
        assert_eq!(
            impact(root, &["core/quality/only_a.bzl"], &aspects),
            [(
                "core/quality/only_a.bzl".to_owned(),
                aspect(
                    "aspect input core/quality/only_a.bzl",
                    &["//core/quality:a.bzl%format", "//core/quality:a.bzl%lint"],
                    &[],
                    &[]
                )
            )]
        );
    }

    fn aspect(reason: &str, aspects: &[&str], names: &[&str], packages: &[&str]) -> BzlImpact {
        BzlImpact::Aspect {
            reason: reason.to_owned(),
            aspects: aspects.iter().map(ToString::to_string).collect(),
            names: names.iter().map(ToString::to_string).collect(),
            packages: packages.iter().map(ToString::to_string).collect(),
        }
    }

    #[test]
    fn aspect_closure_labels_are_aspect_tools_but_provider_loads_add_none() {
        let scratch = dx_test_scratch::scratch("dx-load-implicit-aspects-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(
            root,
            "lint/aspect.bzl",
            "load(\"//lint:runner.bzl\", \"RUNNER\")\nload(\"//testing:providers.bzl\", \"SubjectInfo\")\n",
        )
        .unwrap();
        write(
            root,
            "lint/runner.bzl",
            "RUNNER = {\"_runner\": attr.label(default = \"//tools:runner\")}\n",
        )
        .unwrap();
        write(
            root,
            "testing/providers.bzl",
            "load(\"//core:canonical.bzl\", \"strip\")\nSubjectInfo = provider(fields = [\"fields\"])\n",
        )
        .unwrap();
        write(
            root,
            "testing/defs.bzl",
            "HARNESS = attr.label(default = \"//tools:harness\")\n",
        )
        .unwrap();
        write(
            root,
            "core/canonical.bzl",
            "def strip(text):\n    return text\n",
        )
        .unwrap();
        assert_eq!(
            implicit_dependencies(root, &["//lint:aspect.bzl%lint".to_owned()]).unwrap(),
            ImplicitDependencies {
                global: BTreeSet::new(),
                aspect_tools: BTreeMap::from([(
                    "//tools:runner".to_owned(),
                    BTreeSet::from(["//lint:aspect.bzl%lint".to_owned()])
                )]),
                settings: BTreeMap::new(),
            }
        );
    }

    #[test]
    fn bazelrc_aspect_closure_labels_are_global() {
        let scratch = dx_test_scratch::scratch("dx-load-implicit-rc-aspects-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(
            root,
            ".bazelrc",
            "build --aspects=//rc:aspect.bzl%rc_aspect\n",
        )
        .unwrap();
        write(
            root,
            "rc/aspect.bzl",
            "load(\"//lint:runner.bzl\", \"RUNNER\")\nRC = attr.label(default = \"//tools:rc\")\n",
        )
        .unwrap();
        write(
            root,
            "lint/aspect.bzl",
            "load(\"//lint:runner.bzl\", \"RUNNER\")\nLINT = attr.label(default = \"//tools:lint\")\n",
        )
        .unwrap();
        write(
            root,
            "lint/runner.bzl",
            "RUNNER = attr.label(default = \"//tools:runner\")\n",
        )
        .unwrap();
        assert_eq!(
            implicit_dependencies(root, &["//lint:aspect.bzl%lint".to_owned()]).unwrap(),
            ImplicitDependencies {
                global: BTreeSet::from([
                    "//rc:aspect.bzl%rc_aspect".to_owned(),
                    "//tools:rc".to_owned(),
                    "//tools:runner".to_owned(),
                ]),
                aspect_tools: BTreeMap::from([(
                    "//tools:lint".to_owned(),
                    BTreeSet::from(["//lint:aspect.bzl%lint".to_owned()])
                )]),
                settings: BTreeMap::new(),
            }
        );
    }

    #[test]
    fn bazelrc_aspects_widen_and_caller_aspects_widen_only_aspects() {
        let scratch = dx_test_scratch::scratch("dx-load-aspects-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(
            root,
            ".bazelrc",
            "import %workspace%/tools/preset.bazelrc\ntry-import %workspace%/missing.bazelrc\n",
        )
        .unwrap();
        write(
            root,
            "tools/preset.bazelrc",
            "build --aspects=//rc:aspect.bzl%rc_aspect,@rules_x//:x.bzl%x # lint\n",
        )
        .unwrap();
        write(root, "rc/aspect.bzl", "load(\":rc_helper.bzl\", \"h\")\n").unwrap();
        write(root, "rc/rc_helper.bzl", "H = 1\n").unwrap();
        write(root, "core/quality/aspects.bzl", "A = 1\n").unwrap();
        write(root, "py/aspects.bzl", "B = 1\n").unwrap();
        write(
            root,
            "app/BUILD.bazel",
            "load(\"//core/quality:aspects.bzl\", \"a\")\n",
        )
        .unwrap();
        write(root, "plain.bzl", "P = 1\n").unwrap();
        assert_eq!(
            impact(
                root,
                &["plain.bzl", "core/quality/aspects.bzl", "rc/rc_helper.bzl"],
                &[
                    "@demo//core/quality:aspects.bzl%lint_aspect",
                    "@demo//py:aspects.bzl%py_lint"
                ]
            ),
            [
                (
                    "core/quality/aspects.bzl".to_owned(),
                    aspect(
                        "aspect input core/quality/aspects.bzl",
                        &["@demo//core/quality:aspects.bzl%lint_aspect"],
                        &[],
                        &["//app:all"]
                    )
                ),
                packages("plain.bzl", &[]),
                global("rc/rc_helper.bzl", "bazelrc aspect input"),
            ]
        );
    }

    #[test]
    fn bazelrc_flag_targets_keep_main_repo_labels() {
        let scratch = dx_test_scratch::scratch("dx-load-flag-targets-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(
            root,
            ".bazelrc",
            "try-import %workspace%/tools/preset.bazelrc\nbuild --@other//:p=@other//:v\n",
        )
        .unwrap();
        write(
            root,
            "tools/preset.bazelrc",
            "build --@rules_dx//:policy=//.dx:policy\nbuild --@rules_rust//rust/settings:clippy.toml=@demo//tools/workspace:clippy.toml\nbuild --@rules_rust//rust/settings:clippy_flag=-Dclippy::panic\n",
        )
        .unwrap();
        assert_eq!(
            bazelrc_flag_targets(root).unwrap(),
            BTreeSet::from([
                "//.dx:policy".to_owned(),
                "//tools/workspace:clippy.toml".to_owned(),
            ])
        );
    }

    #[test]
    fn build_parse_errors_fail() {
        let scratch = dx_test_scratch::scratch("dx-load-build-error-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(root, "app/BUILD.bazel", "load(\"//:defs.bzl\"\n").unwrap();
        let error = bzl_impact(root, &["defs.bzl".to_owned()], &[]).expect_err("parse error");
        assert!(error.message().starts_with("app/BUILD.bazel: "), "{error}");
    }

    #[test]
    fn build_setting_values_stay_apart_from_global_flag_values() {
        let scratch = dx_test_scratch::scratch("dx-load-implicit-settings-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(
            root,
            ".bazelrc",
            "common --@rules_dx//config:workspace=//.dx:policy\nbuild --@demo//cfg:mode //cfg:fast\nbuild --//cfg:shared=//tc:shared\nbuild --extra_toolchains=//tc:all,//tc:shared\nbuild --platforms=@other//:p\n",
        )
        .unwrap();
        assert_eq!(
            implicit_dependencies(root, &[]).unwrap(),
            ImplicitDependencies {
                global: BTreeSet::from(["//tc:all".to_owned(), "//tc:shared".to_owned()]),
                aspect_tools: BTreeMap::new(),
                settings: BTreeMap::from([
                    (
                        "//.dx:policy".to_owned(),
                        BTreeSet::from(["@rules_dx//config:workspace".to_owned()]),
                    ),
                    (
                        "//cfg:fast".to_owned(),
                        BTreeSet::from(["//cfg:mode".to_owned()]),
                    ),
                ]),
            }
        );
    }

    #[test]
    fn computed_toolchain_pattern_fails() {
        let scratch = dx_test_scratch::scratch("dx-load-toolchain-computed-").unwrap();
        let root = scratch.path();
        let changed = ["defs.bzl".to_owned()];
        for call in [
            "register_toolchains(*TCS)",
            "register_toolchains(NAME)",
            "register_execution_platforms(\"//p:all\", NAME)",
        ] {
            write(
                root,
                "MODULE.bazel",
                &format!("module(name = \"demo\")\n{call}\n"),
            )
            .unwrap();
            let error = bzl_impact(root, &changed, &[]).expect_err("computed pattern");
            let name = call.split('(').next().unwrap_or_default();
            assert!(
                error.message().starts_with(&format!(
                    "MODULE.bazel: {name} at line 2 has no literal target pattern"
                )),
                "{error}"
            );
        }
    }

    #[test]
    fn deleted_bzl_still_matches_its_loaders() {
        let scratch = dx_test_scratch::scratch("dx-load-deleted-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(
            root,
            "app/BUILD.bazel",
            "load(\"//tools:gone.bzl\", \"g\")\n",
        )
        .unwrap();
        assert_eq!(
            impact(root, &["tools/gone.bzl"], &[]),
            [packages("tools/gone.bzl", &["//app:all"])]
        );
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\nregister_toolchains(\"//tc:all\")\n",
        )
        .unwrap();
        write(
            root,
            "tc/BUILD.bazel",
            "load(\"//tools:tc_gone.bzl\", \"t\")\n",
        )
        .unwrap();
        assert_eq!(
            impact(root, &["tools/gone.bzl", "tools/tc_gone.bzl"], &[]),
            [
                packages("tools/gone.bzl", &["//app:all"]),
                global("tools/tc_gone.bzl", "toolchain input"),
            ]
        );
    }

    fn extension(path: &str, names: &[&str], packages: &[&str]) -> (String, BzlImpact) {
        (
            path.to_owned(),
            BzlImpact::Extensions {
                names: names.iter().map(ToString::to_string).collect(),
                packages: packages.iter().map(ToString::to_string).collect(),
            },
        )
    }

    #[test]
    fn extension_files_fail_on_parse_errors() {
        let scratch = dx_test_scratch::scratch("dx-ext-error-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\nx = use_extension(\"//tools:ext.bzl\", \"x\")\n",
        )
        .unwrap();
        write(root, "tools/ext.bzl", "load(\":a.bzl\"\n").unwrap();
        let changed = ["tools/a.bzl".to_owned()];
        let error = bzl_impact(root, &changed, &[]).expect_err("parse error");
        assert!(error.message().starts_with("tools/ext.bzl: "), "{error}");
        write(root, "MODULE.bazel", "module(name = \n").unwrap();
        let module_error = bzl_impact(root, &changed, &[]).expect_err("module parse error");
        assert!(
            module_error.message().starts_with("MODULE.bazel: "),
            "{module_error}"
        );
    }

    #[test]
    fn extension_files_follow_the_loads_their_symbol_reads() {
        let scratch = dx_test_scratch::scratch("dx-ext-helper-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\", repo_name = \"own\")\nx = use_extension(\"//tools:ext.bzl\", \"x\")\ny = use_extension(\"//tools:ext.bzl\", \"y\")\n",
        ).unwrap();
        write(
            root,
            "tools/ext.bzl",
            "load(\":helper.bzl\", \"h\")\nload(\"@demo//lib:shared.bzl\", \"s\")\nload(\"@own//lib:own.bzl\", \"o\")\nload(\"@bazel_tools//tools/build_defs/repo:http.bzl\", \"http_archive\")\nload(\"//lib:only_y.bzl\", \"Y\")\n\ndef _x_impl(ctx):\n    http_archive(name = h + s)\n\nx = module_extension(implementation = _x_impl, doc = o)\n\ny = module_extension(implementation = lambda ctx: Y)\n",
        ).unwrap();
        write(
            root,
            "tools/helper.bzl",
            "load(\"//lib:deep.bzl\", \"d\")\nload(\"//lib:unused.bzl\", \"u\")\n\nh = d\n",
        )
        .unwrap();
        write(root, "lib/shared.bzl", "S = 1\n").unwrap();
        write(root, "lib/own.bzl", "O = 1\n").unwrap();
        write(root, "lib/deep.bzl", "D = 1\n").unwrap();
        write(root, "lib/unused.bzl", "U = 1\n").unwrap();
        write(root, "lib/only_y.bzl", "Y = 1\n").unwrap();
        write(
            root,
            "app/BUILD.bazel",
            "load(\"//lib:shared.bzl\", \"s\")\n",
        )
        .unwrap();
        assert_eq!(
            impact(
                root,
                &[
                    "lib/deep.bzl",
                    "lib/only_y.bzl",
                    "lib/own.bzl",
                    "lib/shared.bzl",
                    "lib/unused.bzl",
                    "tools/ext.bzl",
                    "tools/helper.bzl"
                ],
                &[]
            ),
            [
                extension("lib/deep.bzl", &["x"], &[]),
                extension("lib/only_y.bzl", &["y"], &[]),
                extension("lib/own.bzl", &["x"], &[]),
                extension("lib/shared.bzl", &["x"], &["//app:all"]),
                packages("lib/unused.bzl", &[]),
                extension("tools/ext.bzl", &["x", "y"], &[]),
                extension("tools/helper.bzl", &["x"], &[]),
            ]
        );
    }

    #[test]
    fn extension_files_name_direct_extensions_and_repo_rules() {
        let scratch = dx_test_scratch::scratch("dx-ext-direct-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\nx = use_extension(\"//tools/ext:x.bzl\", \"x\")\nr = use_repo_rule(repo_rule_bzl_file = \"@@//tools:repo.bzl\", repo_rule_name = \"r\")\ny = use_extension(\":root.bzl\", \"y\")\n",
        ).unwrap();
        write(root, "tools/ext/x.bzl", "X = 1\n").unwrap();
        write(root, "tools/repo.bzl", "R = 1\n").unwrap();
        write(root, "root.bzl", "Y = 1\n").unwrap();
        write(root, "other.bzl", "O = 1\n").unwrap();
        assert_eq!(
            impact(
                root,
                &["other.bzl", "root.bzl", "tools/ext/x.bzl", "tools/repo.bzl"],
                &[]
            ),
            [
                packages("other.bzl", &[]),
                extension("root.bzl", &["y"], &[]),
                extension("tools/ext/x.bzl", &["x"], &[]),
                extension("tools/repo.bzl", &["r"], &[]),
            ]
        );
    }

    #[test]
    fn extension_files_read_included_module_files() {
        let scratch = dx_test_scratch::scratch("dx-ext-include-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\ninclude(\"//deps:go.MODULE.bazel\")\n",
        )
        .unwrap();
        write(
            root,
            "deps/go.MODULE.bazel",
            "go = use_extension(\"//deps:go.bzl\", \"go\")\n",
        )
        .unwrap();
        write(root, "deps/go.bzl", "G = 1\n").unwrap();
        assert_eq!(
            impact(root, &["deps/go.bzl"], &[]),
            [extension("deps/go.bzl", &["go"], &[])]
        );
    }

    #[test]
    fn extension_files_skip_external_extensions_and_missing_module() {
        let scratch = dx_test_scratch::scratch("dx-ext-external-").unwrap();
        let root = scratch.path();
        write(root, "rust/extensions.bzl", "R = 1\n").unwrap();
        assert_eq!(
            impact(root, &["rust/extensions.bzl"], &[]),
            [packages("rust/extensions.bzl", &[])]
        );
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\nrust = use_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\n",
        ).unwrap();
        assert_eq!(
            impact(root, &["rust/extensions.bzl"], &[]),
            [packages("rust/extensions.bzl", &[])]
        );
    }

    #[test]
    fn extension_files_widen_when_their_repos_reach_everything() {
        let scratch = dx_test_scratch::scratch("dx-ext-global-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\n\
tc = use_extension(\"//e:tc.bzl\", \"tc\")\nuse_repo(tc, \"tc_repo\")\nregister_toolchains(\"@tc_repo//:all\")\n\
src = use_extension(\"//e:src.bzl\", \"src\")\nuse_repo(src, src_repo = \"real\")\n\
sink = use_extension(\"//e:sink.bzl\", \"sink\")\nsink.pin(lock = \"@src_repo//:lock\")\n\
iso = use_extension(\"//e:iso.bzl\", \"iso\", isolate = True)\n\
dyn = use_extension(\"//e:dyn.bzl\", \"dyn\")\nuse_repo(dyn, NAMES)\n\
rc = use_extension(\"//e:rc.bzl\", \"rc\")\nuse_repo(rc, \"rc_repo\")\n\
plain = use_extension(\"//e:plain.bzl\", \"plain\")\nuse_repo(plain, \"plain_repo\")\n\
dep = use_extension(\"//e:dep.bzl\", \"dep\")\nuse_repo(dep, \"dep_repo\")\n",
        )
        .unwrap();
        for name in ["tc", "src", "iso", "dyn", "rc", "plain", "dep"] {
            write(root, &format!("e/{name}.bzl"), "X = 1\n").unwrap();
        }
        write(root, "e/sink.bzl", "load(\"@dep_repo//:x.bzl\", \"x\")\n").unwrap();
        write(
            root,
            "app/BUILD.bazel",
            "load(\"@plain_repo//:defs.bzl\", \"p\")\n",
        )
        .unwrap();
        write(root, ".bazelrc", "build --@rc_repo//:flag=1\n").unwrap();
        let changed = ["dep", "dyn", "iso", "plain", "rc", "sink", "src", "tc"]
            .map(|name| format!("e/{name}.bzl"));
        let changed: Vec<&str> = changed.iter().map(String::as_str).collect();
        assert_eq!(
            impact(root, &changed, &[]),
            [
                global("e/dep.bzl", "module extension input"),
                global("e/dyn.bzl", "module extension input"),
                global("e/iso.bzl", "module extension input"),
                extension("e/plain.bzl", &["plain"], &["//app:all"]),
                global("e/rc.bzl", "module extension input"),
                extension("e/sink.bzl", &["sink"], &[]),
                global("e/src.bzl", "module extension input"),
                global("e/tc.bzl", "module extension input"),
            ]
        );
        write(root, ".bazelrc", "build --@@+plain+plain_repo//:flag=1\n").unwrap();
        assert_eq!(
            impact(root, &["e/plain.bzl"], &[]),
            [global("e/plain.bzl", "module extension input")]
        );
    }

    fn global(path: &str, reason: &str) -> (String, BzlImpact) {
        (
            path.to_owned(),
            BzlImpact::Global(format!("{reason} {path}")),
        )
    }

    fn graph_over(workspace: &Path) -> LoadGraph<'_> {
        LoadGraph {
            workspace,
            names: Vec::new(),
            loads: BTreeMap::new(),
            external: BTreeMap::new(),
            parsed: Parsed::default(),
        }
    }

    fn impact(root: &Path, changed: &[&str], aspects: &[&str]) -> Vec<(String, BzlImpact)> {
        let changed: Vec<String> = changed.iter().map(ToString::to_string).collect();
        let aspects: Vec<String> = aspects.iter().map(ToString::to_string).collect();
        bzl_impact(root, &changed, &aspects)
            .expect("load graph")
            .into_iter()
            .collect()
    }

    fn input_paths(root: &Path) -> (Vec<String>, bool) {
        let inputs = module_inputs(root).expect("module inputs");
        let mut paths: Vec<String> = inputs.files.into_iter().map(|file| file.path).collect();
        paths.sort();
        (paths, inputs.complete)
    }

    #[test]
    fn label_path_reads_every_label_form() {
        let names = vec!["self".to_owned()];
        let path = |label| label_path(label, "pkg", &names);
        let at = |file: &str, package: &str| Some((file.to_owned(), package.to_owned()));
        assert_eq!(path("//p:n.bzl"), at("p/n.bzl", "p"));
        assert_eq!(path("//p"), at("p/p", "p"));
        assert_eq!(path("//:n.bzl"), at("n.bzl", ""));
        assert_eq!(path(":n.bzl"), at("pkg/n.bzl", "pkg"));
        assert_eq!(path("n.bzl"), at("pkg/n.bzl", "pkg"));
        assert_eq!(path("@//p:n.bzl"), at("p/n.bzl", "p"));
        assert_eq!(path("@self//p:n.bzl"), at("p/n.bzl", "p"));
        assert_eq!(path("@@self//p:n.bzl"), at("p/n.bzl", "p"));
        assert_eq!(path("@self"), at("self", ""));
        for other in [
            "@r//p:n.bzl",
            "@@r+//p:n.bzl",
            "@r",
            "//p:",
            "@r:n",
            ":",
            "",
            "//p:../n",
        ] {
            assert_eq!(path(other), None, "{other}");
        }
    }

    #[test]
    fn load_graph_selects_direct_and_transitive_loaders() {
        let scratch = dx_test_scratch::scratch("dx-load-transitive-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(root, "tools/BUILD.bazel", "").unwrap();
        write(root, "tools/a.bzl", "load(\":b.bzl\", \"b\")\n").unwrap();
        write(root, "tools/b.bzl", "B = 1\n").unwrap();
        write(root, "app/BUILD.bazel", "load(\"//tools:a.bzl\", \"a\")\n").unwrap();
        write(root, "lib/BUILD", "load(\"//tools:b.bzl\", \"b\")\n").unwrap();
        write(root, "BUILD.bazel", "load(\"//tools:a.bzl\", \"a\")\n").unwrap();
        assert_eq!(
            impact(root, &["tools/a.bzl", "tools/b.bzl"], &[]),
            [
                packages("tools/a.bzl", &["//:all", "//app:all"]),
                packages("tools/b.bzl", &["//:all", "//app:all", "//lib:all"]),
            ]
        );
    }

    #[test]
    fn load_graph_selects_loaders_of_scl_files() {
        let scratch = dx_test_scratch::scratch("dx-load-scl-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(root, "tools/BUILD.bazel", "").unwrap();
        write(root, "tools/a.bzl", "load(\":x.scl\", \"x\")\n").unwrap();
        write(root, "tools/x.scl", "X = 1\n").unwrap();
        write(root, "app/BUILD.bazel", "load(\"//tools:a.bzl\", \"a\")\n").unwrap();
        write(root, "lib/BUILD", "load(\"//tools:x.scl\", \"x\")\n").unwrap();
        assert_eq!(
            impact(root, &["tools/x.scl"], &[]),
            [packages("tools/x.scl", &["//app:all", "//lib:all"])]
        );
    }

    #[test]
    fn main_labels_name_this_module() {
        let names = vec!["self".to_owned()];
        for main in ["//p:n", ":n", "@//p:n", "@self//p", "@@self//p:n", "@self"] {
            assert!(is_main_label(main, &names), "{main}");
        }
        for other in ["@r//p:n", "@@r+//p:n", "@r", "n", "@self//p:"] {
            assert!(!is_main_label(other, &names), "{other}");
        }
    }

    #[test]
    fn module_inputs_are_incomplete_for_computed_values_or_missing_module() {
        let scratch = dx_test_scratch::scratch("dx-module-inputs-computed-").unwrap();
        let root = scratch.path();
        assert_eq!(input_paths(root), (Vec::new(), false));
        let split = format!(
            "npm.npm_translate_lock(pnpm_lock = \"//:\" + \"{}\")",
            lock_of("npm").expect("hub")
        );
        for tag in [
            "npm.npm_translate_lock(pnpm_lock = LOCK)",
            split.as_str(),
            "npm.npm_translate_lock(**KW)",
        ] {
            write(
                root,
                "MODULE.bazel",
                &format!(
                    "module(name = \"demo\")\nnpm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n{tag}\n"
                ),
            ).unwrap();
            assert_eq!(input_paths(root), (Vec::new(), false), "{tag}");
        }
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\nbazel_dep(name = \"x\", version = VERSION)\nother.tag(lock = \"//:x.lock\")\n",
        ).unwrap();
        assert_eq!(input_paths(root), (Vec::new(), true));
    }

    #[test]
    fn module_inputs_collect_tag_repo_rule_override_and_include_labels() {
        let scratch = dx_test_scratch::scratch("dx-module-inputs-").unwrap();
        let root = scratch.path();
        let npm_lock = lock_of("npm").expect("hub");
        let npm_manifest = manifest_of("npm").expect("hub");
        let go_manifest = manifest_of("go").expect("hub");
        write(
            root,
            "MODULE.bazel",
            &[
                "module(name = \"demo\")\n",
                "bazel_dep(name = \"rules_go\", version = \"0.50.0\")\n",
                "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n",
                &format!("npm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//:{npm_lock}\", data = [\"@demo//web:{npm_manifest}\", \"@other//:x.json\"], dev = True)\n"),
                "pip = use_extension(\"@rules_python//python/extensions:pip.bzl\", \"pip\")\n",
                "pip.parse(hub_name = \"pypi\", python_version = \"3.11\", requirements_by_platform = {\"//py:r.txt\": \"linux_*\"})\n",
                "archive = use_repo_rule(\"@bazel_tools//tools/build_defs/repo:http.bzl\", \"http_archive\")\n",
                "archive(name = \"zlib\", build_file = \"@@//third_party:zlib.BUILD\", urls = [\"https://example.com/z.tgz\"])\n",
                "archive_override(module_name = \"rules_go\", patches = [\"@//patches:go.patch\"])\n",
                "register_toolchains(\"//toolchains:all\")\n",
                "use_repo(npm, \"npm\")\n",
                "include(\"//deps:go.MODULE.bazel\")\n",
            ]
            .concat(),
        ).unwrap();
        write(
            root,
            "deps/go.MODULE.bazel",
            &format!(
                "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \":{go_manifest}\")\n"
            ),
        ).unwrap();
        let mut expected = vec![
            "deps/go.MODULE.bazel".to_owned(),
            format!("deps/{go_manifest}"),
            "patches/go.patch".to_owned(),
            npm_lock.to_owned(),
            "py/r.txt".to_owned(),
            "third_party/zlib.BUILD".to_owned(),
            format!("web/{npm_manifest}"),
        ];
        expected.sort();
        assert_eq!(input_paths(root), (expected, true));
        let inputs = module_inputs(root).expect("module inputs");
        let lock = inputs
            .files
            .iter()
            .find(|file| file.path == npm_lock)
            .expect("pnpm lock");
        assert_eq!(
            lock,
            &ModuleInput {
                path: npm_lock.to_owned(),
                extension: Some((
                    "@aspect_rules_js//npm:extensions.bzl".to_owned(),
                    "npm".to_owned()
                )),
                tag: "npm_translate_lock".to_owned(),
                hub: Some("npm".to_owned()),
            }
        );
        let requirements = inputs
            .files
            .iter()
            .find(|file| file.path == "py/r.txt")
            .expect("requirements");
        assert_eq!(requirements.hub.as_deref(), Some("pypi"));
        let build_file = inputs
            .files
            .iter()
            .find(|file| file.path == "third_party/zlib.BUILD")
            .expect("build file");
        assert_eq!(build_file.tag, "archive");
    }

    #[test]
    fn module_inputs_fail_on_parse_errors_and_missing_includes() {
        let scratch = dx_test_scratch::scratch("dx-module-inputs-error-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \n").unwrap();
        let error = module_inputs(root).expect_err("parse error");
        assert!(error.message().starts_with("MODULE.bazel: "), "{error}");
        write(
            root,
            "MODULE.bazel",
            "include(\"//deps:gone.MODULE.bazel\")\n",
        )
        .unwrap();
        let missing = module_inputs(root).expect_err("missing include");
        assert_eq!(
            missing.message(),
            "deps/gone.MODULE.bazel is included but missing"
        );
        assert_eq!(missing.kind(), ErrorKind::Failure);
    }

    fn packages(path: &str, packages: &[&str]) -> (String, BzlImpact) {
        (
            path.to_owned(),
            BzlImpact::Packages(packages.iter().map(ToString::to_string).collect()),
        )
    }

    #[test]
    fn pattern_builds_reads_every_pattern_form() {
        let names = vec!["self".to_owned()];
        let builds: Vec<(String, String)> = ["", "a", "a/b", "c"]
            .iter()
            .map(|package| (format!("{package}/BUILD"), (*package).to_owned()))
            .collect();
        let found = |pattern| pattern_builds(pattern, "a", &names, &builds);
        let rel = |packages: &[&str]| -> Vec<String> {
            packages
                .iter()
                .map(|item| format!("{item}/BUILD"))
                .collect()
        };
        assert_eq!(found("//..."), rel(&["", "a", "a/b", "c"]));
        assert_eq!(found("//a/..."), rel(&["a", "a/b"]));
        assert_eq!(found("//a/...:all"), rel(&["a", "a/b"]));
        assert_eq!(found("//c:all"), rel(&["c"]));
        assert_eq!(found("//c"), rel(&["c"]));
        assert_eq!(found("@self//c:x"), rel(&["c"]));
        assert_eq!(found("@@self//c:x"), rel(&["c"]));
        assert_eq!(found(":x"), rel(&["a"]));
        assert_eq!(found("b:x"), rel(&["a/b"]));
        for none in ["@r//...", "@@r+//c:x", "-//c:x", "//c:", "//../c:x"] {
            assert_eq!(found(none), Vec::<String>::new(), "{none}");
        }
    }

    #[test]
    fn relative_loads_in_a_bzl_resolve_against_its_label_package() {
        let scratch = dx_test_scratch::scratch("dx-load-relative-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(root, "tools/BUILD.bazel", "").unwrap();
        write(root, "tools/sub/a.bzl", "load(\":helper.bzl\", \"h\")\n").unwrap();
        write(root, "tools/helper.bzl", "H = 1\n").unwrap();
        write(root, "tools/sub/helper.bzl", "H = 2\n").unwrap();
        write(
            root,
            "app/BUILD.bazel",
            "load(\"//tools:sub/a.bzl\", \"a\")\n",
        )
        .unwrap();
        assert_eq!(
            impact(root, &["tools/helper.bzl", "tools/sub/helper.bzl"], &[]),
            [
                packages("tools/helper.bzl", &["//app:all"]),
                packages("tools/sub/helper.bzl", &[]),
            ]
        );
    }

    fn repo_effects(root: &Path, repos: &[&str], aspects: &[&str]) -> Vec<(String, BzlImpact)> {
        let repos: Vec<String> = repos.iter().map(ToString::to_string).collect();
        let aspects: Vec<String> = aspects.iter().map(ToString::to_string).collect();
        repo_impact(root, &repos, &aspects)
            .expect("load graph")
            .into_iter()
            .collect()
    }

    fn repo_global(repo: &str, reason: &str) -> (String, BzlImpact) {
        (
            repo.to_owned(),
            BzlImpact::Global(format!("{reason} @{repo}")),
        )
    }

    #[test]
    fn repo_impact_selects_direct_and_transitive_loaders() {
        let scratch = dx_test_scratch::scratch("dx-repo-loaders-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(root, "a/BUILD.bazel", "load(\"@leaf//:defs.bzl\", \"x\")\n").unwrap();
        write(root, "b/BUILD.bazel", "load(\"//lib:wrap.bzl\", \"w\")\n").unwrap();
        write(
            root,
            "lib/wrap.bzl",
            "load(\"@@leaf+//:defs.bzl\", \"x\")\n",
        )
        .unwrap();
        write(
            root,
            "c/BUILD.bazel",
            "load(\"@leaf_extra//:defs.bzl\", \"x\")\n",
        )
        .unwrap();
        write(
            root,
            "d/BUILD.bazel",
            "load(\"@@leaf+_x+y//:defs.bzl\", \"x\")\n",
        )
        .unwrap();
        assert_eq!(
            repo_effects(root, &["leaf", "leaf+", "unused"], &[]),
            [
                packages("leaf", &["//a:all"]),
                packages("leaf+", &["//b:all", "//d:all"]),
                packages("unused", &[]),
            ]
        );
    }

    #[test]
    fn repo_impact_widens_for_extension_toolchain_and_bazelrc_and_aspects_for_aspects() {
        let scratch = dx_test_scratch::scratch("dx-repo-global-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\nx = use_extension(\"//tools:ext.bzl\", \"x\")\nregister_toolchains(\"//tc:all\")\n",
        ).unwrap();
        write(root, "tools/ext.bzl", "load(\"@ext//:defs.bzl\", \"e\")\n").unwrap();
        write(root, "tc/BUILD.bazel", "load(\"@tc//:defs.bzl\", \"t\")\n").unwrap();
        write(root, "asp/aspect.bzl", "load(\"@asp//:defs.bzl\", \"a\")\n").unwrap();
        write(
            root,
            "rc/aspect.bzl",
            "load(\"@rc_tool//:defs.bzl\", \"r\")\n",
        )
        .unwrap();
        write(
            root,
            ".bazelrc",
            "build --platforms=@plat//:p\nbuild:ci --@flag//:f=1\nbuild --aspects=//rc:aspect.bzl%r\n",
        )
        .unwrap();
        assert_eq!(
            repo_effects(
                root,
                &["asp", "ext", "flag", "own", "plat", "rc_tool", "tc"],
                &["//asp:aspect.bzl%a", "@own//:a.bzl%a"]
            ),
            [
                (
                    "asp".to_owned(),
                    aspect("aspect loads @asp", &["//asp:aspect.bzl%a"], &[], &[])
                ),
                (
                    "ext".to_owned(),
                    BzlImpact::Extensions {
                        names: BTreeSet::from(["x".to_owned()]),
                        packages: BTreeSet::new(),
                    }
                ),
                repo_global("flag", "bazelrc names"),
                (
                    "own".to_owned(),
                    aspect("aspect loads @own", &["@own//:a.bzl%a"], &[], &[])
                ),
                repo_global("plat", "bazelrc names"),
                repo_global("rc_tool", "bazelrc aspect loads"),
                repo_global("tc", "toolchain input loads"),
            ]
        );
    }

    #[test]
    fn repo_matches_only_plus_separated_names() {
        assert!(repo_matches("foo+bar", "foo+"));
        assert!(!repo_matches("foo~bar", "foo~"));
    }

    #[test]
    fn aspect_input_match_keeps_the_extension_repo_fallback() {
        let scratch = dx_test_scratch::scratch("dx-ext-aspect-both-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\ntrim = use_extension(\"//e:trim.bzl\", \"trim\")\nuse_repo(trim, \"trim.tool\")\n",
        )
        .unwrap();
        write(
            root,
            "e/trim.bzl",
            "load(\"//e:shared.bzl\", \"S\")\ntrim = module_extension(implementation = S)\n",
        )
        .unwrap();
        write(root, "e/shared.bzl", "S = 1\n").unwrap();
        write(
            root,
            "q/lint.bzl",
            "lint = aspect(attrs = {\"_tool\": attr.label(default = \"@trim.tool//tool:files\")})\n",
        )
        .unwrap();
        write(
            root,
            "q/docs.bzl",
            "load(\"//e:shared.bzl\", \"S\")\ndocs = aspect(attrs = {})\n",
        )
        .unwrap();
        write(root, "q/other.bzl", "other = aspect(attrs = {})\n").unwrap();
        let aspects = ["//q:docs.bzl%docs", "//q:lint.bzl%lint"];
        let every = [
            "//q:docs.bzl%docs",
            "//q:lint.bzl%lint",
            "//q:other.bzl%other",
        ];
        assert_eq!(
            impact(root, &["e/shared.bzl"], &every),
            [(
                "e/shared.bzl".to_owned(),
                aspect(
                    "aspect input e/shared.bzl; aspects use repos of module extension trim",
                    &aspects,
                    &["trim"],
                    &[]
                )
            )],
            "the lint aspect must stay widened when a docs-only match also exists"
        );
    }

    #[test]
    fn computed_prefixes_keep_only_the_literal_leading_part() {
        let prefixes = |text| computed_prefixes(text).into_iter().collect::<Vec<_>>();
        for text in [
            "x = \"@trim.tool//tool:files\"\ny = Label(\"@r//x\")\n",
            "x = \"//q:own\" % ()\nif a.startswith(\"@\"):\n",
            "args.use_param_file(\"@%s\", use_always = True)\n",
            "x = \"@r//x:%s\" % n\n",
        ] {
            assert_eq!(prefixes(text), Vec::<String>::new(), "{text}");
        }
        assert_eq!(prefixes("X = \"//a:b\"\nLabel(X)\n"), Vec::<String>::new());
        assert_eq!(prefixes("\"@dx_go__{platform}//:t\""), ["dx_go__"]);
        assert_eq!(prefixes("\"@dx_x_%s//:t\" % p"), ["dx_x_"]);
        for text in [
            "Label(\"@%s//x\" % name)",
            "\"@\" + name + \"//x\"",
            "\"@{x}//x\".format(x = name)",
            "Label(target)",
            "X = \"//a:b\"\nX = other\nLabel(X)",
            "X = \"//a:b\"\nX += \"c\"\nLabel(X)",
            "Label(X + y)",
            "'@' + name",
        ] {
            assert_eq!(prefixes(text), [""], "{text}");
        }
    }

    #[test]
    fn computed_matching_is_conservative_about_canonical_names() {
        let imports: BTreeSet<String> = ["dx_go_linux".to_owned()].into();
        let matches = |prefix: &str| computed_matches(&[prefix.to_owned()].into(), &imports);
        assert!(matches("dx_go_"));
        assert!(matches(""));
        assert!(matches("+dx_go+"));
        assert!(matches("dx~go"));
        assert!(!matches("dx_py_"));
    }

    fn prefix_workspace(root: &Path, aspect_text: &str) {
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\n\
go = use_extension(\"//e:go.bzl\", \"go\")\nuse_repo(go, \"dx_go_linux\", \"dx_go_mac\")\n\
gold = use_extension(\"//e:gold.bzl\", \"gold\")\nuse_repo(gold, \"dx_go_old\")\n\
py = use_extension(\"//e:py.bzl\", \"py\")\nuse_repo(py, \"dx_py_linux\")\n",
        )
        .unwrap();
        for name in ["go", "gold", "py"] {
            write(root, &format!("e/{name}.bzl"), "X = 1\n").unwrap();
        }
        write(root, "q/aspect.bzl", aspect_text).unwrap();
    }

    fn widened_by(root: &Path, name: &str) -> bool {
        let changed = format!("e/{name}.bzl");
        let widened = aspect(
            &format!("aspects use repos of module extension {name}"),
            &["//q:aspect.bzl%lint"],
            &[name],
            &[],
        );
        impact(root, &[&changed], &["//q:aspect.bzl%lint"])
            .iter()
            .any(|entry| entry.1 == widened)
    }

    #[test]
    fn computed_labels_select_extensions_by_literal_prefix() {
        let cases: [(&str, &str, &[&str]); 3] = [
            ("one", "Label(\"@dx_py_%s//:t\" % p)", &["py"]),
            ("two", "Label(\"@dx_go_{}//:t\".format(p))", &["go", "gold"]),
            (
                "empty",
                "Label(\"@\" + p + \"//:t\")",
                &["go", "gold", "py"],
            ),
        ];
        for (case, label, widened) in cases {
            let scratch = dx_test_scratch::scratch("dx-ext-prefix-").unwrap();
            let root = scratch.path();
            prefix_workspace(
                root,
                &format!("def t(p):\n    return {label}\nlint = aspect(attrs = {{}})\n"),
            );
            for name in ["go", "gold", "py"] {
                assert_eq!(
                    widened_by(root, name),
                    widened.contains(&name),
                    "{case} {name}"
                );
            }
        }
    }

    #[test]
    fn a_closure_loading_our_repos_widens_but_a_third_party_one_does_not() {
        for (load, widens) in [
            ("@rules_dx//q:helper.bzl", true),
            ("@dx_py_linux//:helper.bzl", true),
            ("@@+nobody+repo//q:helper.bzl", true),
            ("@@~nobody~repo//q:helper.bzl", true),
            ("@third_party//q:helper.bzl", false),
        ] {
            let scratch = dx_test_scratch::scratch("dx-ext-prefix-load-").unwrap();
            let root = scratch.path();
            prefix_workspace(
                root,
                &format!("load(\"{load}\", \"t\")\nlint = aspect(attrs = {{}})\n"),
            );
            for name in ["go", "gold", "py"] {
                assert_eq!(widened_by(root, name), widens, "{load} {name}");
            }
        }
    }

    #[test]
    fn computed_prefixes_of_bazelrc_aspects_make_matching_extensions_global() {
        let scratch = dx_test_scratch::scratch("dx-ext-prefix-bazelrc-").unwrap();
        let root = scratch.path();
        prefix_workspace(
            root,
            "def t(p):\n    return Label(\"@dx_py_%s//:t\" % p)\nlint = aspect(attrs = {})\n",
        );
        write(root, ".bazelrc", "build --aspects=//q:aspect.bzl%lint\n").unwrap();
        assert_eq!(
            impact(root, &["e/py.bzl"], &[]),
            [global("e/py.bzl", "module extension input")]
        );
        assert_eq!(
            impact(root, &["e/go.bzl"], &[]),
            [extension("e/go.bzl", &["go"], &[])]
        );
    }

    #[test]
    fn bazelrc_aspects_loading_our_repos_make_every_extension_global() {
        let scratch = dx_test_scratch::scratch("dx-ext-bazelrc-ours-").unwrap();
        let root = scratch.path();
        prefix_workspace(
            root,
            "load(\"@rules_dx//q:helper.bzl\", \"t\")\nlint = aspect(attrs = {})\n",
        );
        write(root, ".bazelrc", "build --aspects=//q:aspect.bzl%lint\n").unwrap();
        for name in ["go", "gold", "py"] {
            let changed = format!("e/{name}.bzl");
            assert_eq!(
                impact(root, &[&changed], &[]),
                [global(&changed, "module extension input")]
            );
        }
        write(
            root,
            "q/aspect.bzl",
            "load(\"@third_party//q:helper.bzl\", \"t\")\nlint = aspect(attrs = {})\n",
        )
        .unwrap();
        assert_eq!(
            impact(root, &["e/go.bzl"], &[]),
            [extension("e/go.bzl", &["go"], &[])]
        );
    }

    #[test]
    fn comments_and_unterminated_single_quotes_hide_no_literals() {
        assert_eq!(string_literals("# \"@dx_%s\"\nx = 1\n"), Vec::<&str>::new());
        assert_eq!(computed_prefixes("# \"@dx_%s\"\nx = 1\n"), BTreeSet::new());
        assert_eq!(
            string_literals("x = 'abc\ny = \"@dx_%s//:t\"\nz = 'q'\n"),
            ["@dx_%s//:t", "q"]
        );
    }

    #[test]
    fn a_name_rebound_below_the_top_level_is_not_a_literal() {
        let constant = "X = \"//a:b\"\n";
        for (tail, literal) in [
            ("ok = X == \"y\"\nLabel(X)\n", true),
            ("Label(X)\n[X] = g()", false),
            (
                "def f():\r\n    a, X, \\\r\n        b = g()\r\n    return Label(X)\r\n",
                false,
            ),
            (
                "def _impl(ctx):\n    args = ctx.actions.args()\n    fs = [args.use_param_file(\"@%s\"), lambda a,\n          X, b: Label(X)]\n",
                false,
            ),
            (
                "def _impl(ctx):\n    ctx.actions.args().use_param_file(\"@%s\")\n    return Label(X)\n",
                true,
            ),
            ("fs = [f(a))), lambda a,\n      X, b: Label(X)]\n", false),
            ("ys = [Label(X) for (a,\n      X) in xs]\n", false),
            (
                "def f(xs):\n    for (a,\n         X) in xs:\n        Label(X)\n",
                false,
            ),
            (
                "def f(xs):\n    for a, \\\n         X, b in xs:\n        Label(X)\n",
                false,
            ),
            ("g = f(lambda a,\n      X, b: Label(X))\n", false),
            ("g = lambda a, \\\n    X, b: Label(X)\n", false),
            (
                "def f():\n    a, X, \\\n        b = g()\n    return Label(X)\n",
                false,
            ),
            (
                "def f(c):\n    if c: a, X, \\\n  b = g()\n    return Label(X)\n",
                false,
            ),
            ("def f():\n    X, \\\n  = g()\n    return Label(X)\n", false),
            ("def f(d):\n    d[X] += 1\n    return Label(X)\n", false),
            ("Label(X); y = 1\n", true),
            ("if (X): y = 1\nLabel(X)\n", true),
            ("def f(X):\n    return Label(X)\n", false),
            ("g = lambda X, a: Label(X)\n", false),
            ("for X, a in xs:\n    pass\nLabel(X)\n", false),
            ("def f():\n    a, X = g()\n    return Label(X)\n", false),
            ("def f():\n    [X] = g()\n    return Label(X)\n", false),
            ("def f(c):\n    if c: X = g()\n    return Label(X)\n", false),
            ("def f(): X = g(); return Label(X)\n", false),
            ("def f(a = \")\", X = None):\n    return Label(X)\n", false),
            ("g = lambda a = {\"k\": 1}, X = None: Label(X)\n", false),
            ("def f():\n    X += 1\n    return Label(X)\n", false),
            ("load(\"//a:b.bzl\", X = \"Y\")\nLabel(X)\n", false),
            ("Label(X)\n", true),
            (
                "r = rule(\n    attrs = {\n        \"t\": attr.label(\n            default = Label(X),\n        ),\n    },\n)\n",
                true,
            ),
            ("def f(a, X = None, *rest):\n    return Label(X)\n", false),
            (
                "def f(\n    a,\n    X = None,\n):\n    return Label(X)\n",
                false,
            ),
            ("def f(a = struct(), X = None): return Label(X)\n", false),
            ("g = lambda X: Label(X)\n", false),
            ("for X in xs:\n    Label(X)\n", false),
            ("ys = [Label(X) for X in xs]\n", false),
            ("def f():\n    X = y\n    return Label(X)\n", false),
        ] {
            let expected: &[&str] = if literal { &[] } else { &[""] };
            assert_eq!(
                computed_prefixes(&format!("{constant}{tail}"))
                    .into_iter()
                    .collect::<Vec<_>>(),
                expected,
                "{tail}"
            );
        }
    }

    #[test]
    fn string_literals_skip_quotes_inside_other_literals_and_comments() {
        let source =
            "Q = '\"'\nR = \"\\\"\"  # a \" stray\nS = \"\"\"x\"y\"\"\"\nT = \"@dx_%s//:t\"\n";
        assert_eq!(
            string_literals(source),
            ["\"", "\\\"", "x\"y", "@dx_%s//:t"]
        );
        assert_eq!(
            computed_prefixes(&format!("{source}Label(n)"))
                .into_iter()
                .collect::<Vec<_>>(),
            ["", "dx_"]
        );
    }

    #[test]
    fn aspects_without_a_local_closure_follow_every_extension_widening() {
        let scratch = dx_test_scratch::scratch("dx-ext-aspect-open-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\n\
trim = use_extension(\"//e:trim.bzl\", \"trim\")\nuse_repo(trim, \"trim.tool\")\n",
        )
        .unwrap();
        write(root, "e/trim.bzl", "X = 1\n").unwrap();
        write(
            root,
            "q/aspect.bzl",
            "lint = aspect(attrs = {\"_tool\": attr.label(default = \"@trim.tool//tool:files\")})\n",
        )
        .unwrap();
        let aspects = ["@vendor//q:remote.bzl%remote", "//q:aspect.bzl%lint"];
        assert_eq!(
            impact(root, &["e/trim.bzl"], &aspects),
            [(
                "e/trim.bzl".to_owned(),
                aspect(
                    "aspects use repos of module extension trim",
                    &["//q:aspect.bzl%lint", "@vendor//q:remote.bzl%remote"],
                    &["trim"],
                    &[]
                )
            )]
        );
    }

    #[test]
    fn repos_named_by_aspect_attributes_widen_only_aspects() {
        let scratch = dx_test_scratch::scratch("dx-ext-aspect-attr-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\n\
trim = use_extension(\"//e:trim.bzl\", \"trim\")\nuse_repo(trim, \"trim.tool\")\n\
plain = use_extension(\"//e:plain.bzl\", \"plain\")\nuse_repo(plain, \"plain_repo\")\n",
        )
        .unwrap();
        write(root, "e/trim.bzl", "X = 1\n").unwrap();
        write(root, "e/plain.bzl", "X = 1\n").unwrap();
        write(
            root,
            "q/aspect.bzl",
            "lint = aspect(attrs = {\"_tool\": attr.label(default = \"@trim.tool//tool:files\"), \"_own\": attr.label(default = \"//q:own\")})\n",
        )
        .unwrap();
        let aspects = ["//q:aspect.bzl%lint"];
        assert_eq!(
            impact(root, &["e/trim.bzl", "e/plain.bzl"], &aspects),
            [
                extension("e/plain.bzl", &["plain"], &[]),
                (
                    "e/trim.bzl".to_owned(),
                    aspect(
                        "aspects use repos of module extension trim",
                        &["//q:aspect.bzl%lint"],
                        &["trim"],
                        &[]
                    )
                ),
            ]
        );
        assert_eq!(
            repo_effects(root, &["trim.tool", "plain_repo"], &aspects),
            [
                (
                    "plain_repo".to_owned(),
                    BzlImpact::Packages(BTreeSet::new())
                ),
                (
                    "trim.tool".to_owned(),
                    aspect(
                        "aspect attribute names @trim.tool",
                        &["//q:aspect.bzl%lint"],
                        &[],
                        &[]
                    )
                ),
            ]
        );
        write(root, ".bazelrc", "build --aspects=//q:aspect.bzl%lint\n").unwrap();
        assert_eq!(
            impact(root, &["e/trim.bzl"], &[]),
            [global("e/trim.bzl", "module extension input")]
        );
        assert_eq!(
            repo_effects(root, &["trim.tool"], &[]),
            [repo_global("trim.tool", "bazelrc aspect attribute names")]
        );
    }

    #[test]
    fn repos_passed_to_other_calls_reach_everything() {
        let scratch = dx_test_scratch::scratch("dx-ext-passed-repo-").unwrap();
        let root = scratch.path();
        let module = "module(name = \"demo\")\n\
http_file = use_repo_rule(\"@bazel_tools//tools/build_defs/repo:http.bzl\", \"http_file\")\n\
http_file(name = \"protoc_bin\", urls = [\"a\"])\n\
http_file(name = \"injected\", urls = [\"b\"])\n\
http_file(name = \"plain_repo\", urls = [\"c\"])\n\
crate = use_extension(\"//e:crate.bzl\", \"crate\")\n\
crate.annotation(build_script_data = [\"@protoc_bin//file\"])\n\
VIA_VAR = '@via_var//file'\n\
crate.annotation(build_script_data = [VIA_VAR])\n\
other = use_extension(\"//e:other.bzl\", \"other\")\n\
inject_repo(other, \"injected\")\n\
override_repo(other, tool = \"overridden\")\n";
        write(root, "MODULE.bazel", module).unwrap();
        write(root, "e/crate.bzl", "TOOL = \"@bzl_named//:tool\"\n").unwrap();
        write(root, "e/other.bzl", "X = 1\n").unwrap();
        assert_eq!(
            repo_effects(
                root,
                &[
                    "bzl_named",
                    "injected",
                    "overridden",
                    "plain_repo",
                    "protoc_bin",
                    "via_var"
                ],
                &[]
            ),
            [
                repo_global("bzl_named", "module extension or toolchain input names"),
                repo_global("injected", "MODULE.bazel call names"),
                repo_global("overridden", "MODULE.bazel call names"),
                (
                    "plain_repo".to_owned(),
                    BzlImpact::Packages(BTreeSet::new())
                ),
                repo_global("protoc_bin", "MODULE.bazel call names"),
                repo_global("via_var", "MODULE.bazel call names"),
            ]
        );
        write(
            root,
            "MODULE.bazel",
            &module.replace(
                "inject_repo(other, \"injected\")",
                "inject_repo(other, *names)",
            ),
        )
        .unwrap();
        assert_eq!(
            repo_effects(root, &["plain_repo"], &[]),
            [repo_global("plain_repo", "MODULE.bazel call names")]
        );
        assert_eq!(
            impact(root, &["e/crate.bzl"], &[]),
            [global("e/crate.bzl", "module extension input")]
        );
    }

    #[test]
    fn toolchain_extension_files_count_for_the_repos_they_feed() {
        let scratch = dx_test_scratch::scratch("dx-ext-repos-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\ntc = use_extension(\"//tools:api.bzl\", \"tc\")\ntc.lock(name = \"gems\", lock = \"//:gems.json\")\nuse_repo(tc, \"tc_toolchains\", \"gems\", \"launcher\", \"other\")\nregister_toolchains(\"@tc_toolchains//:all\")\n",
        )
        .unwrap();
        write(
            root,
            "tools/tc.bzl",
            "load(\"//lib:warn.bzl\", \"warn\")\nload(\"//lib:rules.bzl\", \"gem_repo\", \"hub\", \"plain\")\nload(\"//lib:names.bzl\", \"HUB\")\nload(\"//lib:tools.bzl\", \"TOOLS\")\nload(\"//lib:other.bzl\", \"OTHER\")\n\ndef _gems(mctx, tag):\n    gem_repo(name = tag.name, text = mctx.read(tag.lock))\n\ndef _impl(mctx):\n    warn(mctx.modules)\n    for mod in mctx.modules:\n        for tag in mod.tags.lock:\n            _gems(mctx, tag)\n    hub(name = HUB, build = \"alias(name = \\\"x\\\", actual = \\\"@other//:x\\\")\")\n    plain(name = \"launcher\", tools = TOOLS)\n    plain(name = \"other\", tools = OTHER)\n    return mctx.extension_metadata(reproducible = True)\n\ntc = module_extension(implementation = _impl, tag_classes = {\"lock\": tag_class(attrs = {})})\n",
        )
        .unwrap();
        write(
            root,
            "tools/api.bzl",
            "load(\":tc.bzl\", _tc = \"tc\")\n\ntc = _tc\n",
        )
        .unwrap();
        write(
            root,
            "lib/warn.bzl",
            "load(\"//lib:texts.bzl\", \"TEXT\")\n\ndef warn(modules):\n    for mod in modules:\n        print(TEXT.format(mod.name))\n",
        )
        .unwrap();
        write(root, "lib/texts.bzl", "TEXT = \"{}\"\n").unwrap();
        write(
            root,
            "lib/rules.bzl",
            "load(\"//lib:gemfile.bzl\", \"GEMFILE\")\n\ndef _gem_impl(rctx):\n    rctx.file(GEMFILE, rctx.attr.text)\n\ndef _impl(rctx):\n    rctx.file(\"BUILD.bazel\", \"\")\n\ngem_repo = repository_rule(implementation = _gem_impl)\nhub = repository_rule(implementation = _impl)\nplain = repository_rule(implementation = _impl)\n",
        )
        .unwrap();
        write(root, "lib/gemfile.bzl", "GEMFILE = \"Gemfile\"\n").unwrap();
        write(root, "lib/names.bzl", "HUB = \"tc_toolchains\"\n").unwrap();
        write(root, "lib/tools.bzl", "TOOLS = {}\n").unwrap();
        write(root, "lib/other.bzl", "OTHER = {}\n").unwrap();
        let input = "module extension input";
        assert_eq!(
            impact(
                root,
                &[
                    "lib/gemfile.bzl",
                    "lib/names.bzl",
                    "lib/other.bzl",
                    "lib/rules.bzl",
                    "lib/texts.bzl",
                    "lib/tools.bzl",
                    "lib/warn.bzl",
                    "tools/api.bzl",
                    "tools/tc.bzl",
                ],
                &[]
            ),
            [
                extension("lib/gemfile.bzl", &["tc"], &[]),
                global("lib/names.bzl", input),
                global("lib/other.bzl", input),
                global("lib/rules.bzl", input),
                packages("lib/texts.bzl", &[]),
                extension("lib/tools.bzl", &["tc"], &[]),
                packages("lib/warn.bzl", &[]),
                global("tools/api.bzl", input),
                global("tools/tc.bzl", input),
            ]
        );
    }

    #[test]
    fn toolchain_implementation_bzl_widens() {
        let scratch = dx_test_scratch::scratch("dx-load-toolchain-impl-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\nregister_toolchains(\"//tc:all\")\n",
        )
        .unwrap();
        write(
            root,
            "tc/BUILD.bazel",
            "toolchain(\n    name = \"a\",\n    toolchain = \"@hub//:a\",\n    toolchain_type = \"//m:type\",\n)\ntoolchain(\n    name = \"b\",\n    toolchain = \"//impl:b\",\n)\n",
        ).unwrap();
        write(root, "impl/BUILD.bazel", "load(\"//impl:b.bzl\", \"b\")\n").unwrap();
        write(root, "impl/b.bzl", "B = 1\n").unwrap();
        write(
            root,
            "m/repos.bzl",
            "HUB = \"hub\"\nTEXT = str(Label(\":tool.bzl\"))\n",
        )
        .unwrap();
        write(root, "m/tool.bzl", "T = 1\n").unwrap();
        write(
            root,
            "m/BUILD.bazel",
            "load(\":repos.bzl\", \"HUB\")\nload(\":tool.bzl\", \"T\")\n",
        )
        .unwrap();
        write(root, "m/other.bzl", "O = 1\n").unwrap();
        write(
            root,
            "m/user/BUILD.bazel",
            "load(\"//m:other.bzl\", \"O\")\n",
        )
        .unwrap();
        assert_eq!(
            impact(root, &["impl/b.bzl", "m/tool.bzl", "m/other.bzl"], &[]),
            [
                global("impl/b.bzl", "toolchain input"),
                packages("m/other.bzl", &["//m/user:all"]),
                global("m/tool.bzl", "toolchain input"),
            ]
        );
    }

    #[test]
    fn bazel_dep_toolchain_repo_named_by_data_is_not_a_toolchain_input() {
        let scratch = dx_test_scratch::scratch("dx-load-toolchain-dep-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\nbazel_dep(name = \"protobuf\", version = \"1\")\nbazel_dep(name = \"other_dep\", version = \"1\", repo_name = \"renamed\")\nbazel_dep(name = \"none_dep\", version = \"1\", repo_name = None)\nbazel_dep(name = \"computed_dep\", version = \"1\", repo_name = COMPUTED)\nregister_toolchains(\"//tc:all\")\n",
        )
        .unwrap();
        write(
            root,
            "tc/BUILD.bazel",
            "toolchain(\n    name = \"p\",\n    toolchain = \"@protobuf//:p\",\n)\ntoolchain(\n    name = \"r\",\n    toolchain = \"@renamed//:r\",\n)\ntoolchain(\n    name = \"h\",\n    toolchain = \"@hub//:h\",\n)\ntoolchain(\n    name = \"n\",\n    toolchain = \"@none_dep//:n\",\n)\ntoolchain(\n    name = \"c\",\n    toolchain = \"@computed_dep//:c\",\n)\ntoolchain(\n    name = \"m\",\n    toolchain = \"@other_dep//:m\",\n)\n",
        )
        .unwrap();
        write(
            root,
            "data/members.bzl",
            "MEMBERS = {\n    \"protobuf\": {\"bzl\": \"@demo//q:aspect.bzl\"},\n    \"renamed\": {\"bzl\": \"//q:other.bzl\"},\n}\n",
        )
        .unwrap();
        write(
            root,
            "data/BUILD.bazel",
            "load(\":members.bzl\", \"MEMBERS\")\n",
        )
        .unwrap();
        write(root, "q/aspect.bzl", "A = 1\n").unwrap();
        write(root, "q/other.bzl", "O = 1\n").unwrap();
        for (dir, repo) in [("n", "none_dep"), ("c", "computed_dep"), ("o", "other_dep")] {
            write(
                root,
                &format!("{dir}/repos.bzl"),
                &format!("HUB = \"{repo}\"\nTEXT = str(Label(\":tool.bzl\"))\n"),
            )
            .unwrap();
            write(root, &format!("{dir}/tool.bzl"), "T = 1\n").unwrap();
            write(
                root,
                &format!("{dir}/BUILD.bazel"),
                "load(\":repos.bzl\", \"HUB\")\n",
            )
            .unwrap();
        }
        write(
            root,
            "q/user/BUILD.bazel",
            "load(\"//q:aspect.bzl\", \"A\")\nload(\"//q:other.bzl\", \"O\")\n",
        )
        .unwrap();
        write(
            root,
            "m/repos.bzl",
            "HUB = \"hub\"\nTEXT = str(Label(\":tool.bzl\"))\n",
        )
        .unwrap();
        write(root, "m/tool.bzl", "T = 1\n").unwrap();
        write(root, "m/BUILD.bazel", "load(\":repos.bzl\", \"HUB\")\n").unwrap();
        assert_eq!(
            impact(
                root,
                &[
                    "c/tool.bzl",
                    "m/tool.bzl",
                    "n/tool.bzl",
                    "o/tool.bzl",
                    "q/aspect.bzl",
                    "q/other.bzl",
                ],
                &[]
            ),
            [
                global("c/tool.bzl", "toolchain input"),
                global("m/tool.bzl", "toolchain input"),
                global("n/tool.bzl", "toolchain input"),
                global("o/tool.bzl", "toolchain input"),
                packages("q/aspect.bzl", &["//q/user:all"]),
                packages("q/other.bzl", &["//q/user:all"]),
            ]
        );
    }

    #[test]
    fn toolchain_packages_from_module_widen() {
        let scratch = dx_test_scratch::scratch("dx-load-toolchains-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\nregister_toolchains(\n    \"//tc:all\",\n    dev_dependency = True,\n)\nregister_execution_platforms(\":plat\")\n",
        ).unwrap();
        write(root, "tc/BUILD.bazel", "load(\"//rules:tc.bzl\", \"t\")\n").unwrap();
        write(root, "rules/tc.bzl", "load(\":helper.bzl\", \"h\")\n").unwrap();
        write(root, "rules/helper.bzl", "H = 1\n").unwrap();
        write(root, "BUILD.bazel", "load(\"//rules:plat.bzl\", \"p\")\n").unwrap();
        write(root, "rules/plat.bzl", "P = 1\n").unwrap();
        write(
            root,
            "app/BUILD.bazel",
            "load(\"//rules:app.bzl\", \"a\")\n",
        )
        .unwrap();
        write(root, "rules/app.bzl", "A = 1\n").unwrap();
        assert_eq!(
            impact(
                root,
                &[
                    "rules/app.bzl",
                    "rules/helper.bzl",
                    "rules/plat.bzl",
                    "rules/tc.bzl"
                ],
                &[]
            ),
            [
                packages("rules/app.bzl", &["//app:all"]),
                global("rules/helper.bzl", "toolchain input"),
                global("rules/plat.bzl", "toolchain input"),
                global("rules/tc.bzl", "toolchain input"),
            ]
        );
    }

    #[test]
    fn toolchain_patterns_from_includes_and_recursive_patterns() {
        let scratch = dx_test_scratch::scratch("dx-load-toolchain-include-").unwrap();
        let root = scratch.path();
        write(
            root,
            "MODULE.bazel",
            "module(name = \"demo\")\ninclude(\"//deps:tc.MODULE.bazel\")\n",
        )
        .unwrap();
        write(
            root,
            "deps/tc.MODULE.bazel",
            "register_toolchains(\"//tcs/...\", \"@other//:all\", \"-//tcs/skip:all\")\n",
        )
        .unwrap();
        write(root, ".bazelignore", "tcs/ignored\n").unwrap();
        write(root, "tcs/a/BUILD.bazel", "load(\"//lib:a.bzl\", \"a\")\n").unwrap();
        write(root, "tcs/a/b/BUILD", "load(\"//lib:b.bzl\", \"b\")\n").unwrap();
        write(
            root,
            "tcs/ignored/BUILD.bazel",
            "load(\"//lib:ignored.bzl\", \"i\")\n",
        )
        .unwrap();
        write(root, "tcsx/BUILD.bazel", "load(\"//lib:x.bzl\", \"x\")\n").unwrap();
        write(root, "lib/a.bzl", "A = 1\n").unwrap();
        write(root, "lib/b.bzl", "B = 1\n").unwrap();
        write(root, "lib/ignored.bzl", "I = 1\n").unwrap();
        write(root, "lib/x.bzl", "X = 1\n").unwrap();
        assert_eq!(
            impact(
                root,
                &["lib/a.bzl", "lib/b.bzl", "lib/ignored.bzl", "lib/x.bzl"],
                &[]
            ),
            [
                global("lib/a.bzl", "toolchain input"),
                global("lib/b.bzl", "toolchain input"),
                packages("lib/ignored.bzl", &[]),
                packages("lib/x.bzl", &["//tcsx:all"]),
            ]
        );
    }

    #[test]
    fn toolchains_from_bazelrc_widen() {
        let scratch = dx_test_scratch::scratch("dx-load-toolchain-rc-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(
            root,
            ".bazelrc",
            "import %workspace%/tools/preset.bazelrc\n",
        )
        .unwrap();
        write(
            root,
            "tools/preset.bazelrc",
            "common:windows --extra_execution_platforms=//plat:win,@platforms//host\nbuild --extra_toolchains //tc:x\nbuild --host_platform=//host # host\n",
        ).unwrap();
        write(
            root,
            "plat/BUILD.bazel",
            "load(\"//lib:plat.bzl\", \"p\")\n",
        )
        .unwrap();
        write(root, "tc/BUILD.bazel", "load(\"//lib:tc.bzl\", \"t\")\n").unwrap();
        write(
            root,
            "host/BUILD.bazel",
            "load(\"//lib:host.bzl\", \"h\")\n",
        )
        .unwrap();
        write(root, "app/BUILD.bazel", "load(\"//lib:app.bzl\", \"a\")\n").unwrap();
        write(root, "lib/plat.bzl", "P = 1\n").unwrap();
        write(root, "lib/tc.bzl", "T = 1\n").unwrap();
        write(root, "lib/host.bzl", "H = 1\n").unwrap();
        write(root, "lib/app.bzl", "A = 1\n").unwrap();
        assert_eq!(
            impact(
                root,
                &["lib/app.bzl", "lib/host.bzl", "lib/plat.bzl", "lib/tc.bzl"],
                &[]
            ),
            [
                packages("lib/app.bzl", &["//app:all"]),
                global("lib/host.bzl", "toolchain input"),
                global("lib/plat.bzl", "toolchain input"),
                global("lib/tc.bzl", "toolchain input"),
            ]
        );
    }

    #[test]
    fn walk_skips_ignored_dirs_and_symlinks() {
        let scratch = dx_test_scratch::scratch("dx-load-skip-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(root, ".bazelignore", "# comment\n./node_modules/\n").unwrap();
        write(root, "defs.bzl", "D = 1\n").unwrap();
        write(
            root,
            "node_modules/x/BUILD.bazel",
            "load(\"//:defs.bzl\", \"d\")\n",
        )
        .unwrap();
        write(root, "real/BUILD.bazel", "load(\"//:defs.bzl\", \"d\")\n").unwrap();
        write(root, "nested/MODULE.bazel", "module(name = \"nested\")\n").unwrap();
        write(
            root,
            "nested/BUILD.bazel",
            "load(\"@demo//:defs.bzl\", \"d\")\n",
        )
        .unwrap();
        #[cfg(unix)]
        symlink(root.join("real"), root.join("bazel-out")).expect("symlink");
        assert_eq!(
            impact(root, &["defs.bzl"], &[]),
            [packages("defs.bzl", &["//nested:all", "//real:all"])]
        );
    }
}
