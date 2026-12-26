use super::MODULE_BAZEL;
use super::types::{DependencySetsError, Registry, ResolvedSet, ResolvedTarget, Selection};
use super::validation::validate_package;
use alloc::collections::{BTreeMap, BTreeSet};

enum ParsedSelector<'src> {
    Package(&'src str, String),
    Scope(Vec<&'src str>),
    Set(&'src str),
}

#[inline]
pub fn resolve(
    registry: &Registry,
    selectors: &[String],
) -> Result<Vec<ResolvedTarget>, DependencySetsError> {
    if selectors.is_empty() {
        return Ok(registry
            .sets
            .iter()
            .map(|set| ResolvedTarget {
                request: Selection::Full,
                set: ResolvedSet::of(set),
            })
            .collect());
    }
    let mut full: BTreeSet<&str> = BTreeSet::new();
    let mut packages: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for raw in selectors {
        match parse_selector(registry, raw)? {
            ParsedSelector::Set(name) => {
                let _inserted_5 = full.insert(name);
            }
            ParsedSelector::Package(name, package) => {
                packages.entry(name).or_default().push(package);
            }
            ParsedSelector::Scope(owners) => {
                for name in owners {
                    let _inserted_4 = full.insert(name);
                }
            }
        }
    }
    Ok(select(registry, &full, packages))
}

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

fn parse_selector<'src>(
    registry: &'src Registry,
    text: &str,
) -> Result<ParsedSelector<'src>, DependencySetsError> {
    let names = registry.name_list();
    if let Some((name, package)) = package_selector(registry, text)? {
        return Ok(ParsedSelector::Package(name, package));
    }
    if text.contains(':') {
        if text.starts_with("//") || text.starts_with('@') {
            return scope_selector(registry, text, &names);
        }
        return Err(DependencySetsError::UnknownSelector {
            names,
            selector: text.to_owned(),
        });
    }
    if let Some(set) = registry.find(text) {
        return Ok(ParsedSelector::Set(&set.name));
    }
    if is_scope_shape(text) {
        return scope_selector(registry, text, &names);
    }
    Err(DependencySetsError::UnknownSelector {
        names,
        selector: text.to_owned(),
    })
}

fn is_scope_shape(text: &str) -> bool {
    text == "..."
        || text == "//..."
        || text.starts_with("//")
        || text.starts_with("./")
        || text.starts_with('/')
        || text.contains('/')
        || text.ends_with("/...")
}

fn scope_selector<'src>(
    registry: &'src Registry,
    text: &str,
    names: &str,
) -> Result<ParsedSelector<'src>, DependencySetsError> {
    let owners = owning_sets(registry, text);
    if owners.is_empty() {
        return Err(DependencySetsError::NoOwningSet {
            names: names.to_owned(),
            scope: text.to_owned(),
        });
    }
    Ok(ParsedSelector::Scope(owners))
}

fn normalize_scope(text: &str) -> (String, bool) {
    if text == "..." || text == "//..." {
        return (String::new(), true);
    }
    let (mut path, recursive) = text.strip_suffix("/...").map_or_else(
        || (text.to_owned(), false),
        |prefix| (prefix.to_owned(), true),
    );
    let label = path.starts_with("//") || path.starts_with('@');
    if let Some(rest) = path.strip_prefix("//") {
        path = rest.to_owned();
    }
    while let Some(rest) = path.strip_prefix("./") {
        path = rest.to_owned();
    }
    while path.ends_with('/') && path.len() > 1 {
        let _output_4 = path.pop();
    }
    if label && let Some((before, _)) = path.split_once(':') {
        path = before.to_owned();
    }
    (path, recursive)
}

fn scope_covers(scope: &str, package: &str) -> bool {
    match package.strip_prefix(scope) {
        Some("") => true,
        Some(rest) => rest.starts_with('/'),
        None => false,
    }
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

#[must_use]
#[inline]
pub fn owning_sets<'src>(registry: &'src Registry, target: &str) -> Vec<&'src str> {
    if target.starts_with('@') {
        return Vec::new();
    }
    if !target.contains("MODULE.bazel")
        && let Some(path) = declared_file_path(target)
    {
        let owners = sets_with_file(registry, &path);
        if !owners.is_empty() {
            return owners;
        }
    }
    let (mut package, recursive) = normalize_scope(target);
    if package == "." {
        package.clear();
    }
    if package.is_empty() {
        if recursive || target.contains("MODULE.bazel") {
            return registry.sets.iter().map(|set| set.name.as_str()).collect();
        }
        return registry
            .sets
            .iter()
            .filter(|set| set.scopes.iter().any(|scope| scope == "."))
            .map(|set| set.name.as_str())
            .collect();
    }
    let mut owners: BTreeSet<&str> = BTreeSet::new();
    for set in &registry.sets {
        for scope in &set.scopes {
            if scope_covers(scope, &package) {
                let _inserted_3 = owners.insert(set.name.as_str());
                break;
            }
        }
    }
    if recursive {
        for set in &registry.sets {
            for scope in &set.scopes {
                if scope_covers(&package, scope) {
                    let _inserted_2 = owners.insert(set.name.as_str());
                    break;
                }
            }
        }
    }
    let mut ordered: Vec<&str> = registry
        .sets
        .iter()
        .map(|set| set.name.as_str())
        .filter(|name| owners.contains(name))
        .collect();
    ordered.sort_unstable();
    ordered
}
