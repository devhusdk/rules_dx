use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use core::cell::RefCell;
use dx_error::DxError;
use dx_module_bazel::flow::{self, Binding, Function};
use dx_module_bazel::{Globals, load_labels};
use dx_path::label::repo_of;
use std::path::Path;

use super::labels::{is_starlark_file, label_path, main_repo};
use super::module_roots::main_repo_names;
use super::prefixes::computed_prefixes;
use super::source::read;
use super::tokens::string_literals;

pub(super) type Memo<K, V> = RefCell<BTreeMap<K, V>>;

#[derive(Default)]
pub(super) struct Parsed {
    pub(super) bindings: Memo<String, Rc<BTreeMap<String, Binding>>>,
    pub(super) closures: Memo<(String, String, String), BTreeSet<String>>,
    pub(super) functions: Memo<(String, String), Option<Rc<Function>>>,
    pub(super) globals: Memo<String, Option<Rc<Globals>>>,
    pub(super) literals: Memo<String, Rc<BTreeSet<String>>>,
    pub(super) named: Memo<String, Rc<BTreeSet<String>>>,
    pub(super) prefixes: Memo<String, Rc<BTreeSet<String>>>,
    pub(super) texts: Memo<String, Option<Rc<str>>>,
}

pub(super) struct LoadGraph<'a> {
    pub(super) external: BTreeMap<String, BTreeSet<String>>,
    pub(super) loads: BTreeMap<String, Vec<String>>,
    pub(super) names: Vec<String>,
    pub(super) parsed: Parsed,
    pub(super) workspace: &'a Path,
}

impl LoadGraph<'_> {
    /// Records the loads of `start_rel` and of every file it reaches; only .bzl and .scl texts stay in the text memo.
    pub(super) fn add(&mut self, start_rel: &str, start_package: &str) -> Result<(), DxError> {
        let mut pending: Vec<(String, String)> =
            vec![(start_rel.to_owned(), start_package.to_owned())];
        while let Some((rel, package)) = pending.pop() {
            if self.loads.contains_key(&rel) {
                continue;
            }
            let parsed = if is_starlark_file(&rel) {
                self.text_of(&rel)?.map(|source| load_labels(&source))
            } else {
                read(self.workspace, &rel)?.map(|source| load_labels(&source))
            };
            let Some(parsed) = parsed else {
                let _inserted = self.loads.insert(rel, Vec::new());
                continue;
            };
            let labels = parsed.map_err(|error| DxError::failure(format!("{rel}: {error}")))?;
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

    pub(super) fn bindings_of(&self, rel: &str) -> Result<Rc<BTreeMap<String, Binding>>, DxError> {
        if let Some(cached) = self.parsed.bindings.borrow().get(rel) {
            return Ok(Rc::clone(cached));
        }
        let parsed = Rc::new(match self.text_of(rel)? {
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

    pub(super) fn closure(&self, roots: &[String]) -> BTreeSet<String> {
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

    pub(super) fn function_of(
        &self,
        rel: &str,
        name: &str,
    ) -> Result<Option<Rc<Function>>, DxError> {
        let key = (rel.to_owned(), name.to_owned());
        if let Some(cached) = self.parsed.functions.borrow().get(&key) {
            return Ok(cached.clone());
        }
        let source = self
            .text_of(rel)?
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

    pub(super) fn globals_of(&self, rel: &str) -> Result<Option<Rc<Globals>>, DxError> {
        if let Some(cached) = self.parsed.globals.borrow().get(rel) {
            return Ok(cached.clone());
        }
        let parsed = match self.text_of(rel)? {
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

    pub(super) fn literals_in(&self, rel: &str) -> Result<Rc<BTreeSet<String>>, DxError> {
        if let Some(cached) = self.parsed.literals.borrow().get(rel) {
            return Ok(Rc::clone(cached));
        }
        let found = Rc::new(match self.text_of(rel)? {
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

    pub(super) fn named_in(&self, rel: &str) -> Result<Rc<BTreeSet<String>>, DxError> {
        if let Some(cached) = self.parsed.named.borrow().get(rel) {
            return Ok(Rc::clone(cached));
        }
        let repos = Rc::new(
            self.text_of(rel)?.map_or_else(BTreeSet::new, |text| {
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

    pub(super) fn prefixes_in(&self, rel: &str) -> Result<Rc<BTreeSet<String>>, DxError> {
        if let Some(cached) = self.parsed.prefixes.borrow().get(rel) {
            return Ok(Rc::clone(cached));
        }
        let prefixes = Rc::new(
            self.text_of(rel)?
                .map_or_else(BTreeSet::new, |text| computed_prefixes(&text)),
        );
        drop(
            self.parsed
                .prefixes
                .borrow_mut()
                .insert(rel.to_owned(), Rc::clone(&prefixes)),
        );
        Ok(prefixes)
    }

    pub(super) fn text_of(&self, rel: &str) -> Result<Option<Rc<str>>, DxError> {
        if let Some(cached) = self.parsed.texts.borrow().get(rel) {
            return Ok(cached.clone());
        }
        let text: Option<Rc<str>> = read(self.workspace, rel)?.map(Rc::from);
        drop(
            self.parsed
                .texts
                .borrow_mut()
                .insert(rel.to_owned(), text.clone()),
        );
        Ok(text)
    }

    pub(super) fn symbol_closure(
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

pub(super) fn loaders_of(graph: &LoadGraph<'_>) -> BTreeMap<String, Vec<String>> {
    let mut loaders: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (rel, targets) in &graph.loads {
        for target in targets {
            loaders.entry(target.clone()).or_default().push(rel.clone());
        }
    }
    loaders
}

/// Roots whose load closure contains a changed file.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn roots_loading(
    workspace: &Path,
    roots: &[String],
    changed: &[String],
) -> Result<BTreeSet<String>, DxError> {
    let mut graph = LoadGraph {
        external: BTreeMap::new(),
        loads: BTreeMap::new(),
        names: main_repo_names(workspace)?,
        parsed: Parsed::default(),
        workspace,
    };
    let mut found = BTreeSet::new();
    for rel in roots {
        let package = rel.rsplit_once('/').map_or("", |(package, _)| package);
        graph.add(rel, package)?;
        let closure = graph.closure(core::slice::from_ref(rel));
        if changed.iter().any(|path| closure.contains(path)) {
            let _inserted = found.insert(rel.clone());
        }
    }
    Ok(found)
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
        names: main_repo_names(workspace)?,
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
