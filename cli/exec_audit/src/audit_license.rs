use alloc::collections::BTreeSet;
use dx_error::stdio::counted;

use crate::audit_accept::LicenseCandidate;
use crate::audit_families::LicenseResult;
use crate::audit_locks::{
    AuditTarget, LockPaths, bazel_inputs_for_configured, lock_texts_for_configured, package_ref,
    parse_locked_for_configured,
};
use crate::audit_thresholds::{
    coverage_detail, load_license_policy, meets_audit_threshold, tier_for_roots,
};
use alloc::collections::BTreeMap;
use core::fmt::Display;
use core::mem;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::ResolvedSet;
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
use dx_exec_core::common::CODE_AUDIT_FAILED;
use dx_output::{DiagnosticEvent, Severity, Threshold};
use dx_path::host::Os;
use dx_plan::plan;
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
    pub nonce: u64,
    pub offline: bool,
    pub pid: u32,
    pub runner: &'input dyn dx_process::Runner,
    pub startup: &'input [String],
    pub temp_dir: &'input Path,
}

impl CrateLicenseBuild<'_> {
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
                .map_err(|error| dx_error::DxError::infra(error.to_string()))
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
    incomplete: Option<String>,
    licensed_all: Vec<Licensed>,
    lock_paths: BTreeMap<String, LockPaths>,
    notice_present: BTreeMap<(String, String, String), bool>,
}

impl Collected {
    fn add_bazel(&mut self, workspace: &Path, set: &ResolvedSet, policy: &Policy) {
        let (inventory, lock_rel) = match bazel_inputs_for_configured(workspace, set) {
            Err(error) => {
                self.note_incomplete(&set.name, &error);
                return;
            }
            Ok(found) => found,
        };
        let locked: Vec<LockedPackage> = inventory.inputs.iter().map(BazelInput::locked).collect();
        let licensed = locks::inventory_licenses(&locked, &policy.inventory, BAZEL_SET);
        let mut fresh: Vec<Licensed> = Vec::new();
        for (probe, entry) in locked.iter().zip(&licensed) {
            self.notice_present.extend([(
                (entry.set.clone(), entry.name.clone(), entry.version.clone()),
                locks::inventory_text_present(probe, &policy.inventory),
            )]);
            let key = (entry.name.clone(), entry.version.clone());
            if self.bazel_seen.insert(key.clone()) {
                self.bazel_lock_of.extend([(key, lock_rel.clone())]);
                fresh.push(entry.clone());
            }
        }
        self.bazel_fallback = self.bazel_fallback.take().or(Some(lock_rel));
        self.licensed_all.extend(fresh);
    }

    fn add_locked(
        &mut self,
        workspace: &Path,
        set: &ResolvedSet,
        policy: &Policy,
        build: &CrateLicenseBuild<'_>,
    ) {
        let ecosystem = set.ecosystem.name();
        let parsed = lock_texts_for_configured(workspace, set).and_then(|locks| {
            parse_locked_for_configured(set, &locks).map(|parsed| (locks, parsed))
        });
        let (locks, (locked, paths)) = match parsed {
            Err(error) => {
                self.note_incomplete(&set.name, &error);
                return;
            }
            Ok(found) => found,
        };
        let licensed = match set.ecosystem {
            Ecosystem::Npm => configured_npm_licenses(&locks, &locked, &policy.inventory),
            Ecosystem::Cargo => {
                let hub = dependency_sets::cargo_fetch_repository(workspace, set);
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
                    self.note_incomplete(&set.name, &problem);
                }
                licensed
            }
            Ecosystem::Uv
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
            | Ecosystem::Bicep => locks::inventory_licenses(&locked, &policy.inventory, ecosystem),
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
            let key = (item.set.clone(), item.name.clone(), item.version.clone());
            if self.notice_present.contains_key(&key) {
                continue;
            }
            self.notice_present.extend([(
                key,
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
            let AuditTarget::Configured(set) = *target;
            if let Some(error) = set.unread.as_ref() {
                collected.note_incomplete(&set.name, error);
            }
            match (
                set.ecosystem == Ecosystem::Bazel,
                set.ecosystem.license_audit(),
            ) {
                (true, _) => collected.add_bazel(workspace, set, policy),
                (false, true) => collected.add_locked(workspace, set, policy, build),
                (false, false) => {
                    if let Err(error) = lock_texts_for_configured(workspace, set) {
                        collected.note_incomplete(target.name(), &error);
                    }
                }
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
    fn note_incomplete(&mut self, name: &str, error: &dyn Display) {
        if self.incomplete.is_none() {
            self.incomplete = Some(format!("failed to assess {name}: {error}"));
        }
    }
}

struct Evaluation {
    candidates: Vec<LicenseCandidate>,
    diagnostics: Vec<DiagnosticEvent>,
}

const fn incomplete_result(detail: String) -> LicenseResult {
    LicenseResult {
        candidates: Vec::new(),
        code: CODE_AUDIT_FAILED,
        detail,
        diagnostics: Vec::new(),
        licensed: Vec::new(),
        status: FamilyStatus::Incomplete,
    }
}

fn policy_problem(policy: &Policy) -> Option<String> {
    let error = policy
        .tables
        .validate()
        .err()
        .or_else(|| {
            policy
                .sets
                .iter()
                .find_map(|adjustment| policy.tables.validate_set(adjustment).err())
        })
        .or_else(|| {
            policy
                .inventory
                .iter()
                .find_map(|entry| license_policy::validate_license_inventory(entry).err())
        })?;
    Some(format!("invalid license policy: {error}"))
}

fn finding_of(licensed: &Licensed) -> LicenseFinding {
    LicenseFinding {
        license: licensed.license.clone(),
        package: licensed.name.clone(),
        set: licensed.set.clone(),
        version: licensed.version.clone(),
    }
}

fn license_class(policy: &Policy, set: &str, id: &str) -> IdClass {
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
    for adjustment in &policy.sets {
        if adjustment.set == set && adjustment.review.contains(id) {
            return IdClass::Review;
        }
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
                set: finding.set,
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
) -> Vec<String> {
    let mut selected_sets: BTreeSet<&str> = BTreeSet::new();
    for target in sets {
        selected_sets.extend([target.name()]);
        let AuditTarget::Configured(set) = *target;
        match (
            set.ecosystem == Ecosystem::Bazel,
            set.ecosystem.license_audit(),
        ) {
            (true, _) => selected_sets.extend([BAZEL_SET]),
            (false, true) => selected_sets.extend([set.ecosystem.name()]),
            (false, false) => {}
        }
    }
    let mut problems: Vec<String> = Vec::new();
    for exception in &policy.exceptions {
        let problem = |error: &PolicyProblem| {
            format!(
                "license.toml:{}: {}: {error}",
                exception.line,
                exception.entry_label()
            )
        };
        if let Err(error) = license_policy::validate_license_exception(exception, today) {
            problems.push(problem(&error));
            continue;
        }
        if !selected_sets.contains(exception.set.as_str()) {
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
    roots: &[String],
    fail_on: Threshold,
    today: &str,
    build: &CrateLicenseBuild<'_>,
) -> LicenseResult {
    let policy = match load_license_policy(workspace) {
        Err(error) => return incomplete_result(error.to_string()),
        Ok(policy) => policy,
    };
    if let Some(detail) = policy_problem(&policy) {
        return incomplete_result(detail);
    }
    let tier = tier_for_roots(&policy, roots);
    let uncovered: Vec<&str> = sets
        .iter()
        .filter(|target| !target.lock_covered())
        .map(AuditTarget::name)
        .collect();
    let mut collected = Collected::collect(workspace, sets, &policy, build);
    let Evaluation {
        candidates,
        diagnostics,
    } = evaluate_licenses(&policy, &collected, tier, fail_on, today);
    let finding_count = diagnostics.len();
    let problems = exception_problems(&policy, sets, &collected.licensed_all, today);
    if !problems.is_empty() {
        collected.incomplete = Some(problems.join("\n"));
    }
    let status = if collected.incomplete.is_some() {
        FamilyStatus::Incomplete
    } else if finding_count > 0 {
        FamilyStatus::Findings
    } else {
        FamilyStatus::Clean
    };
    let base_detail = collected.incomplete.take().unwrap_or_else(|| {
        if finding_count > 0 {
            counted(finding_count, "license finding", "license findings")
        } else {
            "clean".to_owned()
        }
    });
    LicenseResult {
        candidates,
        code: CODE_AUDIT_FAILED,
        detail: coverage_detail(base_detail, &uncovered),
        diagnostics,
        licensed: collected.licensed_all,
        status,
    }
}

fn repository_caches(workspace: &Path) -> Vec<PathBuf> {
    dx_process::rc::repository_caches(
        &|name| env::var(name).ok(),
        workspace,
        &|path| fs::read_to_string(path).ok(),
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
    let sourced: BTreeMap<CrateKey, Option<String>> = locks
        .iter()
        .filter_map(|(_, text)| locks::cargo_lock_graph(text).ok())
        .flatten()
        .filter(|entry| entry.source.is_some())
        .map(|entry| ((entry.name, entry.version), entry.checksum))
        .collect();
    let mut licensed = locks::inventory_licenses(locked, inventory, "cargo");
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

fn configured_npm_licenses(
    locks: &[(String, String)],
    locked: &[LockedPackage],
    inventory: &[LicenseInventory],
) -> Vec<LicensedPackage> {
    let mut licensed = locks
        .iter()
        .find(|entry| entry.0.rsplit('/').next() == Some("package-lock.json"))
        .map_or_else(
            || locks::unknown_licenses(locked, "npm"),
            |entry| locks::npm_licenses(&entry.1, locked),
        );
    let inventoried: BTreeMap<(String, String), String> =
        locks::inventory_licenses(locked, inventory, "npm")
            .into_iter()
            .map(|entry| ((entry.name, entry.version), entry.license))
            .collect();
    for entry in &mut licensed {
        if let Some(license) = inventoried.get(&(entry.name.clone(), entry.version.clone()))
            && license != "UNKNOWN"
        {
            entry.license.clone_from(license);
        }
    }
    licensed
}
