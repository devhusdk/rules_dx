use crate::audit_error::AuditError;
use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::collections::BTreeSet;
use core::fmt::Write as _;
use dx_adopt::cargo_paths::cargo_path_crates;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::DependencySet;
use dx_adopt::dependency_sets::Ecosystem;
use dx_adopt::dependency_sets::Registry;
use dx_adopt::dependency_sets::ResolvedSet;
use dx_adopt::dependency_sets::STACK_LOCK;
use dx_audit::locks;
use dx_audit::locks::BazelInventory;
use dx_audit::vuln::LockedPackage;
use dx_audit::vuln::PackageSource;
use dx_audit::vuln::VULN_RULE_PREFIX;
use dx_error::{DxError, Location};
use dx_exec_core::audit_policy;
use dx_families::Hub;
use dx_lock::{Lock, Spec};
use dx_lockfiles::cargo;
use dx_lockfiles::npm_registries::{self, NpmRegistry};
use dx_output::DiagnosticEvent;
use dx_output::PackageRef;
use dx_output::Severity;
use dx_plan::resolve::exclude;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

pub(crate) enum AuditTarget<'input> {
    Configured(&'input ResolvedSet),
}

impl AuditTarget<'_> {
    pub(crate) fn advisory_covered(&self) -> bool {
        match *self {
            AuditTarget::Configured(set) => set.ecosystem.advisory_family().is_some(),
        }
    }

    pub(crate) const fn name(&self) -> &str {
        match *self {
            AuditTarget::Configured(set) => set.name.as_str(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LockPaths {
    pub(crate) by_package: BTreeMap<(String, String), String>,
    pub(crate) fallback: String,
}

impl LockPaths {
    pub(crate) fn of(&self, name: &str, version: &str) -> &str {
        self.by_package
            .get(&(name.to_owned(), version.to_owned()))
            .map_or(self.fallback.as_str(), |rel| rel.as_str())
    }
}

type ExpectedLock = Option<(&'static str, Option<&'static str>)>;

fn set_package(set: &DependencySet) -> String {
    match set.dir().as_str() {
        "." => "//:all".to_owned(),
        dir => format!("//{dir}:all"),
    }
}

pub(crate) fn is_excluded(set: &DependencySet, excludes: &[String]) -> bool {
    exclude::covered(excludes, &set_package(set))
}

#[inline]
pub fn resolve_configured_audit_sets(
    registry: &Registry,
    scopes: &[String],
    excludes: &[String],
) -> Result<Vec<ResolvedSet>, AuditError> {
    let mut union: BTreeSet<String> = BTreeSet::new();
    for scope in scopes {
        if let Some(set) = registry.find(scope) {
            union.extend([set.name.clone()]);
            continue;
        }
        let owners = dependency_sets::owning_sets(registry, scope);
        if owners.is_empty() {
            return Err(AuditError::NoOwningSet {
                scope: scope.clone(),
                sets: registry.name_list(),
            });
        }
        for name in owners {
            let is_covered = registry
                .find(name)
                .is_some_and(|set| is_excluded(set, excludes));
            if !is_covered {
                union.extend([name.to_owned()]);
            }
        }
    }
    let mut ordered = Vec::new();
    for set in &registry.sets {
        if union.contains(&set.name) {
            ordered.push(ResolvedSet::of(set));
        }
    }
    Ok(ordered)
}

fn read_workspace_text(workspace: &Path, rel: &str) -> Result<String, AuditError> {
    Ok(audit_policy::read_workspace_text(workspace, rel)?)
}

pub(crate) fn no_dependency_sets() -> String {
    let cargo = Ecosystem::Cargo;
    let triples: String = dx_platforms::RUST_TRIPLES
        .into_iter()
        .flat_map(|triple| ["        \"", triple, "\",\n"])
        .collect();
    format!(
        "no dependency sets: this workspace declares no hubs in MODULE.bazel. Add one, for example:\n\ncargo = use_extension(\"@rules_dx//rust:extensions.bzl\", \"cargo\")\ncargo.from_cargo(\n    name = \"crates\",\n    cargo_lock = \"//:{}\",\n    cargo_toml = \"//:{}\",\n    incompatible_no_root_alias_targets = True,\n    incompatible_no_root_crate_data = True,\n    platform_triples = [\n{triples}    ],\n)\nuse_repo(cargo, \"crates\")",
        cargo.lockfile(),
        cargo.manifest_name()
    )
}

fn expected_lock(ecosystem: Ecosystem) -> Result<ExpectedLock, AuditError> {
    Ok(match ecosystem {
        Ecosystem::Maven => Some(("a maven .json lock", None)),
        Ecosystem::Nuget => Some((
            dependency_sets::paket_lock()?,
            Some(dependency_sets::paket_lock()?),
        )),
        Ecosystem::Cargo => Some((
            dependency_sets::cargo_lock()?,
            Some(dependency_sets::cargo_lock()?),
        )),
        Ecosystem::Uv
        | Ecosystem::Npm
        | Ecosystem::Bazel
        | Ecosystem::Ruby
        | Ecosystem::PowerShell
        | Ecosystem::Go
        | Ecosystem::Cpan
        | Ecosystem::Pub
        | Ecosystem::Julia
        | Ecosystem::Hex
        | Ecosystem::Composer
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible
        | Ecosystem::Bicep => None,
    })
}

pub(crate) fn beside(folder: &str, name: &str) -> String {
    match folder {
        "" | "." => name.to_owned(),
        _ => format!("{folder}/{name}"),
    }
}

pub(crate) fn npm_registries(
    workspace: &Path,
    folder: &str,
) -> Result<Vec<NpmRegistry>, AuditError> {
    let npmrc = audit_policy::read_policy_text(workspace, &beside(folder, ".npmrc"))?;
    let mut found = npmrc
        .as_deref()
        .map_or_else(Vec::new, npm_registries::npmrc);
    let settings = beside(folder, dependency_sets::PNPM_WORKSPACE);
    if let Some(text) = audit_policy::read_policy_text(workspace, &settings)? {
        let listed =
            npm_registries::pnpm_workspace(&text).map_err(|error| AuditError::LockParse {
                rel: settings,
                detail: DxError::failure(error.to_string()),
            })?;
        found.extend(listed);
    }
    Ok(found)
}

pub(crate) fn parse_one_lock(
    workspace: &Path,
    ecosystem: Ecosystem,
    rel: &str,
    text: &str,
) -> Result<Vec<LockedPackage>, AuditError> {
    match ecosystem {
        Ecosystem::Uv => locks::parse_uv_lock_with_members(text),
        Ecosystem::Npm => {
            locks::parse_pnpm_lock(text, &npm_registries(workspace, lock_folder(rel))?)
        }
        Ecosystem::Ruby => match rel.rsplit('/').next() {
            Some(name) if name == dependency_sets::gemfile_lock()? => {
                locks::parse_gemfile_lock(text)
            }
            _ => Ok(Vec::new()),
        },
        Ecosystem::Cpan => match rel.rsplit('/').next() {
            Some(name) if name == dependency_sets::cpanfile_snapshot()? => {
                locks::parse_cpanfile_snapshot(text)
            }
            _ => Ok(Vec::new()),
        },
        Ecosystem::Pub => locks::parse_pubspec_lock(text),
        Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::Ansible
        | Ecosystem::Bicep
        | Ecosystem::PowerShell => locks::parse_dx_lock(ecosystem.name(), text),
        Ecosystem::Hex => locks::parse_hex_lock(text),
        Ecosystem::Bazel => Ok(Vec::new()),
        Ecosystem::Dub => match rel.rsplit('/').next() {
            Some(name) if name == dependency_sets::dub_selections()? => {
                locks::parse_dub_selections(text)
            }
            _ => Ok(Vec::new()),
        },
        Ecosystem::Julia => match rel.rsplit('/').next() {
            Some(name) if name == dependency_sets::julia_manifest()? => {
                locks::parse_julia_manifest(text)
            }
            _ => Ok(Vec::new()),
        },
        Ecosystem::Composer => match rel.rsplit('/').next() {
            Some(name) if name == dependency_sets::composer_lock()? => {
                locks::parse_composer_lock(text)
            }
            _ => Ok(Vec::new()),
        },
        Ecosystem::Cabal => match rel.rsplit('/').next() {
            Some(name) if name == dependency_sets::cabal_freeze()? => {
                locks::parse_cabal_freeze(text)
            }
            Some(STACK_LOCK) => locks::parse_stack_lock(text),
            _ => Ok(Vec::new()),
        },
        Ecosystem::Opam => match rel.rsplit('/').next() {
            Some(name) if name.ends_with(".opam.locked") => locks::parse_opam_locked(text),
            _ => Ok(Vec::new()),
        },
        Ecosystem::SwiftPm => match rel.rsplit('/').next() {
            Some(name) if name == dependency_sets::package_resolved()? => {
                locks::parse_package_resolved(text)
            }
            _ => Ok(Vec::new()),
        },
        Ecosystem::LuaRocks => match rel.rsplit('/').next() {
            Some(name) if name == dependency_sets::luarocks_lock()? => {
                locks::parse_dx_lock(ecosystem.name(), text)
            }
            _ => Ok(Vec::new()),
        },
        Ecosystem::Go => locks::go_locked_packages(text, &dependency_sets::go_settings(workspace)?),
        Ecosystem::Maven => match rel.rsplit('/').next() {
            Some(name)
                if Path::new(name)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json")) =>
            {
                locks::parse_maven_install(text)
            }
            _ => Ok(Vec::new()),
        },
        Ecosystem::Nuget => match rel.rsplit('/').next() {
            Some(name) if name == dependency_sets::paket_lock()? => locks::parse_paket_lock(text),
            _ => Ok(Vec::new()),
        },
        Ecosystem::Cargo => match rel.rsplit('/').next() {
            Some(name) if name == dependency_sets::cargo_lock()? => locks::parse_cargo_lock(text),
            _ => Ok(Vec::new()),
        },
    }
    .map_err(|detail| AuditError::LockParse {
        rel: rel.to_owned(),
        detail,
    })
}

pub(crate) fn lock_folder(lock: &str) -> &str {
    lock.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn is_in_workspace(
    workspace: &Path,
    lock: &str,
    package: &str,
    directory: &str,
) -> Result<bool, AuditError> {
    let resolve = |path: &Path| {
        fs::canonicalize(path).map_err(|error| AuditError::Unresolved {
            directory: directory.to_owned(),
            error,
            package: package.to_owned(),
            rel: lock.to_owned(),
        })
    };
    let found = workspace
        .join(lock_folder(lock))
        .join(directory.replace('\\', "/"));
    Ok(resolve(&found)?.starts_with(resolve(workspace)?))
}

fn relative_path(from: &Path, to: &Path) -> String {
    let shared = from
        .components()
        .zip(to.components())
        .take_while(|(left, right)| left == right)
        .count();
    if shared == 0 {
        return dx_path::manifest(to);
    }
    let ups = from.components().skip(shared).map(|_| "..".into());
    let downs = to
        .components()
        .skip(shared)
        .map(|part| part.as_os_str().to_string_lossy());
    let parts: Vec<Cow<'_, str>> = ups.chain(downs).collect();
    if parts.is_empty() {
        return ".".to_owned();
    }
    parts.join("/")
}

fn cargo_path_packages(
    workspace: &Path,
    set: &ResolvedSet,
    rel: &str,
    text: &str,
) -> Result<Vec<LockedPackage>, AuditError> {
    let unreadable = |detail: String| AuditError::LockParse {
        rel: rel.to_owned(),
        detail: DxError::failure(detail),
    };
    let mut local =
        cargo::packages(text).map_err(|error| unreadable(format!("invalid lock: {error}")))?;
    local.retain(|package| matches!(package.source, None | Some(cargo::Source::Path)));
    if local.is_empty() {
        return Ok(Vec::new());
    }
    let crates = cargo_path_crates(workspace, &set.manifests)?;
    let folder = workspace.join(lock_folder(rel));
    let base = fs::canonicalize(&folder).map_err(|error| AuditError::Read {
        rel: rel.to_owned(),
        error,
    })?;
    let mut out = Vec::new();
    for package in local {
        let known = out.len();
        out.extend(
            crates
                .iter()
                .filter(|found| found.name == package.name)
                .map(|found| LockedPackage {
                    license: found.license.clone(),
                    source: PackageSource::Directory(relative_path(&base, &found.dir)),
                    ..LockedPackage::new(
                        set.ecosystem.name(),
                        package.name.as_str(),
                        package.version.as_str(),
                    )
                }),
        );
        if out.len() == known {
            return Err(unreadable(format!(
                "no Cargo.toml of {} declares the path crate {}",
                set.name, package.name
            )));
        }
    }
    Ok(out)
}

pub(crate) fn parse_locked_for_configured(
    workspace: &Path,
    set: &ResolvedSet,
    locks: &[(String, String)],
) -> Result<(Vec<LockedPackage>, LockPaths), AuditError> {
    let expected = expected_lock(set.ecosystem)?;
    if let Some((label, exact)) = expected {
        let parsed = locks.iter().any(|entry| {
            let name = entry.0.rsplit('/').next().unwrap_or(&entry.0);
            exact.map_or_else(
                || {
                    Path::new(name)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                },
                |want| name == want,
            )
        });
        if !parsed {
            return Err(AuditError::LockUnsupported {
                set: set.name.clone(),
                expected: label,
            });
        }
    }
    let mut all = Vec::new();
    let mut by_package: BTreeMap<(String, String), String> = BTreeMap::new();
    for entry in locks {
        let (rel, text) = (&entry.0, &entry.1);
        let mut packages = parse_one_lock(workspace, set.ecosystem, rel, text)?;
        if set.ecosystem == Ecosystem::Cargo && set.unread.is_none() {
            packages.append(&mut cargo_path_packages(workspace, set, rel, text)?);
        }
        let mut outside = Vec::new();
        for package in packages {
            let is_first_party = match package.source {
                PackageSource::Directory(ref path) => {
                    is_in_workspace(workspace, rel, &package.name, path)?
                }
                _ => false,
            };
            if !is_first_party {
                outside.push(package);
            }
        }
        for package in &outside {
            for version in [package.displayed_version(), package.version.clone()] {
                let _path = by_package
                    .entry((package.name.clone(), version))
                    .or_insert_with(|| rel.clone());
            }
        }
        all.append(&mut outside);
    }
    locks::sort_unique(&mut all);
    let fallback = locks
        .first()
        .map_or_else(|| "unknown lockfile".to_owned(), |entry| entry.0.clone());
    Ok((
        all,
        LockPaths {
            by_package,
            fallback,
        },
    ))
}

pub(crate) fn lock_texts_for_configured(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<Vec<(String, String)>, AuditError> {
    if set.ecosystem == Ecosystem::Opam
        && let Some(rel) = dependency_sets::missing_opam_lock(set)
    {
        return Err(AuditError::LockMissing { rel });
    }
    let mut out = Vec::new();
    let files: Vec<&String> = match set.ecosystem {
        Ecosystem::Go => set.manifests.iter().collect(),
        Ecosystem::Hex => dependency_sets::json_locks(set).collect(),
        _ => set.locks.iter().collect(),
    };
    for rel in files {
        match read_workspace_text(workspace, rel) {
            Ok(text) => out.push((rel.clone(), text)),
            Err(AuditError::Read {
                rel: missing_rel,
                error,
            }) if error.kind() == ErrorKind::NotFound => {
                return Err(AuditError::LockMissing { rel: missing_rel });
            }
            Err(other) => return Err(other),
        }
    }
    Ok(out)
}

pub(crate) fn check_is_current(
    workspace: &Path,
    set: &ResolvedSet,
    texts: &[(String, String)],
) -> Result<(), AuditError> {
    let Some(((rel, text), state)) = texts.split_first() else {
        return Ok(());
    };
    let file_name = |path: &String| path.rsplit('/').next().unwrap_or(path).to_owned();
    let spec = Spec {
        ecosystem: set.ecosystem.name().to_owned(),
        manifest: set.manifests.iter().map(file_name).collect(),
        state: state.iter().map(|entry| file_name(&entry.0)).collect(),
    };
    current_lock(workspace, rel, text, &spec, &[]).map(|_| ())
}

fn current_lock(
    workspace: &Path,
    rel: &str,
    text: &str,
    spec: &Spec,
    sources: &[String],
) -> Result<Lock, AuditError> {
    let lock = Lock::from_json(text).map_err(|error| AuditError::LockParse {
        rel: rel.to_owned(),
        detail: DxError::failure(error.to_string()),
    })?;
    let inputs = spec
        .digests(sources, &workspace.join(lock_folder(rel)))
        .map_err(|error| AuditError::LockUnchecked {
            rel: rel.to_owned(),
            detail: DxError::failure(error.to_string()),
        })?;
    if lock.is_fresh(&spec.ecosystem, &inputs) {
        Ok(lock)
    } else {
        Err(AuditError::LockStale {
            rel: rel.to_owned(),
        })
    }
}

pub(crate) fn count_hub_lock(workspace: &Path, hub: &Hub, rel: &str) -> Result<usize, AuditError> {
    let text = read_workspace_text(workspace, rel)?;
    let mut spec = Spec::from(hub);
    spec.manifest.extend(hub.sources.iter().cloned());
    current_lock(workspace, rel, &text, &spec, &hub.sources).map(|lock| lock.packages.len())
}

pub(crate) fn bazel_inputs_for_configured(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<(BazelInventory, String), AuditError> {
    let find = |files: &[String], suffix: &'static str| -> Result<String, AuditError> {
        files
            .iter()
            .find(|rel| rel.rsplit('/').next() == Some(suffix))
            .cloned()
            .ok_or_else(|| AuditError::LockUnsupported {
                set: set.name.clone(),
                expected: suffix,
            })
    };
    let module_rel = find(&set.manifests, "MODULE.bazel")?;
    let lock_rel = find(&set.locks, "MODULE.bazel.lock")?;
    let module_text = read_workspace_text(workspace, &module_rel)?;
    let lock_text = read_workspace_text(workspace, &lock_rel).map_err(|failure| {
        if let AuditError::Read { rel, error } = failure {
            if error.kind() == ErrorKind::NotFound {
                return AuditError::LockMissing { rel };
            }
            return AuditError::Read { rel, error };
        }
        failure
    })?;
    let module_dir = module_rel.rsplit_once('/').map_or("", |(dir, _)| dir);
    let prefix = module_rel.strip_suffix("MODULE.bazel").unwrap_or_default();
    let read_include = |label: &str| -> Result<String, DxError> {
        let rel = dx_module_bazel::include_rel(module_dir, label).map_err(DxError::failure)?;
        read_workspace_text(workspace, &rel).map_err(|error| {
            let place = rel.strip_prefix(prefix).map(Location::new);
            DxError::failure(format!("cannot read included {label}: {error}")).with_location(place)
        })
    };
    let inventory =
        locks::parse_bazel_inputs(&module_text, &lock_text, &read_include).map_err(|detail| {
            let place = detail.location().map(|place| place.clone().under(prefix));
            AuditError::LockParse {
                rel: place
                    .as_ref()
                    .map_or_else(|| lock_rel.clone(), |place| place.file().to_owned()),
                detail: detail.with_location(place),
            }
        })?;
    Ok((inventory, lock_rel))
}

pub(crate) fn bazel_coverage_diagnostic(
    set: &ResolvedSet,
    inventory: &BazelInventory,
    lock_rel: &str,
) -> DiagnosticEvent {
    use dx_audit::locks::BazelSource;
    let inputs = &inventory.inputs;
    let count = |source: BazelSource| inputs.iter().filter(|input| input.source == source).count();
    let mut message = format!(
        "{}: {} Bazel inputs not assessed ({} registry, {} archive override, {} http archive, {} git, {} local, {} repo rule, {} module extension); no advisory source maps Bazel module or archive identities",
        set.name,
        inputs.len(),
        count(BazelSource::Registry),
        count(BazelSource::ArchiveOverride),
        count(BazelSource::HttpArchive),
        count(BazelSource::GitOverride),
        count(BazelSource::LocalOverride),
        count(BazelSource::RepoRule),
        count(BazelSource::Extension),
    );
    if !inventory.unrecorded_extensions.is_empty() {
        write!(
            message,
            "; {} root module extensions have no entry in {lock_rel} (reproducible, or the lock is stale), so their repos are not listed: {}",
            inventory.unrecorded_extensions.len(),
            inventory.unrecorded_extensions.join(", ")
        )
        .unwrap_or_default();
    }
    DiagnosticEvent {
        rule: Some(format!("{VULN_RULE_PREFIX}/no-advisory-coverage")),
        path: Some(lock_rel.to_owned()),
        ..DiagnosticEvent::new(Severity::Info, "vuln", message)
    }
}

pub(crate) fn package_ref(
    name: &str,
    version: &str,
    fixed: Option<Vec<String>>,
    license: Option<&str>,
) -> Option<PackageRef> {
    let valid = !name.is_empty()
        && !version.is_empty()
        && fixed.iter().flatten().all(|item| !item.is_empty())
        && license.is_none_or(|text| !text.is_empty());
    valid.then(|| PackageRef {
        name: name.to_owned(),
        version: version.to_owned(),
        fixed,
        license: license.map(str::to_owned),
    })
}
