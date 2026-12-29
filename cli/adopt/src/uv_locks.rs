use alloc::collections::{BTreeMap, BTreeSet};
use core::str::FromStr as _;
use std::path::Path;

use dx_ecosystems::{Ecosystem, pep503_name, set_folder};
use dx_error::{DxError, Location};
use dx_lockfiles::uv::{self, Project, Requirement};
use pep440_rs::VersionSpecifiers;

use crate::dependency_sets::{Registry, uv_member_dirs};

#[derive(Debug, Eq, PartialEq)]
pub struct StaleUvLock {
    pub dir: String,
    pub lock: String,
    pub changed: BTreeSet<String>,
}

type Declared = BTreeMap<(String, String), BTreeSet<String>>;

struct Manifest {
    declared: Declared,
    sourced: BTreeSet<String>,
    dynamic: bool,
}

#[inline]
pub fn stale_uv_locks(workspace: &Path, registry: &Registry) -> Result<Vec<StaleUvLock>, DxError> {
    let mut stale = Vec::new();
    for set in &registry.sets {
        if set.ecosystem != Ecosystem::Uv || set.unread.is_some() {
            continue;
        }
        let Some(lock) = set.locks.first() else {
            continue;
        };
        let Some(text) = read(workspace, lock)? else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let projects = uv::projects(&text).map_err(|error| {
            DxError::failure(format!("read {lock}: {error}"))
                .with_location(Some(Location::new(lock).with_line(error.line())))
        })?;
        let dir = set_folder(lock).to_owned();
        let changed = changes(workspace, &dir, &set.manifests, &projects)?;
        if !changed.is_empty() {
            stale.push(StaleUvLock {
                dir,
                lock: lock.clone(),
                changed,
            });
        }
    }
    Ok(stale)
}

fn read(workspace: &Path, path: &str) -> Result<Option<String>, DxError> {
    dx_atomic_fs::path_io::if_exists(dx_conflict::read_to_string(workspace.join(path))).map_err(
        |error| {
            let message = format!("read {path}: {error}");
            DxError::from_io(message, &error).with_location(Some(Location::new(path)))
        },
    )
}

fn table(path: &str, text: &str) -> Result<toml::Table, DxError> {
    toml::from_str(text).map_err(|error: toml::de::Error| {
        DxError::failure(format!("read {path}: {}", error.message()))
            .with_location(Some(Location::new(path)))
    })
}

fn changes(
    workspace: &Path,
    dir: &str,
    manifests: &[String],
    projects: &[Project],
) -> Result<BTreeSet<String>, DxError> {
    let name = Ecosystem::Uv.manifest_name();
    let at = |member: &str| match (dir, member.trim_start_matches("./")) {
        ("", "" | ".") => name.to_owned(),
        ("", member) => format!("{member}/{name}"),
        (dir, "" | ".") => format!("{dir}/{name}"),
        (dir, member) => format!("{dir}/{member}/{name}"),
    };
    let locked: BTreeMap<String, &Project> = projects
        .iter()
        .map(|project| (at(&project.dir), project))
        .collect();
    let mut expected: BTreeSet<String> = BTreeSet::new();
    for manifest in manifests {
        let Some(text) = read(workspace, manifest)? else {
            continue;
        };
        let root = table(manifest, &text)?;
        let members = uv_member_dirs(workspace, manifest, &root)
            .map_err(|error| DxError::failure(error.to_string()))?;
        let base = set_folder(manifest);
        expected.extend(members.into_iter().map(|member| {
            if base.is_empty() {
                format!("{member}/{name}")
            } else {
                format!("{base}/{member}/{name}")
            }
        }));
        let _new = expected.insert(manifest.clone());
    }
    let mut changed = BTreeSet::new();
    let paths: BTreeSet<&String> = expected.iter().chain(locked.keys()).collect();
    for path in paths {
        let text = read(workspace, path)?;
        match (text, locked.get(path)) {
            (Some(text), found) => {
                let root = table(path, &text)?;
                let Some(project) = root.get("project") else {
                    continue;
                };
                if let Some(found) = found {
                    changed.extend(differing(&declared(&root), found));
                } else {
                    let project = project.get("name").and_then(toml::Value::as_str);
                    changed.extend(project.map(pep503_name));
                }
            }
            (None, Some(_)) => {
                let _new = changed.insert(set_folder(path).to_owned());
            }
            (None, None) => {}
        }
    }
    Ok(changed)
}

fn declared(root: &toml::Table) -> Manifest {
    let project = root.get("project");
    let dynamic = project
        .and_then(|project| project.get("dynamic")?.as_array())
        .is_some_and(|fields| {
            fields
                .iter()
                .filter_map(toml::Value::as_str)
                .any(|field| field.ends_with("dependencies"))
        });
    let uv = root.get("tool").and_then(|tool| tool.get("uv"));
    let sourced = uv
        .and_then(|uv| uv.get("sources")?.as_table())
        .into_iter()
        .flat_map(toml::Table::keys)
        .map(|name| pep503_name(name))
        .collect();
    let mut declared = Declared::new();
    let mut add = |group: &str, requirement: &str| {
        let (name, specifier) = split(requirement);
        declared
            .entry((group.to_owned(), name))
            .or_default()
            .extend(specifiers(specifier));
    };
    let optional = project
        .and_then(|project| project.get("optional-dependencies")?.as_table())
        .into_iter()
        .flat_map(toml::Table::values);
    project
        .and_then(|project| project.get("dependencies"))
        .into_iter()
        .chain(optional)
        .flat_map(strings)
        .for_each(|requirement| add("", requirement));
    if let Some(groups) = root
        .get("dependency-groups")
        .and_then(toml::Value::as_table)
    {
        for name in groups.keys() {
            let group = pep503_name(name);
            for requirement in included(groups, name, &mut BTreeSet::new()) {
                add(&group, requirement);
            }
        }
    }
    uv.and_then(|uv| uv.get("dev-dependencies"))
        .into_iter()
        .flat_map(strings)
        .for_each(|requirement| add("dev", requirement));
    Manifest {
        declared,
        sourced,
        dynamic,
    }
}

fn strings(list: &toml::Value) -> impl Iterator<Item = &str> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
}

fn included<'table>(
    groups: &'table toml::Table,
    name: &str,
    seen: &mut BTreeSet<String>,
) -> Vec<&'table str> {
    if !seen.insert(pep503_name(name)) {
        return Vec::new();
    }
    let entries = groups
        .iter()
        .find(|(key, _)| pep503_name(key) == pep503_name(name))
        .and_then(|(_, list)| list.as_array());
    let mut found = Vec::new();
    for entry in entries.into_iter().flatten() {
        if let Some(requirement) = entry.as_str() {
            found.push(requirement);
        } else if let Some(other) = entry.get("include-group").and_then(toml::Value::as_str) {
            found.extend(included(groups, other, seen));
        }
    }
    found
}

fn split(requirement: &str) -> (String, &str) {
    let requirement = requirement
        .split_once(';')
        .map_or(requirement, |(before, _)| before)
        .trim();
    let end = requirement
        .find(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.')))
        .unwrap_or(requirement.len());
    let (name, mut rest) = requirement.split_at(end);
    rest = rest.trim_start();
    if rest.starts_with('[') {
        rest = rest.split_once(']').map_or("", |(_, after)| after).trim();
    }
    if rest.starts_with('@') {
        rest = "";
    }
    let rest = rest.trim_start_matches('(').trim_end_matches(')');
    (pep503_name(name), rest.trim())
}

fn specifiers(text: &str) -> BTreeSet<String> {
    if text.is_empty() {
        return BTreeSet::new();
    }
    VersionSpecifiers::from_str(text).map_or_else(
        |_| BTreeSet::from([text.to_owned()]),
        |parsed| parsed.iter().map(ToString::to_string).collect(),
    )
}

fn differing(manifest: &Manifest, project: &Project) -> BTreeSet<String> {
    let mut locked = Declared::new();
    let mut sourced = manifest.sourced.clone();
    for Requirement {
        group,
        name,
        specifier,
        sourced: from_source,
    } in &project.requirements
    {
        locked
            .entry((group.clone(), name.clone()))
            .or_default()
            .extend(specifiers(specifier));
        if *from_source {
            let _new = sourced.insert(name.clone());
        }
    }
    let keys: BTreeSet<&(String, String)> =
        manifest.declared.keys().chain(locked.keys()).collect();
    keys.into_iter()
        .filter(|key| !(manifest.dynamic && key.0.is_empty()))
        .filter(|key| {
            let (before, after) = (locked.get(*key), manifest.declared.get(*key));
            if sourced.contains(&key.1) {
                before.is_some() != after.is_some()
            } else {
                before != after
            }
        })
        .map(|key| key.1.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{StaleUvLock, stale_uv_locks};
    use crate::dependency_sets::load;
    use dx_test_scratch::{tempdir, write};

    const MODULE: &str = "module(name = \"app\")\nuv = use_extension(\"@rules_dx//python:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi\", lock = \"//:uv.lock\", pyproject = \"//:pyproject.toml\")\nuse_repo(uv, \"pypi\")\n";

    const LOCK: &str = r#"version = 1

[[package]]
name = "app"
source = { virtual = "." }

[package.metadata]
requires-dist = [
    { name = "six", marker = "extra == 'x'", specifier = ">=1,<2" },
    { name = "lib", editable = "libs/lib" },
]

[package.metadata.requires-dev]
dev = [{ name = "pytest" }]
lint = [{ name = "pytest" }]

[[package]]
name = "lib"
source = { editable = "libs/lib" }
"#;

    const ROOT: &str = "[project]\nname = \"App\"\ndependencies = [\"Lib\"]\n[project.optional-dependencies]\nx = [\"Six[a] < 2 , >= 1 ; python_version > '3'\"]\n[dependency-groups]\ndev = [{ include-group = \"Lint\" }]\nlint = [\"pytest\"]\n[tool.uv.workspace]\nmembers = [\"libs/*\"]\n[tool.uv.sources]\nlib = { workspace = true }\n";

    const LIB: &str = "[project]\nname = \"lib\"\n";

    fn stale(files: &[(&str, &str)]) -> Vec<String> {
        let dir = tempdir("uv_locks");
        write(dir.path(), "MODULE.bazel", MODULE).expect("write");
        for (rel, text) in files {
            write(dir.path(), rel, text).expect("write");
        }
        let registry = load(dir.path()).expect("load").expect("sets");
        stale_uv_locks(dir.path(), &registry)
            .expect("read")
            .into_iter()
            .flat_map(|StaleUvLock { changed, .. }| changed)
            .collect()
    }

    #[test]
    fn a_lock_is_stale_when_a_manifest_declares_something_else() {
        let added = ROOT.replace("[\"Lib\"]", "[\"Lib\", \"idna\"]");
        let bumped = ROOT.replace("< 2 , >= 1", ">=2");
        let dropped = ROOT.replace("lint = [\"pytest\"]", "lint = []");
        let member = "[project]\nname = \"lib\"\ndependencies = [\"idna\"]\n";
        let dynamic = "[project]\nname = \"App\"\ndynamic = [\"dependencies\"]\n[dependency-groups]\ndev = [\"pytest\"]\nlint = [\"pytest\"]\n[tool.uv.workspace]\nmembers = [\"libs/*\"]\n";
        for (root, lib, want) in [
            (ROOT, LIB, &[][..]),
            (dynamic, LIB, &[]),
            (added.as_str(), LIB, &["idna"]),
            (bumped.as_str(), LIB, &["six"]),
            (dropped.as_str(), LIB, &["pytest"]),
            (ROOT, member, &["idna"]),
        ] {
            let found = stale(&[
                ("pyproject.toml", root),
                ("libs/lib/pyproject.toml", lib),
                ("uv.lock", LOCK),
            ]);
            assert_eq!(found, want, "{root}{lib}");
        }
    }

    #[test]
    fn a_new_or_deleted_workspace_member_makes_the_lock_stale() {
        let new = "[project]\nname = \"New_One\"\n";
        let found = stale(&[
            ("pyproject.toml", ROOT),
            ("libs/lib/pyproject.toml", LIB),
            ("libs/new/pyproject.toml", new),
            ("uv.lock", LOCK),
        ]);
        assert_eq!(found, ["new-one"]);
        let gone = stale(&[("pyproject.toml", ROOT), ("uv.lock", LOCK)]);
        assert_eq!(gone, ["libs/lib"]);
        assert_eq!(stale(&[("pyproject.toml", ROOT)]), Vec::<String>::new());
    }
}
