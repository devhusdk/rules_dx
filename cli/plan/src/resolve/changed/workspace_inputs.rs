use std::path::Path;

use alloc::collections::{BTreeMap, BTreeSet};

use super::module_change::show_at_base;
use super::types::ROOT_LOCK;
use crate::resolve::QueryRunner;
use crate::resolve::lock_inputs::{self, Hub, LockKind};
use crate::resolve::rc_diff;
use dx_adopt::dependency_sets::Ecosystem;

pub(super) struct ModuleInputPaths {
    pub(super) fallback: bool,
    pub(super) paths: BTreeSet<String>,
    pub(super) readers: BTreeMap<String, BTreeSet<(String, String)>>,
    pub(super) routed: BTreeSet<String>,
}

impl ModuleInputPaths {
    pub(super) fn contains(&self, path: &str) -> bool {
        self.paths.contains(path)
            || (self.fallback && fallback_inputs().contains(&file_name_of(path)))
    }
}

pub(super) fn file_name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub(super) fn rc_import_paths(content: &str) -> Vec<String> {
    let joined = content.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut out = Vec::new();
    for line in joined.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut tokens = line.split_whitespace();
        if !matches!(tokens.next(), Some("import" | "try-import")) {
            continue;
        }
        let Some(raw) = tokens.next() else { continue };
        let raw = raw
            .strip_prefix('"')
            .and_then(|item| item.strip_suffix('"'))
            .or_else(|| {
                let unquoted = raw.strip_prefix('\'')?;
                unquoted.strip_suffix('\'')
            })
            .unwrap_or(raw);
        let Some(rest) = raw.strip_prefix("%workspace%/") else {
            continue;
        };
        let parts: Vec<&str> = rest
            .split('/')
            .filter(|path| !path.is_empty() && *path != ".")
            .collect();
        if parts.is_empty() || parts.contains(&"..") {
            continue;
        }
        out.push(parts.join("/"));
    }
    out
}

pub(super) fn workspace_rc_files(workspace: &Path, startup_options: &[String]) -> BTreeSet<String> {
    use dx_process::rc::sections;
    use std::env;
    use std::fs;
    use std::path::Component;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut visited: BTreeSet<String> = BTreeSet::from([".bazelrc".to_owned()]);
    let mut stack = vec![".bazelrc".to_owned()];
    let env_get = |name: &str| env::var(name).ok();
    for path in sections::explicit_rc_files(&env_get, startup_options) {
        let relative = path.strip_prefix(workspace).unwrap_or(&path);
        if relative.is_absolute() {
            continue;
        }
        let parts: Vec<String> = relative
            .components()
            .filter_map(|ch| match ch {
                Component::Normal(segment) => Some(segment.to_string_lossy().into_owned()),
                Component::Prefix(_)
                | Component::RootDir
                | Component::CurDir
                | Component::ParentDir => None,
            })
            .collect();
        if parts.is_empty() || relative.components().any(|ch| ch == Component::ParentDir) {
            continue;
        }
        let name = parts.join("/");
        seen.extend([name.clone()]);
        if visited.insert(name.clone()) {
            stack.push(name);
        }
    }
    while let Some(current) = stack.pop() {
        let Ok(content) = fs::read_to_string(workspace.join(&current)) else {
            continue;
        };
        for next in rc_import_paths(&content) {
            if visited.insert(next.clone()) {
                seen.extend([next.clone()]);
                stack.push(next);
            }
        }
    }
    seen
}

pub(super) fn is_workspace_rc(path: &str, rc_files: &BTreeSet<String>) -> bool {
    path == ".bazelrc" || rc_files.contains(path)
}

pub(super) fn is_workspace_input(path: &str, rc_files: &BTreeSet<String>) -> bool {
    matches!(
        path,
        "MODULE.bazel"
            | "MODULE.bazel.lock"
            | "REPO.bazel"
            | ".bazelversion"
            | ".bazeliskrc"
            | ".bazelignore"
    ) || is_workspace_rc(path, rc_files)
}

pub(super) fn watched_lock_files(workspace: &Path) -> Vec<String> {
    use serde_json::Value;
    pub(super) fn collect(value: &Value, out: &mut Vec<String>) {
        match *value {
            Value::String(ref text) => {
                let watched = text
                    .strip_prefix("FILE:@@//")
                    .or_else(|| text.strip_prefix("FILE:@//"))
                    .map(|rest| rest.rsplit_once(' ').map_or(rest, |(label, _)| label));
                if let Some(label) = watched {
                    out.push(label.trim_start_matches(':').replacen(':', "/", 1));
                }
            }
            Value::Array(ref items) => items.iter().for_each(|item| collect(item, out)),
            Value::Object(ref map) => map.values().for_each(|item| collect(item, out)),
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
    let mut out = Vec::new();
    if let Some(lock) = std::fs::read_to_string(workspace.join(ROOT_LOCK))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
    {
        collect(&lock, &mut out);
    }
    out
}

pub(super) fn rc_keeps_builds(
    path: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    base: Option<(&Path, &str)>,
) -> bool {
    use std::fs;
    let Some((git, base)) = base else {
        return false;
    };
    let Ok(head) = fs::read_to_string(workspace.join(path)) else {
        return false;
    };
    matches!(
        show_at_base(git, workspace, runner, base, path),
        Ok(Some(old)) if !rc_diff::changes_builds(&old, &head)
    )
}

pub(super) fn edited_build_targets(
    path: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    base: Option<(&Path, &str)>,
) -> Option<BTreeSet<String>> {
    use dx_module_bazel::build_edit;
    use std::fs;
    let (git, base) = base?;
    let head = fs::read_to_string(workspace.join(path)).ok()?;
    let old = show_at_base(git, workspace, runner, base, path).ok()??;
    build_edit::edited_targets(&old, &head)
}

pub(super) fn is_lock_input(path: &str, hubs: &[Hub]) -> bool {
    let name = file_name_of(path);
    (Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lock"))
        && name != "MODULE.bazel.lock")
        || lock_inputs::classify(path, hubs) != LockKind::Unknown
}

pub(super) fn fallback_inputs() -> [&'static str; 8] {
    [
        Ecosystem::Npm.lockfile(),
        "package-lock.json",
        Ecosystem::Go.manifest_name(),
        Ecosystem::Go.lockfile(),
        "go.work",
        "go.work.sum",
        Ecosystem::Maven.lockfile(),
        "requirements_lock.txt",
    ]
}

pub(super) fn is_crate_lock_input(extension: Option<&(String, String)>, tag: &str) -> bool {
    extension.is_some_and(|entry| {
        let (bzl, name) = (&entry.0, &entry.1);
        lock_inputs::is_crate_extension(bzl, name) && matches!(tag, "from_cargo" | "from_specs")
    })
}

pub(super) fn module_inputs_of(workspace: &Path) -> (Vec<Hub>, ModuleInputPaths) {
    use std::fs;
    let hubs_of = |path: &Path| {
        let text = fs::read_to_string(path).ok()?;
        let mut hubs = lock_inputs::crate_hubs(&text).ok()?;
        hubs.extend(lock_inputs::pip_hubs(&text));
        hubs.extend(lock_inputs::maven_hubs(&text));
        hubs.extend(lock_inputs::gem_hubs(&text).ok()?);
        Some(hubs)
    };
    let root_hubs = hubs_of(&workspace.join("MODULE.bazel"));
    let mut hubs = root_hubs.clone().unwrap_or_default();
    let mut segments_ok = root_hubs.is_some();
    let mut inputs = ModuleInputPaths {
        paths: BTreeSet::new(),
        routed: BTreeSet::new(),
        readers: BTreeMap::new(),
        fallback: true,
    };
    if let Ok(scanned) = dx_adopt::module_inputs(workspace) {
        inputs.fallback = !scanned.complete;
        for file in scanned.files {
            if file.tag == "include" {
                match hubs_of(&workspace.join(&file.path)) {
                    Some(found) => hubs.extend(found),
                    None => segments_ok = false,
                }
            }
            if let Some(extension) = file.extension.as_ref() {
                let dir = file
                    .path
                    .strip_suffix(file_name_of(&file.path))
                    .unwrap_or_default();
                let siblings = if file_name_of(&file.path) == Ecosystem::Go.manifest_name() {
                    vec![format!("{dir}{}", Ecosystem::Go.lockfile())]
                } else {
                    Vec::new()
                };
                for path in siblings.into_iter().chain([file.path.clone()]) {
                    inputs
                        .readers
                        .entry(path)
                        .or_default()
                        .extend([extension.clone()]);
                }
            }
            if is_crate_lock_input(file.extension.as_ref(), &file.tag) {
                continue;
            }
            if file.tag == "include" || file.tag.ends_with("_override") || file.extension.is_some()
            {
                inputs.routed.extend([file.path.clone()]);
            }
            let name = file_name_of(&file.path);
            let sibling = if name == Ecosystem::Go.manifest_name() {
                Some(Ecosystem::Go.lockfile())
            } else if name == "go.work" {
                Some("go.work.sum")
            } else {
                None
            };
            if let Some(sibling) = sibling {
                let dir = file
                    .path
                    .strip_suffix(file_name_of(&file.path))
                    .unwrap_or_default();
                inputs.paths.extend([format!("{dir}{sibling}")]);
            }
            inputs.paths.extend([file.path]);
        }
    }
    inputs.paths.extend(watched_lock_files(workspace));
    if !segments_ok {
        hubs.clear();
    }
    (hubs, inputs)
}
