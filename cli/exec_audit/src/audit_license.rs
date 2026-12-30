use alloc::collections::BTreeSet;
use dx_error::DxError;
use dx_error::Location;
use dx_error::code::ErrorCode;
use dx_error::stdio::counted;
use dx_lockfiles::cargo;

use crate::audit_accept::LicenseCandidate;
use crate::audit_bazel_licenses::{ModuleLicenses, ModuleSources, in_target_deps};
use crate::audit_error::{entry_problem, joined};
use crate::audit_families::LicenseResult;
use crate::audit_locks::jsr_packages;
use crate::audit_locks::unrecorded_note;
use crate::audit_locks::{
    AuditTarget, LockPaths, bazel_inputs_for_configured, lock_folder, lock_texts_for_configured,
    npm_registries, package_ref, parse_locked_for_configured,
};
use crate::audit_thresholds::{load_license_policy, meets_audit_threshold, tier_for_roots};
use crate::audit_uncovered::FoundFiles;
use alloc::collections::BTreeMap;
use core::mem;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::ResolvedSet;
use dx_audit::AuditFamily;
use dx_audit::license_expr;
use dx_audit::license_expr::IdClass;
use dx_audit::license_expr::Tier;
use dx_audit::license_notice;
use dx_audit::license_notice::NoticeInput;
use dx_audit::license_policy;
use dx_audit::license_policy::LicenseFinding;
use dx_audit::license_policy::LicenseInventory;
use dx_audit::license_policy::LicensePolicy;
use dx_audit::license_policy::PolicyProblem;
use dx_audit::locks;
use dx_audit::locks::BAZEL_SET;
use dx_audit::locks::BazelInput;
use dx_audit::locks::LicensedPackage;
use dx_audit::outcome::FamilyStatus;
use dx_audit::vuln::LockedPackage;
use dx_output::{DiagnosticEvent, Severity, Threshold};
use dx_path::host::Os;
use dx_plan::plan;
use dx_plan::resolve::QueryRunner;
use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;

type Policy = LicensePolicy;
type Ecosystem = dependency_sets::Ecosystem;
type Licensed = LicensedPackage;

type CrateKey = (String, String);

pub(super) struct CrateLicenseBuild<'input> {
    pub bazel_options: &'input [String],
    pub excludes: &'input [String],
    pub list_all: bool,
    pub nonce: u64,
    pub registry_manifests: &'input locks::RegistryManifests<'input>,
    pub offline: bool,
    pub pid: u32,
    pub queries: &'input dyn QueryRunner,
    pub runner: &'input dyn dx_process::Runner,
    pub startup: &'input [String],
    pub temp_dir: &'input Path,
}

impl CrateLicenseBuild<'_> {
    fn module_sources(&self) -> ModuleSources<'_> {
        ModuleSources {
            bazel_options: self.bazel_options,
            offline: self.offline,
            queries: self.queries,
            startup: self.startup,
        }
    }

    fn licenses(
        &self,
        workspace: &Path,
        labels: &[String],
    ) -> (BTreeMap<CrateKey, String>, Option<String>) {
        let bep = self
            .temp_dir
            .join(format!("dx-crate-licenses-{}-{}.bin", self.pid, self.nonce));
        let built = plan::crate_licenses_argv(
            labels,
            self.bazel_options,
            &bep.to_string_lossy(),
            self.offline,
            self.startup,
        )
        .and_then(|argv| {
            self.runner
                .run(&argv, workspace, &[])
                .map_err(|error| DxError::infra(error.to_string()))
        });
        let outputs = dx_exec_core::common::collect_targets(
            &bep,
            plan::CRATE_LICENSES_OUTPUT_GROUP,
            workspace,
        );
        let _removed = fs::remove_file(&bep);
        let found: BTreeMap<CrateKey, String> = outputs
            .iter()
            .flatten()
            .flat_map(|target| &target.artifacts)
            .filter_map(|artifact| {
                locks::cargo_env_license(&String::from_utf8_lossy(&artifact.bytes))
            })
            .collect();
        let problem = match (built, outputs) {
            (Err(error), _) | (_, Err(error)) => Some(error.message().to_owned()),
            (Ok(status), Ok(_)) if status.code != Some(0) => {
                Some(format!("bazel build of the crate licenses {status}"))
            }
            (Ok(_), Ok(_)) => None,
        };
        (
            found,
            problem.map(|detail| format!("failed to read crate licenses through Bazel: {detail}")),
        )
    }

    fn licenses_together(&self, workspace: &Path, sets: &mut [LockedSet]) {
        let mut wanted: BTreeMap<CrateKey, cargo::Package> = BTreeMap::new();
        let mut labels: BTreeSet<String> = BTreeSet::new();
        let mut sharing: Vec<&mut CargoLicenses> = Vec::new();
        for crates in sets.iter_mut().filter_map(|set| set.cargo.as_mut()) {
            let missing = crates.missing();
            let own_labels = crates.labels(&missing);
            let conflicts = missing.iter().any(|(key, package)| {
                wanted
                    .get(key)
                    .is_some_and(|other| !same_contents(other, package))
            });
            if own_labels.is_empty() || conflicts {
                continue;
            }
            wanted.extend(missing);
            labels.extend(own_labels);
            sharing.push(crates);
        }
        if sharing.len() < 2 {
            return;
        }
        let (found, problem) = self.licenses(workspace, &labels.into_iter().collect::<Vec<_>>());
        if problem.is_none() {
            for crates in sharing {
                crates.fill_built(&found);
            }
        }
    }
}

fn same_contents(left: &cargo::Package, right: &cargo::Package) -> bool {
    (&left.source, &left.revision, &left.checksum)
        == (&right.source, &right.revision, &right.checksum)
}

struct LockedSet {
    cargo: Option<CargoLicenses>,
    gem_locks: Vec<(String, String)>,
    hub_locks: Vec<String>,
    locked: Vec<LockedPackage>,
    npm_locks: Vec<locks::NpmLock>,
    paths: LockPaths,
    unchecked_jsr: usize,
}

impl LockedSet {
    fn read(workspace: &Path, target: &AuditTarget<'_>, policy: &Policy) -> Result<Self, DxError> {
        let set = target.set;
        let locks =
            lock_texts_for_configured(workspace, set).map_err(|error| DxError::from(&error))?;
        let (locked, paths) = parse_locked_for_configured(workspace, target, &locks)
            .map_err(|error| DxError::from(&error))?;
        let cargo = (set.ecosystem == Ecosystem::Cargo)
            .then(|| CargoLicenses::read(workspace, set, &locks, &locked, &policy.inventory));
        let hub_locks = hub_lock_texts(workspace, set, &locks)?;
        let unchecked_jsr =
            jsr_packages(set.ecosystem, &locks).map_err(|error| DxError::from(&error))?;
        let mut npm_locks = Vec::new();
        let mut gem_locks = Vec::new();
        let npm_format = match set.ecosystem {
            Ecosystem::Deno => Some(locks::NpmFormat::Deno),
            Ecosystem::Npm => Some(locks::NpmFormat::Pnpm),
            _ => None,
        };
        if let Some(format) = npm_format {
            for (rel, text) in locks {
                let registries = npm_registries(workspace, lock_folder(&rel))
                    .map_err(|error| DxError::from(&error))?;
                npm_locks.push(locks::NpmLock {
                    format,
                    registries,
                    text,
                });
            }
        } else if set.ecosystem == Ecosystem::Ruby {
            gem_locks = locks;
        }
        Ok(Self {
            cargo,
            gem_locks,
            hub_locks,
            locked,
            npm_locks,
            paths,
            unchecked_jsr,
        })
    }
}

fn hub_lock_texts(
    workspace: &Path,
    set: &ResolvedSet,
    locks: &[(String, String)],
) -> Result<Vec<String>, DxError> {
    if !matches!(set.ecosystem, Ecosystem::Composer | Ecosystem::Cpan) {
        return Ok(Vec::new());
    }
    let Some(lock) = dx_families::hub(set.ecosystem.name()).and_then(|hub| hub.lock.as_deref())
    else {
        return Ok(Vec::new());
    };
    let mut texts = Vec::new();
    for (rel, _) in locks {
        let path = match lock_folder(rel) {
            "" => lock.to_owned(),
            folder => format!("{folder}/{lock}"),
        };
        match fs::read_to_string(workspace.join(&path)) {
            Ok(text) => texts.push(text),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                return Err(DxError::failure(format!("cannot read {path}: {error}")));
            }
        }
    }
    Ok(texts)
}

#[derive(Default)]
struct Collected {
    bazel_fallback: Option<String>,
    bazel_lock_of: BTreeMap<(String, String), String>,
    bazel_seen: BTreeSet<(String, String)>,
    incomplete: Vec<DxError>,
    tool_only: BTreeSet<(String, String)>,
    unjudged: BTreeSet<String>,
    licensed_all: Vec<Licensed>,
    licensed_seen: BTreeSet<[String; 4]>,
    lock_paths: BTreeMap<String, LockPaths>,
    notes: Vec<DiagnosticEvent>,
    notice_present: BTreeMap<(String, String, String), bool>,
    unread_packages: BTreeSet<String>,
    unread_path: Option<String>,
}

impl Collected {
    fn note_unread(&mut self, unread: Vec<String>, path: &str) {
        if !unread.is_empty() {
            self.unread_path = self.unread_path.take().or_else(|| Some(path.to_owned()));
            self.unread_packages.extend(unread);
        }
    }

    fn unread_note(&self, offline: bool) -> Option<DiagnosticEvent> {
        let path = self.unread_path.clone()?;
        let names = self
            .unread_packages
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let message = if offline {
            format!(
                "no tarball of {names} is in the repository cache, so its license is not known; run without --offline or add an [[inventory]] entry"
            )
        } else {
            format!("could not read the registry manifest of {names}, so its license is not known")
        };
        Some(DiagnosticEvent {
            rule: Some("license/unread-packages".to_owned()),
            path: Some(path),
            ..DiagnosticEvent::new(Severity::Info, "license", message)
        })
    }

    fn add_bazel(
        &mut self,
        workspace: &Path,
        set: &ResolvedSet,
        policy: &Policy,
        tier: Tier,
        build: &CrateLicenseBuild<'_>,
    ) {
        let (inventory, lock_rel) = match bazel_inputs_for_configured(workspace, set) {
            Err(error) => {
                self.note_incomplete(set, DxError::from(&error));
                return;
            }
            Ok(found) => found,
        };
        let listed = locks::merge_platform_variants(&inventory.inputs);
        let shipped = self.shipped_modules(workspace, set, &inventory.inputs, policy, tier, build);
        let locked: Vec<LockedPackage> = listed.iter().map(BazelInput::locked).collect();
        let mut licensed = locks::inventory_licenses(&locked, &policy.inventory, BAZEL_SET);
        let modules = build
            .module_sources()
            .licenses(workspace, &listed)
            .unwrap_or_else(|error| {
                self.note_incomplete(set, error);
                ModuleLicenses::default()
            });
        let mut fresh: Vec<Licensed> = Vec::new();
        let mut built_with: Vec<String> = Vec::new();
        for (probe, entry) in locked.iter().zip(&mut licensed) {
            let key = (entry.name.clone(), entry.version.clone());
            let module = modules.found.get(&key);
            let found = module.and_then(|module| {
                module.license.as_ref().or_else(|| {
                    module
                        .candidates
                        .iter()
                        .find(|id| license_class(policy, BAZEL_SET, id) == IdClass::Blocked)
                })
            });
            if entry.license == "UNKNOWN"
                && let Some(license) = found
            {
                entry.license.clone_from(license);
            }
            self.notice_present.extend([(
                (entry.set.clone(), entry.name.clone(), entry.version.clone()),
                locks::inventory_text_present(probe, &policy.inventory)
                    || module.is_some_and(|module| module.has_text),
            )]);
            if self.bazel_seen.insert(key.clone()) {
                if shipped
                    .as_ref()
                    .is_some_and(|linked| !linked.contains(&key))
                {
                    built_with.push(format!(
                        "{}@{} {}",
                        entry.name, entry.version, entry.license
                    ));
                    self.tool_only.extend([key.clone()]);
                }
                self.bazel_lock_of.extend([(key, lock_rel.clone())]);
                fresh.push(entry.clone());
            }
        }
        if !built_with.is_empty() {
            self.notes.push(DiagnosticEvent {
                rule: Some("license/internal-modules".to_owned()),
                path: Some(lock_rel.clone()),
                ..DiagnosticEvent::new(
                    Severity::Info,
                    "license",
                    format!(
                        "judged as internal, because no target depends on them outside the build tools: {}",
                        built_with.join(", ")
                    ),
                )
            });
        }
        if !modules.unread.is_empty() {
            self.notes.push(DiagnosticEvent {
                rule: Some("license/unread-modules".to_owned()),
                path: Some(lock_rel.clone()),
                ..DiagnosticEvent::new(
                    Severity::Info,
                    "license",
                    format!(
                        "could not read the source of {}, so its license is not detected",
                        modules.unread.join(", ")
                    ),
                )
            });
        }
        if let Some(note) = unrecorded_note(&inventory, &lock_rel) {
            self.notes.push(DiagnosticEvent {
                rule: Some("license/unlisted-repos".to_owned()),
                path: Some(lock_rel.clone()),
                ..DiagnosticEvent::new(Severity::Info, "license", note)
            });
        }
        self.bazel_fallback = self.bazel_fallback.take().or(Some(lock_rel));
        self.licensed_all.extend(fresh);
    }

    fn shipped_modules(
        &mut self,
        workspace: &Path,
        set: &ResolvedSet,
        inputs: &[BazelInput],
        policy: &Policy,
        tier: Tier,
        build: &CrateLicenseBuild<'_>,
    ) -> Option<BTreeSet<(String, String)>> {
        if tier == Tier::Internal {
            return None;
        }
        let left_out: Vec<String> = build
            .excludes
            .iter()
            .chain(&policy.distribution.internal)
            .cloned()
            .collect();
        match build
            .module_sources()
            .target_dep_repositories(workspace, &left_out)
        {
            Ok(repositories) => Some(
                locks::merge_platform_variants(&in_target_deps(inputs, &repositories))
                    .into_iter()
                    .map(|input| (input.name, input.version))
                    .collect(),
            ),
            Err(error) => {
                self.note_incomplete(set, error);
                None
            }
        }
    }

    fn add_locked(
        &mut self,
        workspace: &Path,
        target: &AuditTarget<'_>,
        locked_set: LockedSet,
        policy: &Policy,
        build: &CrateLicenseBuild<'_>,
    ) {
        let set = target.set;
        let ecosystem = set.ecosystem.name();
        let LockedSet {
            cargo,
            gem_locks,
            hub_locks,
            unchecked_jsr,
            locked,
            npm_locks,
            paths,
        } = locked_set;
        let mut with_text: BTreeSet<CrateKey> = BTreeSet::new();
        let licensed = if let Some(crates) = cargo {
            let (licensed, texts, problems) = crates.finish(workspace, build);
            with_text = texts;
            for problem in problems {
                self.note_incomplete(set, problem);
            }
            licensed
        } else {
            let mut licensed = locks::inventory_licenses(&locked, &policy.inventory, ecosystem);
            if !gem_locks.is_empty() {
                let caches = repository_caches(workspace);
                let unread = locks::fill_gem_licenses(
                    &mut licensed,
                    &gem_locks,
                    &caches,
                    (!build.offline).then_some(build.registry_manifests),
                );
                self.note_unread(unread, &paths.fallback);
                with_text = locks::gems_with_text(&gem_locks, &caches);
            }
            if !hub_locks.is_empty() {
                let caches = repository_caches(workspace);
                match locks::fill_archive_licenses(&mut licensed, &hub_locks, &caches) {
                    Ok(texts) => with_text = texts,
                    Err(error) => self.note_incomplete(set, DxError::failure(error)),
                }
            }
            if !npm_locks.is_empty() {
                with_text =
                    locks::npm_packages_with_text(&npm_locks, &repository_caches(workspace));
                let unread = locks::fill_npm_licenses(
                    &mut licensed,
                    &npm_locks,
                    &repository_caches(workspace),
                    (!build.offline).then_some(build.registry_manifests),
                );
                self.note_unread(unread, &paths.fallback);
            }
            licensed
        };
        if unchecked_jsr > 0 {
            self.notes.push(DiagnosticEvent {
                rule: Some("license/unchecked-jsr".to_owned()),
                path: Some(paths.fallback.clone()),
                ..DiagnosticEvent::new(
                    Severity::Info,
                    "license",
                    format!(
                        "not checked: jsr, {}",
                        counted(unchecked_jsr, "package", "packages")
                    ),
                )
            });
        }
        let entry = self
            .lock_paths
            .entry(ecosystem.to_owned())
            .or_insert_with(|| LockPaths {
                by_package: BTreeMap::new(),
                fallback: paths.fallback.clone(),
            });
        let mut merged = paths.by_package;
        merged.append(&mut entry.by_package);
        entry.by_package = merged;
        for item in licensed {
            let probe =
                LockedPackage::new(item.set.clone(), item.name.clone(), item.version.clone());
            if !self.licensed_seen.insert([
                item.set.clone(),
                item.name.clone(),
                item.version.clone(),
                item.license.clone(),
            ]) {
                continue;
            }
            self.notice_present.extend([(
                (item.set.clone(), item.name.clone(), item.version.clone()),
                locks::inventory_text_present(&probe, &policy.inventory)
                    || with_text.contains(&(item.name.clone(), item.version.clone())),
            )]);
            self.licensed_all.push(item);
        }
    }

    fn collect(
        workspace: &Path,
        sets: &[AuditTarget<'_>],
        policy: &Policy,
        tier: Tier,
        build: &CrateLicenseBuild<'_>,
    ) -> Self {
        let mut collected = Self::default();
        let mut unread: BTreeMap<usize, DxError> = BTreeMap::new();
        let mut read_at: Vec<usize> = Vec::new();
        let mut read: Vec<LockedSet> = Vec::new();
        for (index, target) in sets.iter().enumerate() {
            if target.set.ecosystem == Ecosystem::Bazel {
                continue;
            }
            match LockedSet::read(workspace, target, policy) {
                Err(error) => unread.extend([(index, error)]),
                Ok(locked_set) => {
                    read_at.push(index);
                    read.push(locked_set);
                }
            }
        }
        build.licenses_together(workspace, &mut read);
        let mut locked_sets: BTreeMap<usize, LockedSet> = read_at.into_iter().zip(read).collect();
        for (index, target) in sets.iter().enumerate() {
            let set = target.set;
            if let Some(error) = set.unread.as_ref() {
                collected.note_incomplete(set, DxError::from(error));
            }
            if set.ecosystem == Ecosystem::Bazel {
                collected.add_bazel(workspace, set, policy, tier, build);
            } else if let Some(locked_set) = locked_sets.remove(&index) {
                collected.add_locked(workspace, target, locked_set, policy, build);
            } else if let Some(error) = unread.remove(&index) {
                collected.note_incomplete(set, error);
            }
        }
        if let Some(fallback) = collected.bazel_fallback.take() {
            let paths = LockPaths {
                by_package: mem::take(&mut collected.bazel_lock_of),
                fallback,
            };
            collected.lock_paths.extend([(BAZEL_SET.to_owned(), paths)]);
        }
        collected.licensed_all.sort_by(|left, right| {
            (&left.set, &left.name, &left.version).cmp(&(&right.set, &right.name, &right.version))
        });
        collected
    }
    fn note_incomplete(&mut self, set: &ResolvedSet, error: DxError) {
        self.unjudged
            .extend([set.name.clone(), family_of(set).to_owned()]);
        self.incomplete
            .push(error.with_context(format!("failed to assess {}", set.name)));
    }
}

struct Evaluation {
    candidates: Vec<LicenseCandidate>,
    diagnostics: Vec<DiagnosticEvent>,
}

fn incomplete_result(error: &DxError) -> LicenseResult {
    LicenseResult {
        candidates: Vec::new(),
        code: ErrorCode::AuditFailed,
        detail: error.message().to_owned(),
        diagnostics: Vec::new(),
        location: error.location().cloned(),
        status: FamilyStatus::Incomplete,
        unchecked: None,
    }
}

fn policy_problem(policy: &Policy) -> Option<DxError> {
    let error = policy
        .tables
        .validate()
        .err()
        .or_else(|| {
            policy
                .families
                .iter()
                .find_map(|adjustment| policy.tables.validate_family(adjustment).err())
        })
        .or_else(|| {
            policy
                .inventory
                .iter()
                .find_map(|entry| license_policy::validate_license_inventory(entry).err())
        })?;
    Some(
        DxError::failure(format!("invalid license policy: {error}"))
            .with_location(Some(Location::new("license.toml"))),
    )
}

fn finding_of(licensed: &Licensed) -> LicenseFinding {
    LicenseFinding {
        license: licensed.license.clone(),
        package: licensed.name.clone(),
        family: licensed.set.clone(),
        version: licensed.version.clone(),
    }
}

fn license_class(policy: &Policy, family: &str, id: &str) -> IdClass {
    let deprecated = id.strip_suffix("-only");
    let listed = |table: &BTreeSet<String>| {
        table.contains(id) || deprecated.is_some_and(|alias| table.contains(alias))
    };
    if listed(&policy.tables.blocked) {
        return IdClass::Blocked;
    }
    if listed(&policy.tables.allow) {
        return IdClass::Allow;
    }
    if listed(&policy.tables.review) {
        return IdClass::Review;
    }
    if listed(&policy.tables.deny) {
        return IdClass::Deny;
    }
    for adjustment in &policy.families {
        if adjustment.family == family && listed(&adjustment.review) {
            return IdClass::Review;
        }
    }
    if listed(&policy.tables.permissive) {
        return IdClass::Allow;
    }
    IdClass::Unlisted
}

const fn tier_label(tier: Tier) -> &'static str {
    match tier {
        Tier::Distributed => "distributed",
        Tier::Internal => "internal",
    }
}

fn license_diagnostic(
    licensed: &Licensed,
    lock_path: &str,
    rule: String,
    verdict: &str,
    tier: Tier,
) -> DiagnosticEvent {
    DiagnosticEvent {
        rule: Some(rule),
        path: Some(lock_path.to_owned()),
        package: package_ref(
            &licensed.name,
            &licensed.version,
            None,
            Some(&licensed.license),
        ),
        ..DiagnosticEvent::new(
            Severity::Error,
            "license",
            format!(
                "{}@{} license {} {verdict} in {}",
                licensed.name,
                licensed.version,
                licensed.license,
                tier_label(tier)
            ),
        )
    }
}

fn evaluate_licenses(
    policy: &Policy,
    collected: &Collected,
    tier: Tier,
    fail_on: Threshold,
    today: &str,
) -> Evaluation {
    let mut evaluation = Evaluation {
        candidates: Vec::new(),
        diagnostics: Vec::new(),
    };
    for licensed in &collected.licensed_all {
        let tool_only = licensed.set == BAZEL_SET
            && collected
                .tool_only
                .contains(&(licensed.name.clone(), licensed.version.clone()));
        let tier = if tool_only { Tier::Internal } else { tier };
        let lookup = |id: &str| license_class(policy, &licensed.set, id);
        let finding = finding_of(licensed);
        let approved_hit = policy.exceptions.iter().any(|exception| {
            license_policy::validate_license_exception(exception, today).is_ok()
                && license_policy::license_exception_covers(exception, &finding)
        });
        let approved = |_: &str| -> bool { approved_hit };
        let outcome = license_expr::evaluate_license(&licensed.license, tier, &lookup, &approved);
        let fails = license_expr::fails_in_tier(outcome, tier);
        let level = if fails { "error" } else { "info" };
        let text_present = collected
            .notice_present
            .get(&(
                licensed.set.clone(),
                licensed.name.clone(),
                licensed.version.clone(),
            ))
            .copied()
            .unwrap_or(false);
        let notice_input = NoticeInput {
            license: licensed.license.clone(),
            package: licensed.name.clone(),
            text_present,
        };
        let notice_outcome = license_notice::evaluate_notice(&notice_input, tier, &approved);
        let notice_fails = license_notice::notice_fails(notice_outcome, tier);
        if fails || approved_hit {
            evaluation.candidates.push(LicenseCandidate {
                license: finding.license,
                package: finding.package,
                family: finding.family,
                version: finding.version,
            });
        }
        let lock_path = collected
            .lock_paths
            .get(&licensed.set)
            .map_or("unknown lockfile", |paths| {
                paths.of(&licensed.name, &licensed.version)
            });
        if fails && meets_audit_threshold(level, fail_on) {
            evaluation.diagnostics.push(license_diagnostic(
                licensed,
                lock_path,
                format!("license/{}", licensed.license),
                "denied",
                tier,
            ));
        }
        if notice_fails && meets_audit_threshold("error", fail_on) {
            evaluation.diagnostics.push(license_diagnostic(
                licensed,
                lock_path,
                "license/missing-notice-text".to_owned(),
                "missing-notice-text",
                tier,
            ));
        }
    }
    evaluation
}

fn family_of(set: &ResolvedSet) -> &'static str {
    if set.ecosystem == Ecosystem::Bazel {
        BAZEL_SET
    } else {
        set.ecosystem.name()
    }
}

fn exception_problems(
    policy: &Policy,
    sets: &[AuditTarget<'_>],
    collected: &Collected,
    today: &str,
) -> Vec<DxError> {
    let mut selected: BTreeSet<&str> = BTreeSet::new();
    for target in sets {
        selected.extend([target.name(), family_of(target.set)]);
    }
    let mut problems: Vec<DxError> = Vec::new();
    for exception in &policy.exceptions {
        let problem = |error: &PolicyProblem| {
            entry_problem(
                "license.toml",
                exception.line,
                &exception.entry_label(),
                error,
            )
        };
        if let Err(error) = license_policy::validate_license_exception(exception, today) {
            problems.push(problem(&error));
            continue;
        }
        if !selected.contains(exception.family.as_str())
            || collected.unjudged.contains(&exception.family)
        {
            continue;
        }
        let refs: Vec<LicenseFinding> = collected.licensed_all.iter().map(finding_of).collect();
        if let Err(error) = license_policy::check_applies(exception, &refs) {
            problems.push(problem(&error));
        }
    }
    problems
}

pub(super) fn run_license(
    workspace: &Path,
    sets: &[AuditTarget<'_>],
    found: &FoundFiles,
    roots: &[String],
    fail_on: Threshold,
    today: &str,
    build: &CrateLicenseBuild<'_>,
) -> LicenseResult {
    let policy = match load_license_policy(workspace) {
        Err(error) => return incomplete_result(&DxError::from(&error)),
        Ok(policy) => policy,
    };
    if let Some(error) = policy_problem(&policy) {
        return incomplete_result(&error);
    }
    let tier = tier_for_roots(&policy, roots);
    let mut collected = Collected::collect(workspace, sets, &policy, tier, build);
    let Evaluation {
        candidates,
        mut diagnostics,
    } = evaluate_licenses(&policy, &collected, tier, fail_on, today);
    let finding_count = diagnostics.len();
    diagnostics.append(&mut collected.notes);
    diagnostics.extend(collected.unread_note(build.offline));
    let uncovered_count = found.uncovered.len();
    diagnostics.extend(
        found
            .uncovered
            .iter()
            .map(|item| item.diagnostic(AuditFamily::License)),
    );
    let stale = exception_problems(&policy, sets, &collected, today);
    let mut problems = mem::take(&mut collected.incomplete);
    problems.extend(found.broken.iter().cloned());
    problems.extend(stale);
    let incomplete = joined(&problems);
    let status = if incomplete.is_some() {
        FamilyStatus::Incomplete
    } else if finding_count > 0 || uncovered_count > 0 {
        FamilyStatus::Findings
    } else {
        FamilyStatus::Clean
    };
    let base_detail = match incomplete {
        Some(ref error) => error.message().to_owned(),
        None if uncovered_count > 0 => format!(
            "{}, {}",
            counted(finding_count, "license finding", "license findings"),
            counted(
                uncovered_count,
                "uncovered file or hub",
                "uncovered files or hubs"
            )
        ),
        None if finding_count > 0 => counted(finding_count, "license finding", "license findings"),
        None => "clean".to_owned(),
    };
    LicenseResult {
        candidates,
        code: ErrorCode::AuditFailed,
        detail: found
            .unchecked
            .detail(&base_detail, status == FamilyStatus::Clean, build.list_all),
        diagnostics,
        location: incomplete.and_then(|error| error.location().cloned()),
        status,
        unchecked: found.unchecked.note(),
    }
}

fn repository_caches(workspace: &Path) -> Vec<PathBuf> {
    dx_process::rc::repository_caches(
        &|name| env::var(name).ok(),
        workspace,
        &|path| fs::read_to_string(path).ok(),
        dx_process::rc::current().read_user_rc,
        &[],
        Os::host(),
    )
}

struct CargoLicenses {
    built: bool,
    caches: Vec<PathBuf>,
    hub: Option<String>,
    licensed: Vec<LicensedPackage>,
    problems: Vec<DxError>,
    sourced: BTreeMap<CrateKey, cargo::Package>,
}

impl CargoLicenses {
    fn read(
        workspace: &Path,
        set: &ResolvedSet,
        locks: &[(String, String)],
        locked: &[LockedPackage],
        inventory: &[LicenseInventory],
    ) -> Self {
        let mut problems: Vec<DxError> = Vec::new();
        let hub = dependency_sets::cargo_fetch_repository(workspace, set).unwrap_or_else(|error| {
            problems.push(DxError::from(&error));
            None
        });
        let sourced = sourced_crates(locks).unwrap_or_else(|problem| {
            problems.push(DxError::failure(problem));
            BTreeMap::new()
        });
        let mut crates = Self {
            built: false,
            caches: repository_caches(workspace),
            hub,
            licensed: locks::inventory_licenses(locked, inventory, "cargo"),
            problems,
            sourced,
        };
        crates.fill_cached();
        crates
    }

    fn missing(&self) -> BTreeMap<CrateKey, cargo::Package> {
        self.licensed
            .iter()
            .filter(|entry| entry.license == "UNKNOWN")
            .filter_map(|entry| {
                self.sourced
                    .get_key_value(&(entry.name.clone(), entry.version.clone()))
            })
            .map(|(key, package)| (key.clone(), package.clone()))
            .collect()
    }

    fn labels(&self, crates: &BTreeMap<CrateKey, cargo::Package>) -> Vec<String> {
        self.hub
            .iter()
            .flat_map(|hub| {
                crates
                    .keys()
                    .map(move |(name, version)| format!("@{hub}//{name}-{version}"))
            })
            .collect()
    }

    fn fill_cached(&mut self) {
        fill_cached_licenses(&mut self.licensed, &self.sourced, &self.caches);
    }

    fn fill_built(&mut self, found: &BTreeMap<CrateKey, String>) {
        for entry in self
            .licensed
            .iter_mut()
            .filter(|entry| entry.license == "UNKNOWN")
        {
            let key = (entry.name.clone(), entry.version.clone());
            if let Some(license) = found.get(&key).filter(|_| self.sourced.contains_key(&key)) {
                entry.license.clone_from(license);
            }
        }
        self.fill_cached();
        self.built = true;
    }

    fn finish(
        mut self,
        workspace: &Path,
        build: &CrateLicenseBuild<'_>,
    ) -> (Vec<LicensedPackage>, BTreeSet<CrateKey>, Vec<DxError>) {
        if !self.built {
            let labels = self.labels(&self.missing());
            if !labels.is_empty() {
                let (found, problem) = build.licenses(workspace, &labels);
                self.fill_built(&found);
                self.problems.extend(problem.map(DxError::failure));
            }
        }
        let with_text = self
            .sourced
            .iter()
            .filter(|(_, package)| {
                package
                    .checksum
                    .as_deref()
                    .is_some_and(|checksum| locks::cargo_cached_text(&self.caches, checksum))
            })
            .map(|(key, _)| key.clone())
            .collect();
        (self.licensed, with_text, self.problems)
    }
}

fn sourced_crates(
    locks: &[(String, String)],
) -> Result<BTreeMap<CrateKey, cargo::Package>, String> {
    let mut sourced = BTreeMap::new();
    for (rel, text) in locks {
        let packages = cargo::packages(text).map_err(|error| format!("{rel}: {error}"))?;
        sourced.extend(
            packages
                .into_iter()
                .filter(|package| package.source.is_some())
                .map(|package| ((package.name.clone(), package.version.clone()), package)),
        );
    }
    Ok(sourced)
}

fn fill_cached_licenses(
    licensed: &mut [LicensedPackage],
    sourced: &BTreeMap<CrateKey, cargo::Package>,
    caches: &[PathBuf],
) {
    for entry in licensed
        .iter_mut()
        .filter(|entry| entry.license == "UNKNOWN")
    {
        if let Some(license) = sourced
            .get(&(entry.name.clone(), entry.version.clone()))
            .and_then(|package| package.checksum.as_deref())
            .and_then(|checksum| {
                locks::cargo_cached_license(caches, checksum, &entry.name, &entry.version)
            })
        {
            entry.license = license;
        }
    }
}
