use crate::DepcheckError;
use crate::ecosystem::common::lock_json;
use crate::ecosystem::python::normalize_py;
use alloc::collections::BTreeMap;
use dx_ecosystems::{Ecosystem, pep503_name};
use dx_lockfiles::pnpm::{self, Dependency};
use dx_lockfiles::{Error, cargo, hub, pubspec_lock, uv};
use dx_path::label::Label;
use serde_json::{Map, Value};
use std::path::Path;

const MAVEN_FILES_WITHOUT_TARGET: [&str; 2] = ["jar", "sources"];
const NPM_STORE: &str = ".aspect_rules_js/node_modules/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubLabels {
    packages: BTreeMap<String, String>,
}

impl HubLabels {
    #[inline]
    pub fn read(
        ecosystem: Ecosystem,
        workspace: &Path,
        lock: &str,
        go_repositories: &BTreeMap<&str, &str>,
    ) -> Result<Self, DepcheckError> {
        let path = workspace.join(lock);
        let packages = match ecosystem {
            Ecosystem::Ansible
            | Ecosystem::Bicep
            | Ecosystem::Composer
            | Ecosystem::Cpan
            | Ecosystem::Dub
            | Ecosystem::Fpm
            | Ecosystem::Hex
            | Ecosystem::LuaRocks
            | Ecosystem::Opam
            | Ecosystem::PowerShell
            | Ecosystem::SwiftPm
            | Ecosystem::Zig => parsed(&path, hub::packages)?
                .into_iter()
                .map(|package| (format!("//{}", package.name), package.name))
                .collect(),
            Ecosystem::Bazel => BTreeMap::new(),
            Ecosystem::Cabal => cabal(&lock_json(&path)?)?,
            Ecosystem::Cargo => parsed(&path, cargo::packages)?
                .into_iter()
                .flat_map(|package| {
                    [
                        format!("//{}", package.name),
                        format!("//{}-{}", package.name, package.version),
                    ]
                    .map(|label| (label, package.name.clone()))
                })
                .collect(),
            Ecosystem::Go => {
                let file =
                    dx_gomod::parse_mod(&lock_text(&path)?).map_err(DepcheckError::LockParse)?;
                file.require
                    .into_iter()
                    .map(|entry| {
                        let repository =
                            dx_gomod::imported_repository_name(&entry.module, go_repositories);
                        (format!("@{repository}"), entry.module)
                    })
                    .collect()
            }
            Ecosystem::Julia => object(&lock_json(&path)?, "the lock")?
                .keys()
                .map(|name| (format!("//:{name}"), name.clone()))
                .collect(),
            Ecosystem::Maven => maven(&lock_json(&path)?)?,
            Ecosystem::Npm => npm(lock, parsed(&path, pnpm::lock)?.unwrap_or_default()),
            Ecosystem::Nuget => nuget(&lock_json(&path)?)?,
            Ecosystem::Pub => parsed(&path, pubspec_lock::packages)?
                .into_iter()
                .map(|package| (format!("//:{}", package.name), package.name))
                .collect(),
            Ecosystem::Ruby => parsed(&path, hub::packages)?
                .into_iter()
                .flat_map(|package| {
                    [
                        format!("//{}", package.name),
                        format!("//bin:{}", package.name),
                        format!("//:{}-{}", package.name, package.version),
                    ]
                    .map(|label| (label, package.name.clone()))
                })
                .collect(),
            Ecosystem::Uv => parsed(&path, uv::lock)?
                .packages
                .into_iter()
                .map(|package| {
                    (
                        format!("//{}", normalize_py(&package.name)),
                        pep503_name(&package.name),
                    )
                })
                .collect(),
        };
        Ok(Self { packages })
    }

    #[must_use]
    #[inline]
    pub fn package(&self, label: &Label<'_>) -> Option<&str> {
        let repository = label
            .repo_name()
            .and_then(|name| name.rsplit('+').next())
            .map(|name| format!("@{name}"));
        let name = store_directory(label.name).unwrap_or_else(|| label.name.to_owned());
        let targets = with_parents(&name).map(|target| format!("//{}:{target}", label.package));
        let directories = with_parents(label.package).map(|directory| format!("//{directory}"));
        repository
            .into_iter()
            .chain(targets)
            .chain(directories)
            .find_map(|key| self.packages.get(&key))
            .map(String::as_str)
    }
}

fn with_parents(path: &str) -> impl Iterator<Item = &str> {
    core::iter::successors(Some(path), |inner| {
        inner.rsplit_once('/').map(|(parent, _)| parent)
    })
}

fn lock_text(path: &Path) -> Result<String, DepcheckError> {
    dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)
}

fn parsed<Lock>(
    path: &Path,
    parse: impl FnOnce(&str) -> Result<Lock, Error>,
) -> Result<Lock, DepcheckError> {
    parse(&lock_text(path)?).map_err(DepcheckError::LockFile)
}

fn object<'lock>(
    value: &'lock Value,
    place: &str,
) -> Result<&'lock Map<String, Value>, DepcheckError> {
    value
        .as_object()
        .ok_or_else(|| DepcheckError::LockParse(format!("{place} must be an object")))
}

fn member<'lock>(value: &'lock Value, field: &str) -> Result<&'lock Value, DepcheckError> {
    value
        .get(field)
        .ok_or_else(|| DepcheckError::LockParse(format!("missing {field}")))
}

fn items<'lock>(value: &'lock Value, place: &str) -> Result<&'lock [Value], DepcheckError> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| DepcheckError::LockParse(format!("{place} must be a list")))
}

fn text<'lock>(value: &'lock Value, place: &str) -> Result<&'lock str, DepcheckError> {
    value
        .as_str()
        .ok_or_else(|| DepcheckError::LockParse(format!("{place} must be a string")))
}

fn cabal(lock: &Value) -> Result<BTreeMap<String, String>, DepcheckError> {
    let mut found = BTreeMap::new();
    for package in items(member(lock, "packages")?, "packages")? {
        let name = text(member(package, "name")?, "name")?;
        let components = member(member(package, "extra")?, "cabal_components")?;
        for component in items(components, "cabal_components")? {
            let target = match text(component, "a cabal component")?.split_once(':') {
                None => name.to_owned(),
                Some((kind, part)) => format!("{name}-{kind}-{part}"),
            };
            let _previous = found.insert(format!("//:{target}"), name.to_owned());
        }
    }
    Ok(found)
}

fn maven(lock: &Value) -> Result<BTreeMap<String, String>, DepcheckError> {
    let mut classified = BTreeMap::new();
    let mut plain = BTreeMap::new();
    for (coordinate, artifact) in object(member(lock, "artifacts")?, "artifacts")? {
        let mut parts = coordinate.splitn(3, ':');
        let (Some(group), Some(name)) = (parts.next(), parts.next()) else {
            return Err(DepcheckError::LockParse(format!(
                "{coordinate} is no maven coordinate"
            )));
        };
        let package = format!("{group}:{name}");
        let files = artifact
            .get("shasums")
            .map(|files| object(files, "shasums"))
            .transpose()?;
        let classifiers = files
            .into_iter()
            .flat_map(Map::keys)
            .map(String::as_str)
            .filter(|file| !MAVEN_FILES_WITHOUT_TARGET.contains(file));
        for part in parts.next().into_iter().chain(classifiers) {
            let _previous =
                classified.insert(maven_label(&format!("{package}:{part}")), package.clone());
        }
        let _previous = plain.insert(maven_label(&package), package);
    }
    classified.append(&mut plain);
    Ok(classified)
}

fn maven_label(coordinate: &str) -> String {
    let target = coordinate.replace(|ch: char| !ch.is_ascii_alphanumeric(), "_");
    format!("//:{target}")
}

fn nuget(lock: &Value) -> Result<BTreeMap<String, String>, DepcheckError> {
    let mut found = BTreeMap::new();
    for (group, packages) in object(member(lock, "groups")?, "groups")? {
        for package in items(packages, group)? {
            let name = text(member(package, "name")?, "name")?;
            for path in [name.to_owned(), name.to_lowercase()] {
                let _previous = found.insert(format!("//{path}"), name.to_owned());
            }
        }
    }
    Ok(found)
}

fn npm(lock: &str, found: pnpm::Lock) -> BTreeMap<String, String> {
    let root = lock.rsplit_once('/').map_or("", |(directory, _)| directory);
    let by_key: BTreeMap<String, &str> = found
        .packages
        .iter()
        .map(|package| {
            (
                format!("{}@{}", package.name, package.reference),
                package.name.as_str(),
            )
        })
        .collect();
    let mut labels: BTreeMap<String, String> = found
        .packages
        .iter()
        .map(|package| {
            let directory = package.name.replace('/', "+");
            (
                format!("//{root}:{NPM_STORE}{directory}"),
                package.name.clone(),
            )
        })
        .collect();
    for (importer, dependencies) in found.importers {
        let directory = joined(root, &importer);
        for Dependency { name, version, .. } in dependencies {
            let key = version.split('(').next().unwrap_or(&version);
            let package = by_key
                .get(key)
                .map_or_else(|| name.clone(), |&aliased| aliased.to_owned());
            let _previous = labels.insert(format!("//{directory}:node_modules/{name}"), package);
        }
    }
    labels
}

fn joined(root: &str, importer: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in root.split('/').chain(importer.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                let _parent = parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

fn store_directory(target: &str) -> Option<String> {
    let entry = target.strip_prefix(NPM_STORE)?.split('/').next()?;
    let (version_at, _) = entry.char_indices().skip(1).find(|&(_, ch)| ch == '@')?;
    Some(format!("{NPM_STORE}{}", entry.get(..version_at)?))
}
