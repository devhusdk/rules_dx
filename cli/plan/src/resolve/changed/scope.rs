use std::path::Path;

use alloc::collections::BTreeMap;

use super::baseline::Baseline;
use super::types::{AspectWidening, Extensions, Fallback, SHOWN_REPOS, WidenedScope};
use super::workspace_inputs::file_name_of;
use crate::resolve::{ResolveError, RuleGraph};
use dx_path::bazel_package::is_package_dir;
use dx_path::label::Label;

pub(super) fn rdeps_scope(repos: &[String]) -> String {
    if repos.len() > SHOWN_REPOS {
        format!("rdeps(//..., {} repos)", repos.len())
    } else {
        format!("rdeps(//..., {})", repos.join(", "))
    }
}

pub(super) fn is_build_input(path: &str) -> bool {
    let name = file_name_of(path);
    matches!(name, "BUILD" | "BUILD.bazel")
}

pub(super) fn is_starlark_module(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("bzl") || ext.eq_ignore_ascii_case("scl"))
}

pub(super) fn package_all(label: &str) -> String {
    match Label::parse(label) {
        Some(parsed) if !parsed.relative => format!("{}//{}:all", parsed.repo, parsed.package),
        _ => "//...".to_owned(),
    }
}

pub(super) fn unowned(graph: &RuleGraph, fallback: &Fallback) -> Option<(String, String)> {
    match *fallback {
        Fallback::Keep => None,
        Fallback::Package {
            ref scope,
            ref reason,
        } => graph
            .selects_any_rule(scope)
            .then(|| (scope.clone(), reason.clone())),
    }
}

pub(super) fn enclosing_package_all(workspace: &Path, dir: &str) -> Option<String> {
    let mut parent = dir;
    while let Some((above, _)) = parent.rsplit_once('/') {
        parent = above;
        if is_package_dir(&workspace.join(parent)) {
            return Some(format!("//{parent}:all"));
        }
    }
    (!dir.is_empty() && is_package_dir(workspace)).then(|| "//:all".to_owned())
}

pub(super) fn new_package_scopes(
    path: &str,
    workspace: &Path,
    base: Option<&Baseline>,
) -> Vec<String> {
    let Some((dir, _)) = path.rsplit_once('/') else {
        return vec!["//:all".to_owned()];
    };
    let prefix = format!("{dir}/");
    let existed =
        base.is_some_and(|base| base.table.iter().any(|(file, _)| file.starts_with(&prefix)));
    let own = if existed {
        format!("//{dir}:all")
    } else {
        format!("//{dir}/...")
    };
    let mut scopes = vec![own];
    scopes.extend(enclosing_package_all(workspace, dir));
    scopes
}

pub(super) fn adds_package(change: &dx_adopt::GitChange, path: &str) -> bool {
    change.path == path
        && matches!(
            change.kind,
            dx_adopt::ChangeKind::Added
                | dx_adopt::ChangeKind::Copied
                | dx_adopt::ChangeKind::Renamed
        )
}

pub(super) fn valid_change_path(path: &str) -> Result<(), ResolveError> {
    if path.is_empty() {
        return Err(ResolveError::EmptyScope);
    }
    if dx_path::is_absolute(path) || path.split('/').any(|part| part == "..") {
        return Err(ResolveError::OutsideWorkspace {
            scope: path.to_owned(),
        });
    }
    if path.chars().any(char::is_control) {
        return Err(ResolveError::UnsupportedName {
            scope: path.to_owned(),
        });
    }
    Ok(())
}

pub(super) fn push_widened(widened: &mut Vec<WidenedScope>, scope: String, reason: String) {
    if !widened
        .iter()
        .any(|existing| existing.scope == scope && existing.reason == reason)
    {
        widened.push(WidenedScope {
            scope,
            reason,
            repos: Vec::new(),
        });
    }
}

pub(super) fn push_aspect_widened(
    widened: &mut Vec<AspectWidening>,
    reason: String,
    aspects: impl IntoIterator<Item = String>,
) {
    match widened
        .iter_mut()
        .find(|existing| existing.reason == reason)
    {
        Some(existing) => existing.aspects.extend(aspects),
        None => widened.push(AspectWidening {
            reason,
            aspects: aspects.into_iter().collect(),
        }),
    }
}

pub(super) fn widen_impact(
    impact: Result<BTreeMap<String, dx_adopt::BzlImpact>, dx_error::DxError>,
    prefix: &str,
    widened: &mut Vec<WidenedScope>,
    aspect_widened: &mut Vec<AspectWidening>,
    extensions: &mut Extensions,
) -> BTreeMap<String, Vec<String>> {
    let impact = match impact {
        Ok(impact) => impact,
        Err(detail) => {
            push_widened(
                widened,
                "//...".to_owned(),
                format!("cannot read load graph: {detail}"),
            );
            return BTreeMap::new();
        }
    };
    let mut loaders: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (path, effect) in &impact {
        let (names, packages) = match *effect {
            dx_adopt::BzlImpact::Global(ref reason) => {
                push_widened(widened, "//...".to_owned(), reason.clone());
                continue;
            }
            dx_adopt::BzlImpact::Packages(ref packages) => (None, packages),
            dx_adopt::BzlImpact::Extensions {
                ref names,
                ref packages,
            } => (Some(names), packages),
            dx_adopt::BzlImpact::Aspect {
                ref reason,
                ref aspects,
                ref names,
                ref packages,
            } => {
                push_aspect_widened(aspect_widened, reason.clone(), aspects.iter().cloned());
                (Some(names), packages)
            }
        };
        for package in packages {
            loaders
                .entry(package.clone())
                .or_default()
                .push(format!("{prefix}{path}"));
        }
        for name in names.into_iter().flatten() {
            extensions
                .entry(name.clone())
                .or_default()
                .extend([format!("{prefix}{path}")]);
        }
    }
    loaders
}

pub(super) fn push_loaders<'a>(
    widened: &mut Vec<WidenedScope>,
    loaders: impl IntoIterator<Item = (&'a String, &'a Vec<String>)>,
) -> Vec<String> {
    loaders
        .into_iter()
        .map(|(package, files)| {
            push_widened(
                widened,
                package.clone(),
                format!("loads {}", files.join(", ")),
            );
            package.clone()
        })
        .collect()
}

pub(super) fn sets_package_features(workspace: &Path, package: &str) -> bool {
    let dir = workspace.join(package);
    let Some(text) = ["BUILD.bazel", "BUILD"]
        .iter()
        .find_map(|name| std::fs::read_to_string(dir.join(name)).ok())
    else {
        return true;
    };
    package_args(&text).is_some_and(|args| args.contains("features"))
}

fn package_args(text: &str) -> Option<&str> {
    let start = text.match_indices("package(").find_map(|(at, call)| {
        let before = text.get(..at)?.chars().next_back();
        before
            .is_none_or(|char| !(char.is_alphanumeric() || char == '_' || char == '.'))
            .then_some(at + call.len())
    })?;
    let args = text.get(start..)?;
    let mut depth = 0usize;
    for (at, char) in args.char_indices() {
        match char {
            '(' => depth += 1,
            ')' if depth == 0 => return args.get(..at),
            ')' => depth -= 1,
            _ => {}
        }
    }
    Some(args)
}
