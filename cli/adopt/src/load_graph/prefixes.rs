use alloc::collections::BTreeSet;
use dx_error::DxError;

use super::extensions::extension_repo;
use super::graph::LoadGraph;
use super::module_roots::ExtensionRoot;
use super::shadow::is_shadowed;
use super::tokens::string_literals;

pub(super) fn computed_prefixes(text: &str) -> BTreeSet<String> {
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

pub(super) fn literal_constant(source: &str, tail: &str) -> bool {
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

pub(super) fn computed_matches(prefixes: &BTreeSet<String>, imports: &BTreeSet<String>) -> bool {
    prefixes.iter().any(|prefix| {
        prefix.is_empty()
            || prefix.contains(['+', '~'])
            || imports
                .iter()
                .any(|import| import.starts_with(prefix.as_str()))
    })
}

pub(super) fn computed_repo_prefixes(
    graph: &LoadGraph<'_>,
    rels: &BTreeSet<String>,
) -> Result<BTreeSet<String>, DxError> {
    let mut prefixes = BTreeSet::new();
    for rel in rels {
        prefixes.extend(graph.prefixes_in(rel)?.iter().cloned());
    }
    Ok(prefixes)
}

pub(super) fn named_repos(
    graph: &LoadGraph<'_>,
    rels: &BTreeSet<String>,
) -> Result<BTreeSet<String>, DxError> {
    let mut repos = BTreeSet::new();
    for rel in rels {
        repos.extend(graph.named_in(rel)?.iter().cloned());
    }
    Ok(repos)
}

pub(super) fn loads_ours(
    graph: &LoadGraph<'_>,
    inputs: &BTreeSet<String>,
    roots: &[ExtensionRoot],
) -> bool {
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
