use super::MODULE_BAZEL;
use super::types::{DependencySetsError, Registry, ResolvedSet, ResolvedTarget, Selection};
use super::validation::validate_package;
use alloc::collections::{BTreeMap, BTreeSet};

#[must_use]
#[inline]
pub fn select<'src>(
    registry: &'src Registry,
    full: &BTreeSet<&'src str>,
    mut packages: BTreeMap<&'src str, Vec<String>>,
) -> Vec<ResolvedTarget> {
    let mut resolved = Vec::new();
    for set in &registry.sets {
        let request = if full.contains(set.name.as_str()) {
            Some(Selection::Full)
        } else {
            packages.remove(set.name.as_str()).map(|mut names| {
                names.sort();
                names.dedup();
                Selection::Packages(names)
            })
        };
        if let Some(selection) = request {
            resolved.push(ResolvedTarget {
                request: selection,
                set: ResolvedSet::of(set),
            });
        }
    }
    resolved
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Selectors<'registry> {
    pub packages: BTreeMap<&'registry str, Vec<String>>,
    pub scopes: Vec<String>,
    pub sets: BTreeSet<&'registry str>,
}

#[inline]
pub fn split_selectors<'src>(
    registry: &'src Registry,
    selectors: &[String],
) -> Result<Selectors<'src>, DependencySetsError> {
    let mut split = Selectors::default();
    for raw in selectors {
        if let Some((name, package)) = package_selector(registry, raw)? {
            split.packages.entry(name).or_default().push(package);
            continue;
        }
        if let Some(set) = registry.find(raw) {
            split.sets.extend([set.name.as_str()]);
            continue;
        }
        let path = declared_file_path(raw);
        if path.as_deref() == Some(MODULE_BAZEL) {
            split.sets.extend(registry.names());
            continue;
        }
        let owners = path.map_or_else(Vec::new, |file| sets_with_file(registry, &file));
        if owners.is_empty() {
            split.scopes.push(bazel_scope(raw));
        }
        split.sets.extend(owners);
    }
    Ok(split)
}

fn bazel_scope(text: &str) -> String {
    if text.starts_with("//") || text.starts_with('@') {
        return text.to_owned();
    }
    let path = workspace_path(text);
    if path == "..." {
        return "//...".to_owned();
    }
    path.strip_suffix("/...").unwrap_or(&path).to_owned()
}

fn workspace_path(text: &str) -> String {
    if text.is_empty() || text.starts_with(['/', '\\']) {
        return text.to_owned();
    }
    let parts: Vec<&str> = text
        .split(['/', '\\'])
        .filter(|part| !matches!(*part, "" | "."))
        .collect();
    if parts.is_empty() {
        ".".to_owned()
    } else {
        parts.join("/")
    }
}

fn package_selector<'src>(
    registry: &'src Registry,
    text: &str,
) -> Result<Option<(&'src str, String)>, DependencySetsError> {
    let Some((head, tail)) = text.split_once(':') else {
        return Ok(None);
    };
    let Some(set) = registry.find(head) else {
        return Ok(None);
    };
    let checked = if tail.is_empty() {
        Err("package identity is empty")
    } else {
        validate_package(set.ecosystem, tail)
    };
    checked.map_err(|reason| DependencySetsError::InvalidPackage {
        package: tail.to_owned(),
        reason,
        set: set.name.clone(),
    })?;
    Ok(Some((&set.name, tail.to_owned())))
}

#[must_use]
#[inline]
pub fn selects_file(selector: &str, file: &str) -> bool {
    declared_file_path(selector).as_deref() == Some(file)
}

#[must_use]
#[inline]
pub fn selects_workspace(selector: &str) -> bool {
    bazel_scope(selector) == "//..." || selects_file(selector, MODULE_BAZEL)
}

fn declared_file_path(target: &str) -> Option<String> {
    if target.ends_with("...") {
        return None;
    }
    if let Some(rest) = target.strip_prefix("//") {
        let (package, name) = rest.split_once(':')?;
        if name.is_empty() {
            return None;
        }
        return Some(if package.is_empty() {
            name.to_owned()
        } else {
            format!("{package}/{name}")
        });
    }
    (!target.is_empty() && !target.contains(':')).then(|| workspace_path(target))
}

fn sets_with_file<'src>(registry: &'src Registry, path: &str) -> Vec<&'src str> {
    let mut owners: Vec<&str> = registry
        .sets
        .iter()
        .filter(|set| {
            set.manifests
                .iter()
                .chain(&set.locks)
                .any(|file| file == path)
        })
        .map(|set| set.name.as_str())
        .collect();
    owners.sort_unstable();
    owners
}
