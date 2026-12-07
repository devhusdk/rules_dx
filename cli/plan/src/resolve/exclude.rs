use std::path::Path;

use dx_config::conventions::pattern_covers;

use super::{ResolveError, ResolvedScope, quote_set, rule_graph::is_pattern};
use core::mem;

/// Load.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load(workspace: &Path) -> Result<Vec<String>, ResolveError> {
    match dx_config::load(workspace) {
        Ok(config) => Ok(config
            .map(|loaded| loaded.scope.exclude)
            .unwrap_or_default()),
        Err(problem) => Err(ResolveError::Config {
            message: problem.to_string(),
        }),
    }
}

/// Covered.
#[must_use]
#[inline]
pub fn covered(exclude: &[String], label: &str) -> bool {
    exclude.iter().any(|pattern| pattern_covers(pattern, label))
}

/// Within.
#[must_use]
#[inline]
pub fn within(labels: &[String], scope: &[String]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for label in labels {
        let narrowed: Vec<&String> = if covered(scope, label) {
            vec![label]
        } else {
            scope
                .iter()
                .filter(|entry| pattern_covers(label, entry))
                .collect()
        };
        for entry in narrowed {
            if !kept.contains(entry) {
                kept.push(entry.clone());
            }
        }
    }
    kept
}

/// Apply.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn apply(
    mut resolved: ResolvedScope,
    exclude: &[String],
    explicit: &[String],
) -> Result<ResolvedScope, ResolveError> {
    if exclude.is_empty() {
        return Ok(resolved);
    }
    let mut targets = Vec::new();
    for target in mem::take(&mut resolved.targets) {
        if !covered(exclude, &target) {
            targets.push(target);
            continue;
        }
        if explicit.contains(&target) {
            resolved.kept.push(target.clone());
            targets.push(target);
        }
    }
    if targets.is_empty() {
        let scopes = if explicit.is_empty() {
            vec!["//...".to_owned()]
        } else {
            explicit.to_vec()
        };
        return Err(ResolveError::AllExcluded { scopes });
    }
    resolved.excluded = exclude
        .iter()
        .filter(|pattern| {
            targets
                .iter()
                .any(|target| !resolved.kept.contains(target) && pattern_covers(target, pattern))
        })
        .cloned()
        .collect();
    if let dx_process::Scope::Labels(ref mut labels)
    | dx_process::Scope::ResolvedOwners(ref mut labels) = resolved.scope
    {
        labels.clone_from(&targets);
    }
    resolved.targets = targets;
    Ok(resolved)
}

/// Bazel labels.
#[must_use]
#[inline]
pub fn bazel_labels(resolved: &ResolvedScope) -> Vec<String> {
    let mut labels: Vec<String> = resolved
        .targets
        .iter()
        .filter(|target| !resolved.kept.contains(target))
        .cloned()
        .collect();
    labels.extend(
        resolved
            .excluded
            .iter()
            .map(|pattern| format!("-{pattern}")),
    );
    labels.extend(resolved.kept.iter().cloned());
    labels
}

/// Query set.
#[must_use]
#[inline]
pub fn query_set(resolved: &ResolvedScope) -> String {
    let plain: Vec<String> = resolved
        .targets
        .iter()
        .filter(|target| !resolved.kept.contains(target))
        .cloned()
        .collect();
    let mut expression = format!("set({})", quote_set(&plain));
    if !resolved.excluded.is_empty() {
        expression = format!(
            "({expression} except set({}))",
            quote_set(&resolved.excluded)
        );
    }
    if !resolved.kept.is_empty() {
        expression = format!("({expression} + set({}))", quote_set(&resolved.kept));
    }
    expression
}

/// Query sets for the wildcard targets (minus exclusions) and for the named labels.
#[must_use]
#[inline]
pub fn query_wildcards_and_named(resolved: &ResolvedScope) -> (Option<String>, Option<String>) {
    let (patterns, labels): (Vec<String>, Vec<String>) = resolved
        .targets
        .iter()
        .filter(|target| !resolved.kept.contains(target))
        .cloned()
        .partition(|target| is_pattern(target));
    let wildcards = (!patterns.is_empty()).then(|| {
        let set = format!("set({})", quote_set(&patterns));
        if resolved.excluded.is_empty() {
            set
        } else {
            format!("({set} except set({}))", quote_set(&resolved.excluded))
        }
    });
    let named: Vec<String> = labels
        .into_iter()
        .chain(resolved.kept.iter().cloned())
        .collect();
    let named_set = (!named.is_empty()).then(|| format!("set({})", quote_set(&named)));
    (wildcards, named_set)
}

/// Test support query.
#[must_use]
#[inline]
pub fn test_support_query(resolved: &ResolvedScope) -> Option<String> {
    let (patterns, labels): (Vec<String>, Vec<String>) = resolved
        .targets
        .iter()
        .filter(|target| !resolved.kept.contains(target))
        .cloned()
        .partition(|target| is_pattern(target));
    if patterns.is_empty() {
        return None;
    }
    let mut scope = format!("set({})", quote_set(&patterns));
    if !resolved.excluded.is_empty() {
        scope = format!("({scope} except set({}))", quote_set(&resolved.excluded));
    }
    let mut expression = format!(
        "let s = {scope} in ((attr(testonly, 1, $s) except tests($s)) except kind(\"^test_suite rule$\", $s))"
    );
    let named: Vec<String> = labels
        .into_iter()
        .chain(resolved.kept.iter().cloned())
        .collect();
    if !named.is_empty() {
        expression = format!("({expression} except set({}))", quote_set(&named));
    }
    Some(expression)
}

#[cfg(test)]
#[path = "exclude_tests.rs"]
mod tests;
