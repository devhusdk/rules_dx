use alloc::collections::BTreeSet;
use dx_error::DxError;
use dx_error::Location;
use dx_error::code::ErrorCode;
use dx_error::stdio::counted;
use dx_lockfiles::cargo;

use crate::audit_accept::LicenseCandidate;
use crate::audit_bazel_licenses::{ModuleLicenses, ModuleSources};
use crate::audit_error::{entry_problem, joined};
use crate::audit_families::LicenseResult;
use crate::audit_locks::unrecorded_note;
use crate::audit_locks::{
    AuditTarget, LockPaths, bazel_inputs_for_configured, lock_texts_for_configured, package_ref,
    parse_locked_for_configured,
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
use std::path::Path;
use std::path::PathBuf;

type Policy = LicensePolicy;
type Ecosystem = dependency_sets::Ecosystem;
type Licensed = LicensedPackage;

type CrateKey = (String, String);

pub(super) struct CrateLicenseBuild<'input> {
    pub bazel_options: &'input [String],
    pub list_all: bool,
    pub nonce: u64,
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
        hub: &str,
        crates: &[CrateKey],
    ) -> (BTreeMap<CrateKey, String>, Option<String>) {
        let labels: Vec<String> = crates
            .iter()
            .map(|(name, version)| format!("@{hub}//{name}-{version}"))
            .collect();
        let bep = self
            .temp_dir
            .join(format!("dx-crate-licenses-{}-{}.bin", self.pid, self.nonce));
        let built = plan::crate_licenses_argv(
            &labels,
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
            (Ok(status), Ok(_)) if status.code != Some(0) => Some(format!(
                "bazel build of the crate licenses exited with {}",
                status
                    .code
                    .map_or_else(|| "a signal".to_owned(), |code| code.to_string())
            )),
            (Ok(_), Ok(_)) => None,
        };
        (
            found,
            problem.map(|detail| format!("failed to read crate licenses through Bazel: {detail}")),
        )
    }
}

#[derive(Default)]
struct Collected {
    bazel_fallback: Option<String>,
    bazel_lock_of: BTreeMap<(String, String), String>,
    bazel_seen: BTreeSet<(String, String)>,
    incomplete: Option<DxError>,
    licensed_all: Vec<Licensed>,
    licensed_seen: BTreeSet<[String; 4]>,
    lock_paths: BTreeMap<String, LockPaths>,
    notes: Vec<DiagnosticEvent>,
    notice_present: BTreeMap<(String, String, String), bool>,
}

impl Collected {
    fn add_bazel(
        &mut self,
        workspace: &Path,
        set: &ResolvedSet,
        policy: &Policy,
        build: &CrateLicenseBuild<'_>,
    ) {
        let (inventory, lock_rel) = match bazel_inputs_for_configured(workspace, set) {
            Err(error) => {
                self.note_incomplete(&set.name, DxError::from(&error));
                return;
            }
            Ok(found) => found,
        };
        let locked: Vec<LockedPackage> = inventory.inputs.iter().map(BazelInput::locked).collect();
        let mut licensed = locks::inventory_licenses(&locked, &policy.inventory, BAZEL_SET);
        let modules = build
            .module_sources()
            .licenses(workspace, &inventory.inputs)
            .unwrap_or_else(|error| {
                self.note_incomplete(&set.name, error);
                ModuleLicenses::default()
            });
        let mut fresh: Vec<Licensed> = Vec::new();
        for (probe, entry) in locked.iter().zip(&mut licensed) {
            let key = (entry.name.clone(), entry.version.clone());
            let module = modules.found.get(&key);
            if entry.license == "UNKNOWN"
                && let Some(license) = module.and_then(|module| module.license.as_ref())
            {
                entry.license.clone_from(license);
            }
            self.notice_present.extend([(
                (entry.set.clone(), entry.name.clone(), entry.version.clone()),
                locks::inventory_text_present(probe, &policy.inventory)
                    || module.is_some_and(|module| module.has_text),
            )]);
            if self.bazel_seen.insert(key.clone()) {
                self.bazel_lock_of.extend([(key, lock_rel.clone())]);
                fresh.push(entry.clone());
            }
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

    fn add_locked(
        &mut self,
        workspace: &Path,
        target: &AuditTarget<'_>,
        policy: &Policy,
        build: &CrateLicenseBuild<'_>,
    ) {
        let set = target.set;
        let ecosystem = set.ecosystem.name();
        let parsed = lock_texts_for_configured(workspace, set).and_then(|locks| {
            parse_locked_for_configured(workspace, target, &locks).map(|parsed| (locks, parsed))
        });
        let (locks, (locked, paths)) = match parsed {
            Err(error) => {
                self.note_incomplete(&set.name, DxError::from(&error));
                return;
            }
            Ok(found) => found,
        };
        let licensed = match set.ecosystem {
            Ecosystem::Cargo => {
                let hub = match dependency_sets::cargo_fetch_repository(workspace, set) {
                    Ok(hub) => hub,
                    Err(error) => {
                        self.note_incomplete(&set.name, DxError::from(&error));
                        None
                    }
                };
                let (licensed, problem) = configured_cargo_licenses(
                    &locks,
                    &locked,
                    &policy.inventory,
                    &repository_caches(workspace),
                    |crates| match hub.as_deref() {
                        Some(hub) => build.licenses(workspace, hub, crates),
                        None => (BTreeMap::new(), None),
                    },
                );
                if let Some(problem) = problem {
                    self.note_incomplete(&set.name, DxError::failure(problem));
                }
                licensed
            }
            Ecosystem::Uv
            | Ecosystem::Npm
            | Ecosystem::Apt
            | Ecosystem::Bazel
            | Ecosystem::Ruby
            | Ecosystem::PowerShell
            | Ecosystem::Maven
            | Ecosystem::Nuget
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
            | Ecosystem::Bicep
            | Ecosystem::Terraform => {
                locks::inventory_licenses(&locked, &policy.inventory, ecosystem)
            }
        };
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
                locks::inventory_text_present(&probe, &policy.inventory),
            )]);
            self.licensed_all.push(item);
        }
    }

    fn collect(
        workspace: &Path,
        sets: &[AuditTarget<'_>],
        policy: &Policy,
        build: &CrateLicenseBuild<'_>,
    ) -> Self {
        let mut collected = Self::default();
        for target in sets {
            let set = target.set;
            if let Some(error) = set.unread.as_ref() {
                collected.note_incomplete(&set.name, DxError::from(error));
            }
            if set.ecosystem == Ecosystem::Bazel {
                collected.add_bazel(workspace, set, policy, build);
            } else {
                collected.add_locked(workspace, target, policy, build);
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
    fn note_incomplete(&mut self, name: &str, error: DxError) {
        if self.incomplete.is_none() {
            self.incomplete = Some(error.with_context(format!("failed to assess {name}")));
        }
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
        licensed: Vec::new(),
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
    if policy.tables.blocked.contains(id) {
        return IdClass::Blocked;
    }
    if policy.tables.allow.contains(id) {
        return IdClass::Allow;
    }
    if policy.tables.review.contains(id) {
        return IdClass::Review;
    }
    if policy.tables.deny.contains(id) {
        return IdClass::Deny;
    }
    for adjustment in &policy.families {
        if adjustment.family == family && adjustment.review.contains(id) {
            return IdClass::Review;
        }
    }
    if policy.tables.permissive.contains(id) {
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

fn exception_problems(
    policy: &Policy,
    sets: &[AuditTarget<'_>],
    licensed_all: &[Licensed],
    today: &str,
) -> Vec<DxError> {
    let mut selected: BTreeSet<&str> = BTreeSet::new();
    for target in sets {
        let set = target.set;
        let family = if set.ecosystem == Ecosystem::Bazel {
            BAZEL_SET
        } else {
            set.ecosystem.name()
        };
        selected.extend([target.name(), family]);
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
        if !selected.contains(exception.family.as_str()) {
            continue;
        }
        let refs: Vec<LicenseFinding> = licensed_all.iter().map(finding_of).collect();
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
    let mut collected = Collected::collect(workspace, sets, &policy, build);
    let Evaluation {
        candidates,
        mut diagnostics,
    } = evaluate_licenses(&policy, &collected, tier, fail_on, today);
    let finding_count = diagnostics.len();
    diagnostics.append(&mut collected.notes);
    let uncovered_count = found.uncovered.len();
    diagnostics.extend(
        found
            .uncovered
            .iter()
            .map(|item| item.diagnostic(AuditFamily::License)),
    );
    let problems: Vec<DxError> = found
        .broken
        .iter()
        .cloned()
        .chain(exception_problems(
            &policy,
            sets,
            &collected.licensed_all,
            today,
        ))
        .collect();
    let incomplete = joined(&problems).or_else(|| collected.incomplete.take());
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
        licensed: collected.licensed_all,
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

fn configured_cargo_licenses(
    locks: &[(String, String)],
    locked: &[LockedPackage],
    inventory: &[LicenseInventory],
    caches: &[PathBuf],
    built: impl FnOnce(&[CrateKey]) -> (BTreeMap<CrateKey, String>, Option<String>),
) -> (Vec<LicensedPackage>, Option<String>) {
    let mut licensed = locks::inventory_licenses(locked, inventory, "cargo");
    let mut sourced: BTreeMap<CrateKey, Option<String>> = BTreeMap::new();
    for (rel, text) in locks {
        match cargo::packages(text) {
            Ok(packages) => sourced.extend(
                packages
                    .into_iter()
                    .filter(|package| package.source.is_some())
                    .map(|package| ((package.name, package.version), package.checksum)),
            ),
            Err(error) => return (licensed, Some(format!("{rel}: {error}"))),
        }
    }
    fill_cached_licenses(&mut licensed, &sourced, caches);
    let missing: Vec<CrateKey> = licensed
        .iter()
        .filter(|entry| entry.license == "UNKNOWN")
        .map(|entry| (entry.name.clone(), entry.version.clone()))
        .filter(|key| sourced.contains_key(key))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if missing.is_empty() {
        return (licensed, None);
    }
    let (found, problem) = built(&missing);
    for entry in licensed
        .iter_mut()
        .filter(|entry| entry.license == "UNKNOWN")
    {
        if let Some(license) = found.get(&(entry.name.clone(), entry.version.clone())) {
            entry.license.clone_from(license);
        }
    }
    fill_cached_licenses(&mut licensed, &sourced, caches);
    (licensed, problem)
}

fn fill_cached_licenses(
    licensed: &mut [LicensedPackage],
    sourced: &BTreeMap<CrateKey, Option<String>>,
    caches: &[PathBuf],
) {
    for entry in licensed
        .iter_mut()
        .filter(|entry| entry.license == "UNKNOWN")
    {
        if let Some(license) = sourced
            .get(&(entry.name.clone(), entry.version.clone()))
            .and_then(Option::as_deref)
            .and_then(|checksum| {
                locks::cargo_cached_license(caches, checksum, &entry.name, &entry.version)
            })
        {
            entry.license = license;
        }
    }
}
