use crate::ecosystem::common::lock_json;
use crate::ecosystem::python::normalize_py;
use crate::{DeclaredDep, DepcheckError};
use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Reverse;
use dx_ecosystems::{Ecosystem, Language, pep503_name};
use dx_lockfiles::pnpm::{self, Dependency};
use dx_lockfiles::{Error, cargo, hub, pubspec_lock, uv};
use dx_path::label::Label;
use serde_json::{Map, Value};
use std::path::Path;

const MAVEN_FILES_WITHOUT_TARGET: [&str; 2] = ["jar", "sources"];
const MAVEN_PROCESSOR: &str = "javax.annotation.processing.Processor";
const NPM_STORE: &str = ".aspect_rules_js/node_modules/";

#[must_use]
#[inline]
pub fn manifest_language(ecosystem: Ecosystem) -> Option<Language> {
    Language::of_ecosystem(ecosystem).filter(|_| ecosystem != Ecosystem::Deno)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubLabels {
    ecosystem: Ecosystem,
    indirect: BTreeSet<String>,
    local: BTreeSet<String>,
    modules: BTreeMap<String, String>,
    packages: BTreeMap<String, String>,
    requires: BTreeMap<String, BTreeSet<String>>,
    twins: BTreeMap<String, BTreeSet<String>>,
}

impl HubLabels {
    #[inline]
    pub fn read(
        ecosystem: Ecosystem,
        workspace: &Path,
        lock: &str,
        declared: &[DeclaredDep],
        go_repositories: &BTreeMap<&str, &str>,
    ) -> Result<Self, DepcheckError> {
        let path = workspace.join(lock);
        let mut local = BTreeSet::new();
        let mut modules = BTreeMap::new();
        let mut indirect = BTreeSet::new();
        let mut twins = BTreeMap::new();
        let mut requires = BTreeMap::new();
        let packages = match ecosystem {
            Ecosystem::Ansible
            | Ecosystem::Bicep
            | Ecosystem::Composer
            | Ecosystem::Dub
            | Ecosystem::Fpm
            | Ecosystem::Hex
            | Ecosystem::LuaRocks
            | Ecosystem::Opam
            | Ecosystem::PowerShell
            | Ecosystem::SwiftPm
            | Ecosystem::Zig => one_directory_each(&path)?,
            Ecosystem::Apt | Ecosystem::Bazel | Ecosystem::Deno => BTreeMap::new(),
            Ecosystem::Cabal => cabal(&lock_json(&path)?)?,
            Ecosystem::Cargo => {
                let locked = parsed(&path, cargo::packages)?;
                local.extend(
                    locked
                        .iter()
                        .filter(|package| package.source.is_none())
                        .map(|package| package.name.clone()),
                );
                indirect.extend(
                    locked
                        .iter()
                        .filter(|package| package.source.is_some())
                        .flat_map(|package| package.dependencies.iter().cloned()),
                );
                cargo(&locked, declared)
            }
            Ecosystem::Cpan => {
                for (package, provided) in parsed(&path, hub::provides)? {
                    modules.extend(provided.into_iter().map(|name| (name, package.clone())));
                }
                one_directory_each(&path)?
            }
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
            Ecosystem::Maven => {
                let locked = lock_json(&path)?;
                requires = maven_requires(&locked)?;
                maven(&locked, &mut twins)?
            }
            Ecosystem::Npm => {
                let locked = parsed(&path, pnpm::lock)?.unwrap_or_default();
                local.extend(locked.links.iter().map(|link| link.name.clone()));
                npm(lock, locked)
            }
            Ecosystem::Nuget => parsed(&path, hub::packages)?
                .into_iter()
                .flat_map(|package| {
                    [package.name.clone(), package.name.to_lowercase()]
                        .map(|name| (format!("//{name}"), package.name.clone()))
                })
                .collect(),
            Ecosystem::Pub => {
                let locked = parsed(&path, pubspec_lock::packages)?;
                local.extend(
                    locked
                        .iter()
                        .filter(|package| {
                            matches!(
                                package.source,
                                pubspec_lock::Source::Path(_) | pubspec_lock::Source::Sdk
                            )
                        })
                        .map(|package| package.name.clone()),
                );
                locked
                    .into_iter()
                    .map(|package| (format!("//:{}", package.name), package.name))
                    .collect()
            }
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
            Ecosystem::Terraform => parsed(&path, hub::packages)?
                .into_iter()
                .map(|package| {
                    let kind = package.name.rsplit('/').next().unwrap_or_default();
                    (format!("//:{kind}"), package.name.clone())
                })
                .collect(),
            Ecosystem::Uv => {
                let locked = parsed(&path, uv::lock)?.packages;
                local.extend(
                    locked
                        .iter()
                        .filter(|package| {
                            matches!(
                                package.source,
                                uv::Source::Directory(_)
                                    | uv::Source::Editable(_)
                                    | uv::Source::Path(_)
                                    | uv::Source::Virtual(_)
                            )
                        })
                        .map(|package| pep503_name(&package.name)),
                );
                locked
                    .into_iter()
                    .map(|package| {
                        (
                            format!("//{}", normalize_py(&package.name)),
                            pep503_name(&package.name),
                        )
                    })
                    .collect()
            }
        };
        Ok(Self {
            ecosystem,
            indirect,
            local,
            modules,
            packages,
            requires,
            twins,
        })
    }

    #[must_use]
    #[inline]
    pub fn is_local(&self, package: &str) -> bool {
        self.local.contains(package)
    }

    #[must_use]
    #[inline]
    pub fn is_indirect(&self, package: &str) -> bool {
        self.indirect.contains(package)
    }

    #[inline]
    pub fn twins(&self, package: &str) -> impl Iterator<Item = &str> {
        self.twins
            .get(package)
            .into_iter()
            .flatten()
            .map(String::as_str)
    }

    #[inline]
    pub fn requires(&self, package: &str) -> impl Iterator<Item = &str> {
        self.requires
            .get(package)
            .into_iter()
            .flatten()
            .map(String::as_str)
    }

    #[must_use]
    #[inline]
    pub fn label_of(&self, package: &str) -> Option<&str> {
        self.packages
            .iter()
            .filter(|&(_, name)| name == package)
            .map(|(label, _)| label.as_str())
            .min_by_key(|&label| (label.len(), Reverse(label)))
    }

    #[must_use]
    #[inline]
    pub fn locked(&self, dep: &DeclaredDep) -> Option<&str> {
        if let Some(package) = self.modules.get(&dep.hub) {
            return Some(package);
        }
        let wanted = self.folded(&dep.hub);
        self.packages
            .values()
            .map(String::as_str)
            .find(|package| self.folded(package) == wanted)
    }

    #[must_use]
    #[inline]
    pub fn knows(&self, package: &str) -> bool {
        self.packages.values().any(|known| known == package)
    }

    fn folded(&self, package: &str) -> String {
        match self.ecosystem {
            Ecosystem::Cargo => package.to_lowercase().replace('_', "-"),
            Ecosystem::Uv => pep503_name(package),
            _ => package.to_lowercase(),
        }
    }

    #[must_use]
    #[inline]
    pub fn package(&self, label: &Label<'_>) -> Option<&str> {
        let separator = if self.ecosystem == Ecosystem::Cargo {
            "__"
        } else {
            "/"
        };
        let repository = label
            .repo_name()
            .and_then(|name| name.rsplit('+').next())
            .map(|name| format!("@{name}"));
        let names = store_entry(label.name).unwrap_or_else(|| {
            with_parents(label.name, separator)
                .map(str::to_owned)
                .collect()
        });
        let targets = names
            .into_iter()
            .map(|target| format!("//{}:{target}", label.package));
        let directories =
            with_parents(label.package, separator).map(|directory| format!("//{directory}"));
        repository
            .into_iter()
            .chain(targets)
            .chain(directories)
            .find_map(|key| self.packages.get(&key))
            .map(String::as_str)
            .or_else(|| self.only_package_stored_under(label))
    }

    #[inline]
    pub fn bundled(&self, label: &Label<'_>, hub: &str) -> impl Iterator<Item = &str> {
        let is_bundle =
            self.ecosystem == Ecosystem::Ruby && label.package.is_empty() && label.name == hub;
        self.packages
            .values()
            .filter(move |_| is_bundle)
            .map(String::as_str)
    }

    fn only_package_stored_under(&self, label: &Label<'_>) -> Option<&str> {
        let entry = label.name.strip_prefix(NPM_STORE)?.split('/').next()?;
        let (shortened, _hash) = entry.rsplit_once('_')?;
        let key = format!("//{}:{NPM_STORE}{shortened}", label.package);
        let mut packages = self
            .packages
            .range(key.clone()..)
            .take_while(|(stored, _)| stored.starts_with(&key))
            .map(|(_, package)| package.as_str());
        let package = packages.next()?;
        packages.all(|other| other == package).then_some(package)
    }
}

fn with_parents<'path>(
    path: &'path str,
    separator: &'static str,
) -> impl Iterator<Item = &'path str> {
    core::iter::successors(Some(path), move |inner| {
        inner.rsplit_once(separator).map(|(parent, _)| parent)
    })
}

fn one_directory_each(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    Ok(parsed(path, hub::packages)?
        .into_iter()
        .map(|package| (format!("//{}", package.name), package.name))
        .collect())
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

fn cargo(locked: &[cargo::Package], declared: &[DeclaredDep]) -> BTreeMap<String, String> {
    let mut aliases: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for dep in declared {
        for package in locked {
            if package.name.eq_ignore_ascii_case(&dep.hub) {
                let _new = aliases.entry(&dep.name).or_default().insert(&package.name);
            }
        }
    }
    aliases.retain(|_, packages| packages.len() == 1);
    let members = locked.iter().filter(|package| package.source.is_none());
    for direct in members.flat_map(|member| &member.dependencies) {
        let _alias = aliases.insert(direct, BTreeSet::from([direct.as_str()]));
    }
    let versioned = locked.iter().map(|package| {
        (
            format!("{}-{}", package.name, package.version),
            &*package.name,
        )
    });
    aliases
        .iter()
        .flat_map(|(alias, packages)| {
            packages
                .iter()
                .map(move |&name| ((*alias).to_owned(), name))
        })
        .chain(versioned)
        .flat_map(|(target, name)| {
            [format!("//{target}"), format!("//:{target}")].map(|label| (label, name.to_owned()))
        })
        .collect()
}

fn put_label(
    labels: &mut BTreeMap<String, String>,
    twins: &mut BTreeMap<String, BTreeSet<String>>,
    label: String,
    package: &str,
) {
    if let Some(other) = labels.insert(label, package.to_owned())
        && other != package
    {
        for (from, to) in [(other.as_str(), package), (package, other.as_str())] {
            let _new = twins
                .entry(from.to_owned())
                .or_default()
                .insert(to.to_owned());
        }
    }
}

fn maven(
    lock: &Value,
    twins: &mut BTreeMap<String, BTreeSet<String>>,
) -> Result<BTreeMap<String, String>, DepcheckError> {
    let services = lock
        .get("services")
        .map(|services| object(services, "services"))
        .transpose()?;
    let mut plain = BTreeMap::new();
    let mut classified = BTreeMap::new();
    let mut derived = BTreeMap::new();
    for (coordinate, artifact) in object(member(lock, "artifacts")?, "artifacts")? {
        let mut parts = coordinate.splitn(3, ':');
        let (Some(group), Some(name)) = (parts.next(), parts.next()) else {
            return Err(DepcheckError::LockParse(format!(
                "{coordinate} is no maven coordinate"
            )));
        };
        let package = format!("{group}:{name}");
        let version = text(member(artifact, "version")?, "version")?;
        let processors = services
            .and_then(|found| found.get(coordinate)?.get(MAVEN_PROCESSOR))
            .map(|found| items(found, MAVEN_PROCESSOR))
            .transpose()?
            .unwrap_or_default()
            .iter()
            .map(|processor| text(processor, MAVEN_PROCESSOR))
            .collect::<Result<Vec<_>, _>>()?;
        let files = artifact
            .get("shasums")
            .map(|files| object(files, "shasums"))
            .transpose()?;
        let classifiers = files
            .into_iter()
            .flat_map(Map::keys)
            .map(String::as_str)
            .filter(|file| !MAVEN_FILES_WITHOUT_TARGET.contains(file));
        let mut targets = vec![package.clone()];
        for part in parts.next().into_iter().chain(classifiers) {
            let target = format!("{package}:{part}");
            put_label(&mut classified, twins, maven_label(&target), &package);
            targets.push(target);
        }
        for target in targets {
            let plugins = processors
                .iter()
                .map(|processor| format!("{target}__java_plugin__{processor}"));
            for form in [target.clone(), format!("{target}:{version}")]
                .into_iter()
                .chain(plugins)
            {
                for label in [maven_label(&form), maven_label(&format!("original_{form}"))] {
                    put_label(&mut derived, twins, label, &package);
                }
            }
        }
        put_label(&mut plain, twins, maven_label(&package), &package);
    }
    for (label, package) in classified.into_iter().chain(plain) {
        put_label(&mut derived, twins, label, &package);
    }
    Ok(derived)
}

fn maven_requires(lock: &Value) -> Result<BTreeMap<String, BTreeSet<String>>, DepcheckError> {
    let package = |coordinate: &str| {
        let mut parts = coordinate.split(':');
        match (parts.next(), parts.next()) {
            (Some(group), Some(name)) => Ok(format!("{group}:{name}")),
            _ => Err(DepcheckError::LockParse(format!(
                "{coordinate} is no maven coordinate"
            ))),
        }
    };
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let Some(dependencies) = lock.get("dependencies") else {
        return Ok(found);
    };
    for (from, listed) in object(dependencies, "dependencies")? {
        let requires = found.entry(package(from)?).or_default();
        for wanted in items(listed, "dependencies")? {
            let _new = requires.insert(package(text(wanted, "a dependency")?)?);
        }
    }
    Ok(found)
}

fn maven_label(coordinate: &str) -> String {
    let target = coordinate.replace(|ch: char| !ch.is_ascii_alphanumeric(), "_");
    format!("//:{target}")
}

fn npm(lock: &str, found: pnpm::Lock) -> BTreeMap<String, String> {
    let root = lock.rsplit_once('/').map_or("", |(directory, _)| directory);
    let store = |package: &str| format!("//{root}:{NPM_STORE}{}", package.replace('/', "+"));
    let locked: BTreeSet<String> = found
        .packages
        .iter()
        .map(|package| format!("{}@{}", package.name, package.reference))
        .collect();
    let mut labels: BTreeMap<String, String> = found
        .packages
        .into_iter()
        .map(|package| package.name)
        .chain(found.links.into_iter().map(|link| link.name))
        .map(|name| (store(&name), name))
        .collect();
    let mut stored_under_own_name = BTreeMap::new();
    for (importer, dependencies) in found.importers {
        let directory = joined(root, &importer);
        for Dependency { name, version, .. } in dependencies {
            let version = version.split('(').next().unwrap_or(&version);
            if locked.contains(version) {
                let _first = labels.entry(store(version)).or_insert_with(|| name.clone());
            } else {
                let _previous =
                    stored_under_own_name.insert(store(&format!("{name}@{version}")), name.clone());
            }
            let _previous = labels.insert(format!("//{directory}:node_modules/{name}"), name);
        }
    }
    labels.append(&mut stored_under_own_name);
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

fn store_entry(target: &str) -> Option<Vec<String>> {
    let entry = target.strip_prefix(NPM_STORE)?.split('/').next()?;
    let (version_at, _) = entry.char_indices().skip(1).find(|&(_, ch)| ch == '@')?;
    let (package, version) = entry.split_at_checked(version_at)?;
    let without_peers = version.split('_').next()?;
    Some(vec![
        format!("{NPM_STORE}{package}{without_peers}"),
        format!("{NPM_STORE}{package}"),
    ])
}
