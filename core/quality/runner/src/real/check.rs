use alloc::collections::BTreeMap;
use quality_plan_types::cue::cue_module_root;

use std::path::{Path, PathBuf};

use super::explicit_steps::staged_path;
use super::{RealTool, TERRAFORM_EMPTY_MIRROR_REL, TERRAFORM_PLUGIN_DIRS_ENV};

pub(super) type DirGroups = BTreeMap<String, Vec<(String, String, String)>>;

pub(super) fn group_by_parent(root: &Path, pairs: &[(String, PathBuf)]) -> DirGroups {
    let mut groups = DirGroups::new();
    for row in pairs {
        let absolute = &row.1;
        let rel = absolute.strip_prefix(root).unwrap_or(absolute);
        let dir = rel
            .parent()
            .map(|dir| dir.to_string_lossy().replace('\\', "/"))
            .filter(|dir| !dir.is_empty())
            .unwrap_or_else(|| ".".to_owned());
        let name = rel
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let joined = if dir == "." {
            name.clone()
        } else {
            format!("{dir}/{name}")
        };
        groups.entry(dir).or_default().push((
            name,
            joined,
            absolute.to_string_lossy().into_owned(),
        ));
    }
    for members in groups.values_mut() {
        members.sort();
    }
    groups
}

pub(super) fn cue_module_file(ws: &str) -> bool {
    ws.starts_with("cue.mod/") || ws.contains("/cue.mod/")
}

pub(super) fn cue_vet_group(modules: &[String], ws: &str, text: &str) -> (String, String, String) {
    let dir = ws.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
    (cue_module_root(modules, ws), dir, cue_package_clause(text))
}

pub(super) fn cue_vet_spec(root: &str, dir: &str, package: &str) -> String {
    let rel = if root.is_empty() {
        dir
    } else {
        dir.strip_prefix(root)
            .map_or("", |rest| rest.trim_start_matches('/'))
    };
    let mut spec = if rel.is_empty() {
        ".".to_owned()
    } else {
        format!("./{rel}")
    };
    if !package.is_empty() {
        spec.push(':');
        spec.push_str(package);
    }
    spec
}

pub(super) fn pkl_load_only(text: &str) -> bool {
    text.lines()
        .any(|line| line.trim_start().starts_with("abstract module"))
}

fn cue_package_clause(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("//") && !line.starts_with('@'))
        .and_then(|line| line.strip_prefix("package "))
        .map(|rest| {
            let code = rest.split("//").next().unwrap_or(rest);
            code.trim().to_owned()
        })
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "check_cue_package_clause_tests.rs"]
mod cue_package_clause_tests;

pub(super) fn terraform_mirrors(
    tool: &RealTool,
    anchor: &Path,
    scratch_root: &Path,
) -> (Vec<PathBuf>, bool) {
    let mirrors: Vec<PathBuf> = tool
        .extra_env
        .iter()
        .filter(|pair| pair.0 == TERRAFORM_PLUGIN_DIRS_ENV)
        .flat_map(|pair| pair.1.split('|'))
        .filter(|entry| !entry.is_empty())
        .map(|entry| anchor.join(entry))
        .collect();
    if mirrors.is_empty() {
        (
            vec![staged_path(scratch_root, TERRAFORM_EMPTY_MIRROR_REL)],
            true,
        )
    } else {
        (mirrors, false)
    }
}
