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
    Ok(resolved)
}

fn parse_selector<'src>(
    registry: &'src Registry,
    text: &str,
) -> Result<ParsedSelector<'src>, DependencySetsError> {
    let names = registry.name_list();
    if text.contains(':') {
        if let Some((head, tail)) = text.split_once(':')
            && let Some(set) = registry.find(head)
        {
            if tail.is_empty() {
                return Err(DependencySetsError::InvalidPackage {
                    package: tail.to_owned(),
                    reason: "package identity is empty",
                    set: set.name.clone(),
                });
            }
            if let Err(reason) = validate_package(set.ecosystem, tail) {
                return Err(DependencySetsError::InvalidPackage {
                    package: tail.to_owned(),
                    reason,
                    set: set.name.clone(),
                });
            }
            return Ok(ParsedSelector::Package(&set.name, tail.to_owned()));
        }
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
    let mut path = target;
    while let Some(rest) = path.strip_prefix("./") {
        path = rest;
    }
    (!path.is_empty() && !path.contains(':')).then(|| path.to_owned())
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
        let mut owners: Vec<&str> = registry
            .sets
            .iter()
            .filter(|set| {
                set.manifests
                    .iter()
                    .chain(&set.locks)
                    .any(|file| *file == path)
            })
            .map(|set| set.name.as_str())
            .collect();
        if !owners.is_empty() {
            owners.sort_unstable();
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
