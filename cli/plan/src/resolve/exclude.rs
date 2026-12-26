use dx_adopt::SourceTree;
use dx_path::pattern::pattern_covers;

use super::checks::CHECK_TAG;
use super::{ResolveError, ResolvedScope, quote_set, rule_graph::is_pattern};
use core::mem;

#[inline]
pub fn load(tree: &SourceTree) -> Result<Vec<String>, ResolveError> {
    dx_adopt::excluded_scopes(tree).map_err(ResolveError::Config)
}

#[must_use]
#[inline]
pub fn covered(exclude: &[String], label: &str) -> bool {
    exclude.iter().any(|pattern| pattern_covers(pattern, label))
}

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

#[inline]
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

pub(super) fn with_tag(tag: &str, universe: &str) -> String {
    format!(r#"attr(tags, "[\[ ]{tag}[,\]]", {universe})"#)
}

pub(crate) fn without_checks(universe: &str) -> String {
    format!("{universe} except {}", with_tag(CHECK_TAG, universe))
}

#[must_use]
#[inline]
pub fn tagged_query(
    resolved: &ResolvedScope,
    tag: &str,
    select: impl Fn(&str) -> String,
) -> String {
    let tagged = with_tag(tag, &select(&query_set(resolved)));
    let (Some(wildcards), named_set) = query_wildcards_and_named(resolved) else {
        return tagged;
    };
    let mut manual = with_tag("manual", &select(&wildcards));
    if let Some(named) = named_set {
        manual = format!("({manual} except {})", select(&named));
    }
    format!("{tagged} except {manual}")
}

#[must_use]
#[inline]
pub fn test_support_query(resolved: &ResolvedScope) -> Option<String> {
    let (wildcards, named) = query_wildcards_and_named(resolved);
    let support = format!(
        "let s = {} in ((attr(testonly, 1, $s) except tests($s)) except kind(\"^test_suite rule$\", $s) except {})",
        wildcards?,
        with_tag(CHECK_TAG, "$s")
    );
    Some(match named {
        Some(set) => format!("({support} except {set})"),
        None => support,
    })
}

#[cfg(test)]
#[path = "exclude_tests.rs"]
mod tests;
