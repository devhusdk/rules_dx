//! Crate root.
#![deny(
    clippy::indexing_slicing,
    clippy::let_underscore_must_use,
    clippy::string_slice,
    clippy::wildcard_enum_match_arm
)]
extern crate alloc;

mod advisory_live;

#[cfg(test)]
#[path = "audit_tests.rs"]
mod tests;

mod audit_accept;
mod audit_cyclonedx;
mod audit_images;
mod audit_license;
mod audit_spdx;
mod audit_uncovered;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use dx_audit::secrets;
use dx_audit::secrets::CONFIG_FILE_NAME;
use dx_error::DxError;
use dx_exec_core::common::{
    CODE_AUDIT_ACCEPTED, CODE_AUDIT_FAILED, CODE_INVALID_ARGUMENTS, CODE_INVALID_RESULT,
    CODE_OFFLINE_REQUIRED, Env, audit_clean_code, check_stdout_write, emit_built, emit_event,
    frozen_summary, offline_summary, pre_exec, report_dx_error, report_failed, text_finding,
    write_report_document,
};
use dx_exec_reports::pinned_tool::QueryBazel;
use dx_output::{
    DiagnosticEvent, FindingRecord, FinishedCounts, NoticeEvent, OutputMode, PackageRef, Severity,
    Threshold, command_finished, command_started, diagnostic_event, error_event, notice_event,
    report_event,
};
use dx_plan::args::{Command, Invocation};
use dx_plan::reports::{Destination, plan_reports};
use dx_plan::resolve::QueryRunner;
use std::io::Write;
use std::path::{Path, PathBuf};

use dx_exec_core::audit_policy::{PolicyError, read_policy_text};

pub use advisory_live::load_advisories;
use audit_accept::{Acceptance, LicenseCandidate, VulnCandidate, accept_license, accept_security};
use audit_license::run_license;
use core::mem;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::DependencySet;
use dx_adopt::dependency_sets::Ecosystem;
use dx_adopt::dependency_sets::Registry;
use dx_adopt::dependency_sets::ResolvedSet;
use dx_adopt::dependency_sets::STACK_LOCK;
use dx_audit::advisory;
use dx_audit::advisory::CODE_ADVISORY_REFRESH_FAILED;
use dx_audit::backend;
use dx_audit::backend::BackendPlan;
use dx_audit::exception;
use dx_audit::exception::RiskException;
use dx_audit::exception::SecurityPolicy;
use dx_audit::exception::SecurityProblem;
use dx_audit::license_expr::Tier;
use dx_audit::license_policy;
use dx_audit::license_policy::LicensePolicy;
use dx_audit::license_policy::PolicyProblem;
use dx_audit::locks;
use dx_audit::locks::BazelInventory;
use dx_audit::locks::LicensedPackage;
use dx_audit::outcome;
use dx_audit::outcome::AuditReport;
use dx_audit::outcome::FamilyOutcome;
use dx_audit::outcome::FamilyStatus;
use dx_audit::secrets::SecretFinding;
use dx_audit::vuln;
use dx_audit::vuln::Advisory;
use dx_audit::vuln::AdvisoryKind;
use dx_audit::vuln::LockedPackage;
use dx_audit::vuln::Unassessed;
use dx_audit::vuln::VULN_RULE_PREFIX;
use dx_audit::vuln::VulnFinding;
use dx_config::conventions;
use dx_exec_core::audit_policy;
use dx_plan::reports;
use dx_plan::reports::PlannedReport;
use dx_plan::resolve::exclude;
use dx_process_core::capture;
use std::env;
use std::fs;
use std::io::Error;
use std::io::ErrorKind;
use std::path;

/// Audit error.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AuditError {
    /// Advisory fetch.
    #[error("advisory_refresh_failed: could not fetch the {family} advisories for {set}: {detail}")]
    AdvisoryFetch {
        /// Set.
        set: String,
        /// Family.
        family: String,
        /// Detail.
        detail: String,
    },
    /// Advisory parse.
    #[error("advisory_refresh_failed: could not obtain current advisory data for {set}: {detail}")]
    AdvisoryParse {
        /// Set.
        set: String,
        /// Detail.
        detail: String,
    },
    #[error(
        "advisory_refresh_failed: could not obtain current advisory data for {set}: unsupported set"
    )]
    /// Advisory unsupported.
    AdvisoryUnsupported {
        /// Set.
        set: String,
    },
    #[error(
        "advisory_refresh_failed: could not obtain current advisory data for {set}: {rel} is not valid UTF-8"
    )]
    /// Advisory utf8.
    AdvisoryUtf8 {
        /// Set.
        set: String,
        /// Rel.
        rel: String,
    },
    /// Hub.
    #[error(transparent)]
    Hub(#[from] dx_adopt::AdoptError),
    /// License invalid.
    #[error("invalid license.toml: {error}")]
    LicenseInvalid {
        /// Error.
        #[source]
        error: PolicyProblem,
    },
    /// Lock missing.
    #[error("could not read {rel}: no such file")]
    LockMissing {
        /// Rel.
        rel: String,
    },
    /// Lock parse.
    #[error("could not parse {rel}: {detail}")]
    LockParse {
        /// Rel.
        rel: String,
        /// Detail.
        detail: String,
    },
    /// Str.
    #[error("dependency set {set} has no lock dx can read; expected {expected}")]
    LockUnsupported {
        /// Set.
        set: String,
        /// Expected.
        expected: &'static str,
    },
    /// No owning set.
    #[error("no owning dependency set for {scope:?}; audited sets: {sets}")]
    NoOwningSet {
        /// Scope.
        scope: String,
        /// Sets.
        sets: String,
    },
    /// Not utf8.
    #[error("could not read {rel}: not valid UTF-8")]
    NotUtf8 {
        /// Rel.
        rel: String,
    },
    #[error(
        "offline_required: no advisory data on disk for {set}: {detail} (run once without --offline to download it)"
    )]
    /// Offline required.
    OfflineRequired {
        /// Set.
        set: String,
        /// Detail.
        detail: String,
    },
    /// Read.
    #[error("could not read {rel}: {error}")]
    Read {
        /// Rel.
        rel: String,
        /// Error.
        #[source]
        error: Error,
    },
    /// Security invalid.
    #[error(transparent)]
    SecurityInvalid(SecurityProblem),
}

impl From<PolicyError> for AuditError {
    #[inline]
    fn from(source: PolicyError) -> Self {
        match source {
            PolicyError::Read { rel, error } => Self::Read { rel, error },
            PolicyError::NotUtf8 { rel } => Self::NotUtf8 { rel },
            PolicyError::SecurityInvalid(problem) => Self::SecurityInvalid(problem),
        }
    }
}

impl AuditError {
    /// Code.
    #[inline]
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match *self {
            Self::AdvisoryUnsupported { set: _ }
            | Self::AdvisoryUtf8 { set: _, rel: _ }
            | Self::AdvisoryParse { set: _, detail: _ }
            | Self::AdvisoryFetch {
                set: _,
                family: _,
                detail: _,
            } => CODE_ADVISORY_REFRESH_FAILED,
            Self::OfflineRequired { set: _, detail: _ } => CODE_OFFLINE_REQUIRED,
            Self::NoOwningSet { scope: _, sets: _ }
            | Self::Read { rel: _, error: _ }
            | Self::NotUtf8 { rel: _ }
            | Self::LockMissing { rel: _ }
            | Self::LockParse { rel: _, detail: _ }
            | Self::LockUnsupported {
                set: _,
                expected: _,
            }
            | Self::LicenseInvalid { error: _ }
            | Self::SecurityInvalid(_)
            | Self::Hub(_) => CODE_AUDIT_FAILED,
        }
    }
}

impl From<&AuditError> for DxError {
    #[inline]
    fn from(audit_error: &AuditError) -> Self {
        let message = audit_error.to_string();
        match *audit_error {
            AuditError::Read { ref error, rel: _ } => Self::from_io(message, error),
            AuditError::AdvisoryFetch {
                set: _,
                family: _,
                detail: _,
            }
            | AuditError::OfflineRequired { set: _, detail: _ } => Self::infra(message),
            AuditError::NoOwningSet { scope: _, sets: _ }
            | AuditError::NotUtf8 { rel: _ }
            | AuditError::AdvisoryUnsupported { set: _ }
            | AuditError::AdvisoryUtf8 { set: _, rel: _ }
            | AuditError::AdvisoryParse { set: _, detail: _ }
            | AuditError::LockMissing { rel: _ }
            | AuditError::LockParse { rel: _, detail: _ }
            | AuditError::LockUnsupported {
                set: _,
                expected: _,
            }
            | AuditError::LicenseInvalid { error: _ }
            | AuditError::SecurityInvalid(_)
            | AuditError::Hub(_) => Self::failure(message),
        }
    }
}

pub(crate) enum AuditTarget<'input> {
    Configured(&'input ResolvedSet),
}

impl AuditTarget<'_> {
    pub(crate) fn advisory_covered(&self) -> bool {
        match *self {
            AuditTarget::Configured(set) => set.ecosystem.advisory_family().is_some(),
        }
    }

    fn ecosystem_name(&self) -> &str {
        match *self {
            AuditTarget::Configured(set) => set.ecosystem.name(),
        }
    }

    pub(crate) const fn lock_covered(&self) -> bool {
        match *self {
            AuditTarget::Configured(_) => true,
        }
    }
    pub(crate) const fn name(&self) -> &str {
        match *self {
            AuditTarget::Configured(set) => set.name.as_str(),
        }
    }
}

#[derive(Clone, Debug)]
struct LockPaths {
    by_package: BTreeMap<(String, String), String>,
    fallback: String,
}

impl LockPaths {
    fn of(&self, name: &str, version: &str) -> &str {
        self.by_package
            .get(&(name.to_owned(), version.to_owned()))
            .map_or(self.fallback.as_str(), |rel| rel.as_str())
    }
}

type ExpectedLock = Option<(&'static str, Option<&'static str>)>;

struct SecurityResult {
    candidates: Vec<VulnCandidate>,
    code: &'static str,
    detail: String,
    diagnostics: Vec<DiagnosticEvent>,
    status: FamilyStatus,
    uncovered_sets: Vec<String>,
}

struct LicenseResult {
    candidates: Vec<LicenseCandidate>,
    code: &'static str,
    detail: String,
    diagnostics: Vec<DiagnosticEvent>,
    licensed: Vec<LicensedPackage>,
    status: FamilyStatus,
}

type SecretsOutcome = (Vec<SecretFinding>, Option<String>, Vec<DiagnosticEvent>);

#[derive(Clone, Copy)]
struct SecurityInputs<'input> {
    bazel_options: &'input [String],
    excludes: &'input [String],
    fail_on: Threshold,
    nonce: u64,
    offline: bool,
    pid: u32,
    query_runner: &'input dyn QueryRunner,
    runner: &'input dyn dx_process::Runner,
    scopes: &'input [String],
    sets: &'input [AuditTarget<'input>],
    startup: &'input [String],
    temp_dir: &'input Path,
    today: &'input str,
    unowned: &'input [audit_uncovered::UnownedLock],
    workspace: &'input Path,
}

struct Assessable {
    advisories: Vec<Advisory>,
    exception_set: String,
    label: String,
    lock_paths: LockPaths,
    packages: Vec<LockedPackage>,
}

struct PolicyChecks<'input> {
    accepted_uncovered: Vec<&'input str>,
    live_exceptions: Vec<&'input RiskException>,
    problems: Vec<String>,
}

#[derive(Clone, Copy)]
struct TargetCtx<'input> {
    accepted_uncovered: &'input [&'input str],
    live_exceptions: &'input [&'input RiskException],
    offline: bool,
    policy: &'input SecurityPolicy,
    today: &'input str,
    workspace: &'input Path,
}

struct SecurityAcc {
    candidates: Vec<VulnCandidate>,
    diagnostics: Vec<DiagnosticEvent>,
    incomplete: Option<String>,
    incomplete_code: &'static str,
    unassessed: Vec<Unassessed>,
    vuln_findings: Vec<VulnFinding>,
}

impl<'input> SecurityInputs<'input> {
    fn bazel(&self) -> QueryBazel<'input> {
        QueryBazel {
            query_runner: self.query_runner,
            workspace: self.workspace,
            startup: self.startup,
        }
    }

    fn images(
        &self,
        bazel: &QueryBazel<'_>,
        policy: &SecurityPolicy,
        exceptions: &[&RiskException],
    ) -> audit_images::ImagesResult {
        audit_images::run_images(&audit_images::ImagesInputs {
            workspace: self.workspace,
            runner: self.runner,
            bazel,
            temp_dir: self.temp_dir,
            pid: self.pid,
            nonce: self.nonce,
            scopes: self.scopes,
            excludes: self.excludes,
            policy,
            exceptions,
            fail_on: self.fail_on,
            today: self.today,
            offline: self.offline,
            bazel_options: self.bazel_options,
        })
    }

    fn secrets(&self, bazel: &QueryBazel<'_>) -> SecretsOutcome {
        run_secrets(
            self.workspace,
            self.runner,
            self.query_runner,
            bazel,
            self.temp_dir,
            self.pid,
            self.nonce,
            self.offline,
        )
    }
}

struct AuditInputs<'input> {
    effective: &'input [String],
    excludes: &'input [String],
    nonce: u64,
    pid: u32,
    query_runner: &'input dyn QueryRunner,
    runner: &'input dyn dx_process::Runner,
    sets: &'input [AuditTarget<'input>],
    temp_dir: &'input Path,
    today: &'input str,
    unowned: &'input [audit_uncovered::UnownedLock],
    workspace: &'input Path,
}

#[derive(Default)]
struct FamilyRun {
    accepted: Option<Result<Vec<String>, DxError>>,
    any_incomplete: bool,
    diagnostics: Vec<DiagnosticEvent>,
    family_codes: BTreeMap<String, &'static str>,
    family_messages: BTreeMap<String, String>,
    licensed: Vec<LicensedPackage>,
    outcomes: Vec<FamilyOutcome>,
    sarif_tools: BTreeSet<String>,
}

impl FamilyRun {
    fn record(
        &mut self,
        family: dx_audit::AuditFamily,
        status: FamilyStatus,
        detail: String,
        code: &'static str,
    ) {
        if status == FamilyStatus::Incomplete {
            self.any_incomplete = true;
        }
        self.family_messages
            .extend([(family.as_str().to_owned(), detail)]);
        self.family_codes
            .extend([(family.as_str().to_owned(), code)]);
        self.outcomes.push(FamilyOutcome { family, status });
    }
}

struct ReportCtx<'input> {
    effective: &'input [String],
    invocation: &'input Invocation,
    run: &'input FamilyRun,
    sarif_complete: bool,
    today: &'input str,
    verbose: bool,
    workspace: &'input Path,
}

struct AuditSummary<'input> {
    complete: bool,
    counts: [u64; 3],
    effective: &'input [String],
    exit: i32,
    invocation: &'input Invocation,
    report: &'input AuditReport,
    run: &'input FamilyRun,
    verbose: bool,
}

impl AuditSummary<'_> {
    fn failure_code(&self, family_name: &str) -> &'static str {
        self.run
            .family_codes
            .get(family_name)
            .copied()
            .unwrap_or(CODE_AUDIT_FAILED)
    }
    fn message(&self, family_name: &str, fallback: &str) -> String {
        self.run
            .family_messages
            .get(family_name)
            .cloned()
            .unwrap_or_else(|| fallback.to_owned())
    }
}

struct LoadedAudit {
    configured_sets: Vec<ResolvedSet>,
    excludes: Vec<String>,
    unowned: Vec<audit_uncovered::UnownedLock>,
}

#[derive(Clone, Copy)]
struct OutputFlags {
    stdout_report: bool,
    verbose: bool,
}

fn set_package(set: &DependencySet) -> String {
    match dependency_sets::manifest_dir(&set.manifests).as_str() {
        "." => "//:all".to_owned(),
        dir => format!("//{dir}:all"),
    }
}

/// Resolve configured audit sets.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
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
                .is_some_and(|set| exclude::covered(excludes, &set_package(set)));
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

fn no_dependency_sets() -> String {
    let cargo = Ecosystem::Cargo;
    format!(
        "no dependency sets: this workspace declares no hubs in MODULE.bazel. Add one, for example:\n\ncrate = use_extension(\"@rules_rust//crate_universe:extensions.bzl\", \"crate\")\ncrate.from_cargo(\n    name = \"crates\",\n    cargo_lockfile = \"//:{}\",\n    manifests = [\"//:{}\"],\n)",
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

fn parse_one_lock(
    ecosystem: Ecosystem,
    rel: &str,
    text: &str,
) -> Result<Vec<LockedPackage>, AuditError> {
    match ecosystem {
        Ecosystem::Uv => locks::parse_uv_lock(text),
        Ecosystem::Npm => match rel.rsplit('/').next() {
            Some("package-lock.json") => locks::parse_package_lock(text),
            Some("yarn.lock") => locks::parse_yarn_lock(text),
            _ => locks::parse_pnpm_lock(text),
        },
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
        Ecosystem::Hex => locks::parse_hex_lock(text),
        Ecosystem::Fpm => locks::parse_fpm_lock(text),
        Ecosystem::Zig | Ecosystem::Bazel | Ecosystem::Ansible | Ecosystem::Bicep => Ok(Vec::new()),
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
        Ecosystem::PowerShell => locks::parse_psgallery_lock(text),
        Ecosystem::LuaRocks => match rel.rsplit('/').next() {
            Some(name) if name == dependency_sets::luarocks_lock()? => {
                locks::parse_luarocks_lock(text)
            }
            _ => Ok(Vec::new()),
        },
        Ecosystem::Go => locks::go_locked_packages(text),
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
        detail: detail.to_string(),
    })
}

fn parse_locked_for_configured(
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
        let mut packages = parse_one_lock(set.ecosystem, rel, text)?;
        let mut fresh: BTreeMap<(String, String), String> = packages
            .iter()
            .rev()
            .map(|package| ((package.name.clone(), package.version.clone()), rel.clone()))
            .collect();
        fresh.append(&mut by_package);
        by_package = fresh;
        all.append(&mut packages);
    }
    all.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    all.dedup_by(|later, earlier| earlier.name == later.name && earlier.version == later.version);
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

fn lock_texts_for_configured(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<Vec<(String, String)>, AuditError> {
    let mut out = Vec::new();
    let files = if set.ecosystem == Ecosystem::Go {
        &set.manifests
    } else {
        &set.locks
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

pub(crate) fn bazel_inputs_for_configured(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<(BazelInventory, String), AuditError> {
    let find = |files: &[String], suffix: &str, what: &str| -> Result<String, AuditError> {
        files
            .iter()
            .find(|rel| rel.rsplit('/').next() == Some(suffix))
            .cloned()
            .ok_or_else(|| AuditError::LockParse {
                rel: set.name.clone(),
                detail: format!("dependency set {} declares no {what}", set.name),
            })
    };
    let module_rel = find(&set.manifests, "MODULE.bazel", "MODULE.bazel manifest")?;
    let lock_rel = find(&set.locks, "MODULE.bazel.lock", "MODULE.bazel.lock lock")?;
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
    let read_include = |label: &str| -> Result<String, DxError> {
        let rel = dx_module_bazel::include_rel(module_dir, label).map_err(DxError::failure)?;
        read_workspace_text(workspace, &rel)
            .map_err(|error| DxError::failure(format!("cannot read included {label}: {error}")))
    };
    let inventory =
        locks::parse_bazel_inputs(&module_text, &lock_text, &read_include).map_err(|detail| {
            AuditError::LockParse {
                rel: lock_rel.clone(),
                detail: detail.to_string(),
            }
        })?;
    Ok((inventory, lock_rel))
}

fn bazel_coverage_diagnostic(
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

fn package_ref(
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

/// Load license policy.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load_license_policy(workspace: &Path) -> Result<LicensePolicy, AuditError> {
    let text = read_policy_text(workspace, "license.toml")?;
    license_policy::load_licenses(text.as_deref())
        .map_err(|error| AuditError::LicenseInvalid { error })
}

/// Tier for roots.
#[inline]
#[must_use]
pub fn tier_for_roots(policy: &LicensePolicy, roots: &[String]) -> Tier {
    use dx_audit::license_expr::Tier;
    for root in roots {
        if policy.distribution.tier_of(root) == Tier::Distributed {
            return Tier::Distributed;
        }
    }
    Tier::Internal
}

fn severity_for_level(level: &str) -> Severity {
    match level {
        "warning" => Severity::Warning,
        "info" => Severity::Info,
        _ => Severity::Error,
    }
}

fn meets_audit_threshold(level: &str, fail_on: Threshold) -> bool {
    let severity = severity_for_level(level);
    dx_output::meets_threshold(severity, fail_on)
}

fn coverage_detail(base: String, uncovered: &[&str]) -> String {
    if uncovered.is_empty() {
        return base;
    }
    format!("{base}; no advisory coverage for {}", uncovered.join(", "))
}

fn gitleaks_path(
    runner: &dyn dx_process::Runner,
    bazel: &dyn dx_tool_resolve::Bazel,
    offline: bool,
) -> Result<PathBuf, DxError> {
    use dx_audit::secrets::{TOOL_ENV_VAR, TOOL_LABEL, resolve_command};
    use dx_exec_reports::pinned_tool::{PinnedTool, PinnedToolError, resolve_pinned};
    let tool = PinnedTool {
        var: TOOL_ENV_VAR,
        label: TOOL_LABEL,
    };
    resolve_pinned(runner, bazel, &tool, offline).map_err(|error| match error {
        PinnedToolError::Invalid => DxError::failure(format!(
            "secrets auditor unavailable: {TOOL_ENV_VAR} must be an absolute path to the pinned {TOOL_LABEL} artifact; ambient PATH lookup is rejected; set it with: {}",
            resolve_command()
        )),
        PinnedToolError::Unresolved { detail } => DxError::failure(format!(
            "secrets auditor unavailable: could not resolve {TOOL_LABEL} through Bazel ({detail}); ambient PATH lookup is rejected; set {TOOL_ENV_VAR} with: {}",
            resolve_command()
        )),
    })
}

/// Excluded dirs.
#[inline]
#[must_use]
pub fn excluded_dirs(excludes: &[String]) -> Vec<String> {
    excludes
        .iter()
        .filter_map(|pattern| conventions::recursive_dir(pattern))
        .map(|dir| format!("{dir}/"))
        .collect()
}

fn scoped_secrets_config(
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    temp_dir: &Path,
    pid: u32,
    nonce: u64,
) -> Result<String, DxError> {
    use dx_audit::secrets::{
        BASE_CONFIG_PATH, IGNORED_QUERY, ignored_path_patterns, parse_ignored, scoped_config,
    };
    let mut argv = vec![capture::git_program().to_string_lossy().into_owned()];
    argv.extend(IGNORED_QUERY.iter().map(ToString::to_string));
    let mut ignored = match query_runner.run_query(&argv, workspace) {
        Ok(result) if result.code == Some(0i32) => parse_ignored(&result.stdout),
        _ => Vec::new(),
    };
    let excludes = exclude::load(workspace).map_err(|error| DxError::failure(error.to_string()))?;
    ignored.extend(excluded_dirs(&excludes));
    let patterns = ignored_path_patterns(&ignored);
    let base = workspace.join(BASE_CONFIG_PATH);
    if !base.is_file() {
        return Err(DxError::failure(format!(
            "{BASE_CONFIG_PATH} is missing; run `dx generate` to render it"
        )));
    }
    let base_abs = path::absolute(&base).unwrap_or(base);
    let user_path = workspace.join(CONFIG_FILE_NAME);
    let user = if user_path.is_file() {
        Some(fs::read_to_string(&user_path).map_err(|error| {
            DxError::from_io(format!("cannot read {CONFIG_FILE_NAME}: {error}"), &error)
        })?)
    } else {
        None
    };
    let text = scoped_config(user.as_deref(), &patterns, &base_abs.to_string_lossy())?;
    let path = temp_dir.join(format!("audit-gitleaks-{pid}-{nonce}.toml"));
    dx_atomic_fs::write_scratch(&path, text.as_bytes()).map_err(|error| {
        DxError::from_io(
            format!("failed to write secrets scan config: {error}"),
            &error,
        )
    })?;
    let absolute = path::absolute(&path).unwrap_or(path);
    Ok(absolute.to_string_lossy().into_owned())
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a distinct input"
)]
/// Run secrets.
#[inline]
pub fn run_secrets(
    workspace: &Path,
    runner: &dyn dx_process::Runner,
    query_runner: &dyn QueryRunner,
    bazel: &dyn dx_tool_resolve::Bazel,
    temp_dir: &Path,
    pid: u32,
    nonce: u64,
    offline: bool,
) -> (Vec<SecretFinding>, Option<String>, Vec<DiagnosticEvent>) {
    let report_file: PathBuf = temp_dir.join(format!("audit-gitleaks-{pid}-{nonce}.sarif"));
    let report_arg = report_file.to_string_lossy().into_owned();
    let committed = workspace
        .join(CONFIG_FILE_NAME)
        .is_file()
        .then_some(CONFIG_FILE_NAME);
    let trust_warning: Vec<DiagnosticEvent> = committed.as_ref().map_or_else(Vec::new, |path| {
            let message = format!(
                "using committed config '{path}' without a hash pin; review it before trusting this scan"
            );
            vec![DiagnosticEvent {
                path: Some(path.to_string()),
                ..DiagnosticEvent::new(Severity::Warning, "gitleaks", message)
            }]
        });
    let tool_path = match gitleaks_path(runner, bazel, offline) {
        Ok(path) => path.to_string_lossy().into_owned(),
        Err(error) => return (Vec::new(), Some(error.message().to_owned()), Vec::new()),
    };
    let scoped = match scoped_secrets_config(workspace, query_runner, temp_dir, pid, nonce) {
        Ok(scoped) => scoped,
        Err(error) => return (Vec::new(), Some(error.message().to_owned()), Vec::new()),
    };
    let config = Some(scoped.as_str());
    let temp_arg = temp_dir.to_string_lossy().into_owned();
    let plan = match backend::plan_secrets(&tool_path, &report_arg, config, &temp_arg, offline) {
        Ok(BackendPlan { argv, env }) => (argv, env),
        Err(error) => {
            return (
                Vec::new(),
                Some(format!("failed to plan secrets audit: {error}")),
                Vec::new(),
            );
        }
    };
    let (argv, extra) = plan;
    let env_refs: Vec<(&str, &str)> = extra
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    let status = match runner.run_hermetic(&argv, workspace, &env_refs) {
        Err(error) => {
            return (
                Vec::new(),
                Some(format!("failed to launch secrets auditor: {error}")),
                Vec::new(),
            );
        }
        Ok(status) => status,
    };
    let sarif_text = fs::read(&report_file)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok());
    secrets_outcome(status.code, sarif_text, trust_warning)
}

fn finding_diagnostics(
    findings: &[SecretFinding],
    trust_warning: Vec<DiagnosticEvent>,
) -> Vec<DiagnosticEvent> {
    let mut diagnostics: Vec<DiagnosticEvent> = findings
        .iter()
        .map(|finding| DiagnosticEvent {
            rule: Some(finding.rule.clone()),
            path: finding.path.clone(),
            ..DiagnosticEvent::new(
                Severity::Error,
                "gitleaks",
                format!("{}: {}", finding.rule, finding.message),
            )
        })
        .collect();
    diagnostics.extend(trust_warning);
    diagnostics
}

fn secrets_outcome(
    code: Option<i32>,
    sarif_text: Option<String>,
    trust_warning: Vec<DiagnosticEvent>,
) -> SecretsOutcome {
    let clean = matches!(code, Some(0i32));
    match code {
        Some(0..=2) => {}
        Some(other) => {
            return (
                Vec::new(),
                Some(format!("secrets auditor exited {other}")),
                Vec::new(),
            );
        }
        None => {
            return (
                Vec::new(),
                Some("secrets auditor terminated by signal".to_owned()),
                Vec::new(),
            );
        }
    }
    let Some(text) = sarif_text else {
        return if clean {
            (Vec::new(), None, Vec::new())
        } else {
            (
                Vec::new(),
                Some("secrets auditor reported leaks-or-errors without a SARIF report".to_owned()),
                Vec::new(),
            )
        };
    };
    let findings = match secrets::triage_sarif(&text) {
        Ok(findings) => findings,
        Err(detail) => {
            return (
                Vec::new(),
                Some(format!("invalid gitleaks SARIF: {detail}")),
                Vec::new(),
            );
        }
    };
    if findings.is_empty() {
        let message = (!clean).then(|| {
            format!(
                "secrets auditor exited {} with no SARIF results",
                code.unwrap_or(1i32)
            )
        });
        return (Vec::new(), message, trust_warning);
    }
    let diagnostics = finding_diagnostics(&findings, trust_warning);
    (findings, None, diagnostics)
}

fn uncovered_message(label: &str, ecosystem: &str) -> String {
    let backend = if ecosystem == "powershell" {
        "PowerShell Gallery modules; NuGet.org advisories do not apply".to_owned()
    } else if ecosystem == "luarocks" {
        "LuaRocks rocks; OSV defines no LuaRocks ecosystem (https://ossf.github.io/osv-schema/)"
            .to_owned()
    } else {
        format!("set {label} ({ecosystem})")
    };
    format!(
        "failed to assess {label}: no advisory backend for {backend}; accept it with an [[uncovered]] entry in security.toml"
    )
}

fn collect_target(
    workspace: &Path,
    target: &AuditTarget<'_>,
    accepted_uncovered: &[&str],
    today: &str,
    offline: bool,
) -> Result<Option<Assessable>, (&'static str, DxError)> {
    if !target.lock_covered() {
        return Ok(None);
    }
    let label = target.name().to_owned();
    let (locks, key) = match *target {
        AuditTarget::Configured(set) => (
            lock_texts_for_configured(workspace, set),
            set.ecosystem
                .advisory_family()
                .unwrap_or_default()
                .to_owned(),
        ),
    };
    let texts = locks.map_err(|error| {
        (
            CODE_AUDIT_FAILED,
            DxError::from(&error).with_context(format!("failed to assess {label}")),
        )
    })?;
    let parsed = match *target {
        AuditTarget::Configured(set) => parse_locked_for_configured(set, &texts),
    };
    let (packages, lock_paths) =
        parsed.map_err(|error| (CODE_AUDIT_FAILED, DxError::from(&error)))?;
    if !target.advisory_covered() {
        if packages.is_empty() || accepted_uncovered.contains(&label.as_str()) {
            return Ok(None);
        }
        return Err((
            CODE_AUDIT_FAILED,
            DxError::failure(uncovered_message(&label, target.ecosystem_name())),
        ));
    }
    let fail = |error: AuditError| {
        (
            error.code(),
            DxError::from(&error).with_context(format!("failed to assess {label}")),
        )
    };
    let source = advisory::source_base();
    let base = source.as_deref();
    let mut advisories =
        load_advisories(workspace, &key, &label, today, offline, base).map_err(fail)?;
    advisories.append(
        &mut advisory_live::load_yanked(workspace, &key, &label, &packages, today, offline, base)
            .map_err(fail)?,
    );
    let exception_set = match *target {
        AuditTarget::Configured(set) => set.ecosystem.name().to_owned(),
    };
    Ok(Some(Assessable {
        advisories,
        exception_set,
        label,
        lock_paths,
        packages,
    }))
}

fn vuln_diagnostic(finding: &VulnFinding, lock_paths: &LockPaths) -> DiagnosticEvent {
    let lock_path = lock_paths.of(&finding.package, &finding.version);
    let fixed = if finding.fixed.is_empty() {
        "no fixed version available".to_owned()
    } else {
        format!("fixed in {}", finding.fixed.join(", "))
    };
    DiagnosticEvent {
        rule: Some(format!("{}/{}", VULN_RULE_PREFIX, finding.advisory)),
        path: Some(lock_path.to_owned()),
        package: package_ref(
            &finding.package,
            &finding.version,
            Some(finding.fixed.clone()),
            None,
        ),
        ..DiagnosticEvent::new(
            severity_for_level(finding.level),
            "vuln",
            if finding.kind == AdvisoryKind::Yanked {
                format!(
                    "{}@{} is yanked from {}",
                    finding.package,
                    finding.version,
                    if finding.set == "uv" {
                        "PyPI"
                    } else {
                        "crates.io"
                    }
                )
            } else if finding.kind == AdvisoryKind::Vulnerability {
                format!(
                    "{}@{} vulnerable to {} (severity {}; {fixed})",
                    finding.package, finding.version, finding.advisory, finding.severity
                )
            } else {
                format!(
                    "{}@{} has {} advisory {} (severity {}; {fixed})",
                    finding.package,
                    finding.version,
                    finding.kind.name(),
                    finding.advisory,
                    finding.severity
                )
            },
        )
    }
}

fn check_policy<'input>(policy: &'input SecurityPolicy, today: &str) -> PolicyChecks<'input> {
    let mut accepted_uncovered: Vec<&str> = Vec::new();
    let mut exception_problems: Vec<String> = Vec::new();
    for acceptance in &policy.uncovered {
        match exception::validate_uncovered(acceptance, today) {
            Ok(()) => accepted_uncovered.push(acceptance.set.as_str()),
            Err(problem) => exception_problems.push(format!(
                "security.toml:{}: {}: {problem}",
                acceptance.line,
                acceptance.entry_label()
            )),
        }
    }
    let mut live_exceptions: Vec<&RiskException> = Vec::new();
    for exception in &policy.exceptions {
        match exception::validate_exception(exception, today) {
            Ok(()) => live_exceptions.push(exception),
            Err(problem) => exception_problems.push(format!(
                "security.toml:{}: {}: {problem}",
                exception.line,
                exception.entry_label()
            )),
        }
    }
    PolicyChecks {
        accepted_uncovered,
        live_exceptions,
        problems: exception_problems,
    }
}

fn assess_bazel_set(workspace: &Path, set: &ResolvedSet, acc: &mut SecurityAcc) {
    match bazel_inputs_for_configured(workspace, set) {
        Err(error) => {
            if acc.incomplete.is_none() {
                acc.incomplete = Some(format!("failed to assess {}: {error}", set.name));
            }
        }
        Ok((inventory, lock_rel)) => {
            acc.diagnostics
                .push(bazel_coverage_diagnostic(set, &inventory, &lock_rel));
        }
    }
}

fn assess_target(ctx: &TargetCtx<'_>, target: &AuditTarget<'_>, acc: &mut SecurityAcc) {
    let TargetCtx {
        workspace,
        policy,
        accepted_uncovered,
        live_exceptions,
        today,
        offline,
    } = *ctx;
    let AuditTarget::Configured(set) = *target;
    if set.ecosystem == Ecosystem::Bazel {
        assess_bazel_set(workspace, set, acc);
        return;
    }
    let assessable = match collect_target(workspace, target, accepted_uncovered, today, offline) {
        Err((code, error)) => {
            if acc.incomplete.is_none() {
                acc.incomplete = Some(error.to_string());
                acc.incomplete_code = code;
            }
            return;
        }
        Ok(None) => return,
        Ok(Some(assessable)) => assessable,
    };
    let Assessable {
        label,
        packages,
        lock_paths,
        advisories,
        exception_set,
    } = assessable;
    let (findings, unassessed) = vuln::match_packages(&packages, &advisories);
    acc.candidates
        .extend(findings.iter().map(|finding| VulnCandidate {
            advisory: finding.advisory.clone(),
            package: finding.package.clone(),
            set: label.clone(),
            lock_set: exception_set.clone(),
            version: finding.version.clone(),
        }));
    let set_exceptions: Vec<RiskException> = live_exceptions
        .iter()
        .filter(|exception| exception.set == label)
        .map(|exception| {
            let mut renamed = (*exception).clone();
            renamed.set.clone_from(&exception_set);
            renamed
        })
        .collect();
    let (mut unexempted, problems) = vuln::apply_exceptions(&findings, &set_exceptions, today);
    for finding in &mut unexempted {
        if !policy.fails_on(finding.kind) {
            finding.level = "info";
        }
    }
    if !problems.is_empty() {
        let first = problems.first().map_or_else(
            || "exception validation failed".to_owned(),
            ToString::to_string,
        );
        if acc.incomplete.is_none() {
            acc.incomplete = Some(format!("failed to assess {label}: {first}"));
        }
    }
    for finding in &unexempted {
        acc.diagnostics.push(vuln_diagnostic(finding, &lock_paths));
    }
    for item in &unassessed {
        if acc.incomplete.is_none() {
            acc.incomplete = Some(format!(
                "acc.incomplete assessment: {} in {label} ({})",
                item.package, item.reason
            ));
        }
    }
    acc.vuln_findings.extend(unexempted);
    acc.unassessed.extend(unassessed);
}

fn status_and_detail(
    incomplete: Option<&str>,
    has_incomplete: bool,
    secrets: usize,
    vulns: usize,
    unowned: Option<usize>,
) -> (FamilyStatus, String) {
    let failing = secrets > 0 || vulns > 0 || unowned.is_some();
    if has_incomplete {
        return (
            FamilyStatus::Incomplete,
            incomplete.unwrap_or("incomplete assessment").to_owned(),
        );
    }
    if failing {
        return (
            FamilyStatus::Findings,
            format!(
                "{secrets} secret findings, {vulns} vulnerability findings, {} lock files without a dependency set",
                unowned.unwrap_or(0)
            ),
        );
    }
    (FamilyStatus::Clean, "clean".to_owned())
}

fn unowned_diagnostics(
    unowned: &[audit_uncovered::UnownedLock],
    accepted_uncovered: &[&str],
) -> Vec<DiagnosticEvent> {
    unowned
        .iter()
        .filter(|lock| !accepted_uncovered.contains(&lock.path.as_str()))
        .map(|lock| DiagnosticEvent {
            rule: Some(format!("{VULN_RULE_PREFIX}/unowned-lock")),
            path: Some(lock.path.clone()),
            ..DiagnosticEvent::new(Severity::Warning, "vuln", lock.message())
        })
        .collect()
}

fn policy_failure(error: &AuditError, mut diagnostics: Vec<DiagnosticEvent>) -> SecurityResult {
    diagnostics.push(DiagnosticEvent {
        path: Some("security.toml".to_owned()),
        ..DiagnosticEvent::new(Severity::Error, "vuln", error.to_string())
    });
    SecurityResult {
        status: FamilyStatus::Incomplete,
        diagnostics,
        detail: error.to_string(),
        code: error.code(),
        candidates: Vec::new(),
        uncovered_sets: Vec::new(),
    }
}

fn run_security(inputs: &SecurityInputs<'_>) -> SecurityResult {
    let workspace = inputs.workspace;
    let sets = inputs.sets;
    let fail_on = inputs.fail_on;
    let unowned = inputs.unowned;
    let today = inputs.today;
    let offline = inputs.offline;
    let bazel = inputs.bazel();
    let (secret_findings, secrets_incomplete, diagnostics) = inputs.secrets(&bazel);
    let policy = match audit_policy::load_security_policy(workspace).map_err(AuditError::from) {
        Ok(policy) => policy,
        Err(error) => return policy_failure(&error, diagnostics),
    };
    let uncovered: Vec<&str> = sets
        .iter()
        .filter(|target| !target.advisory_covered())
        .map(AuditTarget::name)
        .collect();
    let PolicyChecks {
        accepted_uncovered,
        live_exceptions,
        problems: exception_problems,
    } = check_policy(&policy, today);
    let incomplete = if exception_problems.is_empty() {
        secrets_incomplete
    } else {
        Some(exception_problems.join("\n"))
    };
    let ctx = TargetCtx {
        workspace,
        policy: &policy,
        accepted_uncovered: &accepted_uncovered,
        live_exceptions: &live_exceptions,
        today,
        offline,
    };
    let mut acc = SecurityAcc {
        diagnostics,
        vuln_findings: Vec::new(),
        unassessed: Vec::new(),
        candidates: Vec::new(),
        incomplete,
        incomplete_code: CODE_AUDIT_FAILED,
    };
    for target in sets {
        assess_target(&ctx, target, &mut acc);
    }
    let images = inputs.images(&bazel, &policy, &live_exceptions);
    acc.diagnostics.extend(images.diagnostics);
    acc.candidates.extend(images.candidates);
    if acc.incomplete.is_none() {
        acc.incomplete = images.incomplete;
    }
    let unowned_events = unowned_diagnostics(unowned, &accepted_uncovered);
    let unowned_count = unowned_events.len();
    acc.diagnostics.extend(unowned_events);
    let failing_unowned =
        dx_output::meets_threshold(Severity::Warning, fail_on) && unowned_count > 0;
    let failing_vuln_count = acc
        .vuln_findings
        .iter()
        .filter(|finding| {
            policy.fails_on(finding.kind) && meets_audit_threshold(finding.level, fail_on)
        })
        .count()
        .saturating_add(images.failing);
    let has_incomplete = acc.incomplete.is_some() || !acc.unassessed.is_empty();
    let (status, base_detail) = status_and_detail(
        acc.incomplete.as_deref(),
        has_incomplete,
        secret_findings.len(),
        failing_vuln_count,
        failing_unowned.then_some(unowned_count),
    );
    let mut detail = coverage_detail(base_detail, &uncovered);
    for row in &images.rows {
        detail.push_str("; ");
        detail.push_str(row);
    }
    SecurityResult {
        status,
        diagnostics: acc.diagnostics,
        detail,
        code: acc.incomplete_code,
        candidates: acc.candidates,
        uncovered_sets: uncovered.iter().map(|name| (*name).to_owned()).collect(),
    }
}

fn accept_request(invocation: &Invocation) -> Option<(&[String], &str, &str)> {
    if invocation.accept.is_empty() {
        return None;
    }
    Some((
        &invocation.accept,
        invocation.reason.as_deref().unwrap_or_default(),
        invocation.expires.as_deref().unwrap_or_default(),
    ))
}

fn report_accepted(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    accepted: Result<Vec<String>, DxError>,
) -> i32 {
    let lines = match accepted {
        Ok(lines) => lines,
        Err(error) => {
            return report_dx_error(invocation.output, out, err, CODE_INVALID_ARGUMENTS, &error);
        }
    };
    if invocation.output == OutputMode::Json {
        for line in lines {
            let notice = notice_event(&NoticeEvent {
                related_command: Some(invocation.command.name().to_owned()),
                ..NoticeEvent::info(CODE_AUDIT_ACCEPTED, line)
            });
            if let Err(exit) = emit_built(out, notice) {
                return exit;
            }
        }
        let finished = command_finished(0, &FinishedCounts::default());
        return match emit_event(out, &finished) {
            Ok(()) => 0,
            Err(exit) => exit,
        };
    }
    for line in lines {
        if let Err(exit) = check_stdout_write(writeln!(out, "{line}")) {
            return exit;
        }
    }
    0
}

const fn audit_family_of(command: Command) -> Option<dx_audit::AuditFamily> {
    match command {
        Command::Security => Some(dx_audit::AuditFamily::Security),
        Command::License => Some(dx_audit::AuditFamily::License),
        Command::Lint
        | Command::Typecheck
        | Command::Format
        | Command::Generate
        | Command::Build
        | Command::Test
        | Command::Coverage
        | Command::Bench
        | Command::Run
        | Command::Deploy
        | Command::Check
        | Command::Clean
        | Command::Lock
        | Command::Update
        | Command::Sync
        | Command::Init
        | Command::Upgrade
        | Command::Status
        | Command::Watch
        | Command::Completion
        | Command::Docs
        | Command::Worktree
        | Command::Fuzz
        | Command::Config
        | Command::Fetch => None,
    }
}

fn run_security_family(invocation: &Invocation, audit: &AuditInputs<'_>, run: &mut FamilyRun) {
    let result = run_security(&SecurityInputs {
        workspace: audit.workspace,
        runner: audit.runner,
        temp_dir: audit.temp_dir,
        pid: audit.pid,
        nonce: audit.nonce,
        sets: audit.sets,
        scopes: audit.effective,
        excludes: audit.excludes,
        fail_on: invocation.fail_on,
        unowned: audit.unowned,
        today: audit.today,
        offline: invocation.offline,
        query_runner: audit.query_runner,
        startup: &invocation.bazel_startup_options,
        bazel_options: invocation.raw_bazel_options(),
    });
    if let Some((specs, reason, expires)) = accept_request(invocation) {
        run.accepted = Some(accept_security(
            audit.workspace,
            &Acceptance {
                specs,
                reason,
                expires,
                today: audit.today,
            },
            &result.candidates,
            &result.uncovered_sets,
        ));
    }
    for tool in ["gitleaks", "trivy", "vuln"] {
        run.sarif_tools.extend([tool.to_owned()]);
    }
    run.diagnostics.extend(result.diagnostics);
    run.record(
        dx_audit::AuditFamily::Security,
        result.status,
        result.detail,
        result.code,
    );
}

fn run_license_family(invocation: &Invocation, audit: &AuditInputs<'_>, run: &mut FamilyRun) {
    let result = run_license(
        audit.workspace,
        audit.sets,
        audit.effective,
        invocation.fail_on,
        audit.today,
    );
    if let Some((specs, reason, expires)) = accept_request(invocation) {
        run.accepted = Some(accept_license(
            audit.workspace,
            &Acceptance {
                specs,
                reason,
                expires,
                today: audit.today,
            },
            &result.candidates,
        ));
    }
    run.sarif_tools.extend(["license".to_owned()]);
    run.licensed = result.licensed;
    run.diagnostics.extend(result.diagnostics);
    run.record(
        dx_audit::AuditFamily::License,
        result.status,
        result.detail,
        result.code,
    );
}

fn emit_diagnostics(
    out: &mut dyn Write,
    err: &mut dyn Write,
    invocation: &Invocation,
    diagnostics: &[DiagnosticEvent],
    stdout_report: bool,
) -> Result<bool, i32> {
    let mut valid = true;
    if invocation.output == OutputMode::Json {
        for diagnostic in diagnostics {
            match diagnostic_event(diagnostic) {
                Ok(event) => emit_event(out, &event)?,
                Err(error) => {
                    valid = false;
                    emit_built(
                        out,
                        error_event(
                            CODE_INVALID_RESULT,
                            &format!("invalid {} finding: {error}", diagnostic.tool),
                            None,
                            None,
                            Some("execute"),
                        ),
                    )?;
                }
            }
        }
    } else {
        let human: &mut dyn Write = if stdout_report { &mut *err } else { &mut *out };
        for diagnostic in diagnostics {
            let written = writeln!(
                human,
                "{}",
                text_finding(&FindingRecord::single(diagnostic.clone()))
            );
            if !stdout_report {
                check_stdout_write(written)?;
            }
        }
    }
    Ok(valid)
}

fn announce_report(
    out: &mut dyn Write,
    ctx: &ReportCtx<'_>,
    planned: &PlannedReport,
    name: &str,
    complete: bool,
) -> Result<(), i32> {
    if ctx.invocation.output == OutputMode::Json {
        emit_built(
            out,
            report_event(name, planned.destination.display(), complete),
        )
    } else if ctx.verbose && planned.destination != Destination::Stdout {
        check_stdout_write(writeln!(
            out,
            "Wrote {name} report to {}.",
            planned.destination.display()
        ))
    } else {
        Ok(())
    }
}

fn fail_report(
    out: &mut dyn Write,
    err: &mut dyn Write,
    ctx: &ReportCtx<'_>,
    message: &str,
) -> Result<bool, i32> {
    report_failed(out, err, ctx.invocation.output, message)?;
    Ok(false)
}

fn write_inventory_report(
    out: &mut dyn Write,
    err: &mut dyn Write,
    ctx: &ReportCtx<'_>,
    planned: &PlannedReport,
    name: &str,
) -> Result<bool, i32> {
    let created =
        audit_spdx::created_time(env::var("SOURCE_DATE_EPOCH").ok().as_deref(), ctx.today);
    let rendered = if name == "spdx" {
        audit_spdx::license_spdx(ctx.effective, &ctx.run.licensed, &created)
    } else {
        audit_cyclonedx::license_cyclonedx(ctx.effective, &ctx.run.licensed, &created)
    };
    let document = match rendered {
        Ok(document) => document,
        Err(error) => {
            return fail_report(
                out,
                err,
                ctx,
                &format!("failed to render {name} report: {error}"),
            );
        }
    };
    if let Err(error) = write_report_document(out, ctx.workspace, &planned.destination, &document) {
        return fail_report(
            out,
            err,
            ctx,
            &format!("failed to write {name} report to {error}"),
        );
    }
    announce_report(out, ctx, planned, name, !ctx.run.any_incomplete)?;
    Ok(true)
}

fn write_sarif_report(
    out: &mut dyn Write,
    err: &mut dyn Write,
    ctx: &ReportCtx<'_>,
    planned: &PlannedReport,
) -> Result<bool, i32> {
    let tools: Vec<String> = ctx.run.sarif_tools.iter().cloned().collect();
    let snapshots = BTreeMap::new();
    let document =
        match reports::render_sarif(&tools, &ctx.run.diagnostics, &snapshots, ctx.sarif_complete) {
            Ok(document) => document,
            Err(error) => {
                return fail_report(
                    out,
                    err,
                    ctx,
                    &format!("failed to render SARIF report: {error}"),
                );
            }
        };
    if let Err(error) = write_report_document(out, ctx.workspace, &planned.destination, &document) {
        return fail_report(
            out,
            err,
            ctx,
            &format!("failed to write sarif report to {error}"),
        );
    }
    announce_report(out, ctx, planned, "sarif", ctx.sarif_complete)?;
    Ok(true)
}

fn write_reports(
    out: &mut dyn Write,
    err: &mut dyn Write,
    ctx: &ReportCtx<'_>,
    planned_reports: &[PlannedReport],
) -> Result<bool, i32> {
    let mut reports_ok = true;
    for planned in planned_reports {
        let name = planned.format.name();
        let written = if name == "spdx" || name == "cyclonedx" {
            write_inventory_report(out, err, ctx, planned, name)?
        } else if name == "sarif" {
            write_sarif_report(out, err, ctx, planned)?
        } else {
            true
        };
        reports_ok &= written;
    }
    Ok(reports_ok)
}

fn json_summary(
    out: &mut dyn Write,
    err: &mut dyn Write,
    summary: &AuditSummary<'_>,
) -> Result<(), i32> {
    for outcome in &summary.report.outcomes {
        let family_name = outcome.family.as_str();
        let message = summary.message(family_name, "audit complete");
        match outcome.status {
            FamilyStatus::Clean => emit_built(
                out,
                notice_event(&NoticeEvent {
                    related_command: Some(summary.invocation.command.name().to_owned()),
                    scope: Some(summary.effective.to_vec()),
                    ..NoticeEvent::info(audit_clean_code(outcome.family), message)
                }),
            )?,
            FamilyStatus::Findings | FamilyStatus::Incomplete => {
                let code = summary.failure_code(family_name);
                emit_built(
                    out,
                    error_event(
                        code,
                        &format!("audit {family_name}: {message}"),
                        None,
                        None,
                        Some("execute"),
                    ),
                )?;
                for line in message.lines() {
                    dx_output::write_stderr(
                        err,
                        format_args!("dx: {code}: audit {family_name}: {line}\n"),
                    );
                }
            }
        }
    }
    let finished = command_finished(
        summary.exit,
        &FinishedCounts {
            results_complete: Some(summary.complete),
            diagnostics: Some(summary.counts),
            ..FinishedCounts::default()
        },
    );
    emit_event(out, &finished)
}

fn text_summary(
    out: &mut dyn Write,
    err: &mut dyn Write,
    summary: &AuditSummary<'_>,
) -> Result<(), i32> {
    for outcome in &summary.report.outcomes {
        let family_name = outcome.family.as_str();
        let message = summary.message(family_name, "clean");
        match outcome.status {
            FamilyStatus::Clean => {
                if summary.verbose {
                    check_stdout_write(writeln!(out, "audit {family_name}: {message}"))?;
                }
            }
            FamilyStatus::Findings | FamilyStatus::Incomplete => {
                let code = summary.failure_code(family_name);
                for line in message.lines() {
                    dx_output::write_stderr(
                        err,
                        format_args!("dx: {code}: audit {family_name}: {line}\n"),
                    );
                }
            }
        }
    }
    if summary.verbose {
        let clean = summary
            .report
            .outcomes
            .iter()
            .filter(|outcome| outcome.status == FamilyStatus::Clean)
            .count();
        let failed = summary.report.outcomes.len().saturating_sub(clean);
        check_stdout_write(writeln!(
            out,
            "dx security/license: {clean} clean, {failed} failed"
        ))?;
    }
    Ok(())
}

fn severity_counts(diagnostics: &[DiagnosticEvent]) -> [u64; 3] {
    let mut counts = [0u64; 3];
    for diagnostic in diagnostics {
        match diagnostic.severity {
            Severity::Info => counts[0] = counts[0].saturating_add(1),
            Severity::Warning => counts[1] = counts[1].saturating_add(1),
            Severity::Error => counts[2] = counts[2].saturating_add(1),
        }
    }
    counts
}

fn run_summary_line(
    request: &dx_audit::AuditRequest,
    effective: &[String],
    invocation: &Invocation,
) -> String {
    let families = request
        .families
        .iter()
        .map(|family| family.as_str())
        .collect::<Vec<_>>()
        .join("+");
    let scopes = if effective.is_empty() {
        "no dependency sets".to_owned()
    } else {
        effective.join(", ")
    };
    frozen_summary(
        offline_summary(
            format!("Running audit {families} for {scopes}"),
            invocation.offline,
        ),
        invocation.frozen,
    )
}

fn load_audit(
    invocation: &Invocation,
    workspace: &Path,
    effective: &[String],
) -> Result<LoadedAudit, String> {
    let maybe_registry = dependency_sets::load(workspace).map_err(|error| error.to_string())?;
    let Some(registry) = maybe_registry else {
        return Err(no_dependency_sets());
    };
    let excludes = exclude::load(workspace).map_err(|error| error.to_string())?;
    let configured_sets = resolve_configured_audit_sets(&registry, effective, &excludes)
        .map_err(|error| error.to_string())?;
    let owned: Vec<&str> = registry
        .sets
        .iter()
        .flat_map(|set| set.locks.iter().chain(&set.manifests))
        .map(String::as_str)
        .collect();
    let unowned = if invocation.command == Command::Security {
        audit_uncovered::find_unowned(workspace, &owned).map_err(|error| error.to_string())?
    } else {
        Vec::new()
    };
    Ok(LoadedAudit {
        configured_sets,
        excludes,
        unowned,
    })
}

fn audit_request(invocation: &Invocation, family: dx_audit::AuditFamily) -> dx_audit::AuditRequest {
    dx_audit::AuditRequest {
        families: vec![family],
        scope: if invocation.targets.is_empty() && !invocation.is_affected_plan() {
            dx_audit::AuditScope::Default
        } else {
            dx_audit::AuditScope::Only(invocation.targets.clone())
        },
    }
}

fn run_families(
    invocation: &Invocation,
    request: &dx_audit::AuditRequest,
    inputs: &AuditInputs<'_>,
) -> FamilyRun {
    let mut run = FamilyRun::default();
    for family in &request.families {
        match *family {
            dx_audit::AuditFamily::Security => run_security_family(invocation, inputs, &mut run),
            dx_audit::AuditFamily::License => run_license_family(invocation, inputs, &mut run),
        }
    }
    run
}

/// Execute audit.
#[inline]
pub fn execute_audit(invocation: &Invocation, env: Env<'_>) -> i32 {
    debug_assert!(
        matches!(invocation.command, Command::Security | Command::License),
        "audit dispatch guards commands"
    );
    let workspace = env.workspace;
    let runner = env.runner;
    let query_runner = env.query_runner;
    let temp_dir = env.temp_dir;
    let pid = env.pid;
    let nonce = env.nonce;
    let out = env.out;
    let err = env.err;
    let audit_today = env.audit_today;
    let Some(family) = audit_family_of(invocation.command) else {
        return pre_exec(
            invocation.output,
            out,
            err,
            "audit dispatch guards commands",
        );
    };
    let request = audit_request(invocation, family);
    let planned_reports = match plan_reports(
        workspace,
        invocation.command,
        &invocation.reports,
        &invocation.output,
    ) {
        Ok(planned) => planned,
        Err(error) => return pre_exec(invocation.output, out, err, &error.to_string()),
    };
    let effective = request.effective_scopes();
    let summary = run_summary_line(&request, &effective, invocation);
    let stdout_report = planned_reports
        .iter()
        .any(|report| report.destination == Destination::Stdout);
    let verbose = invocation.chatty() && !stdout_report;
    let loaded = match load_audit(invocation, workspace, &effective) {
        Ok(loaded) => loaded,
        Err(message) => return pre_exec(invocation.output, out, err, &message),
    };
    let sets: Vec<AuditTarget<'_>> = loaded
        .configured_sets
        .iter()
        .map(AuditTarget::Configured)
        .collect();
    if invocation.output == OutputMode::Json
        && let Err(code) = emit_built(out, command_started(invocation.command.name(), "default"))
    {
        return code;
    }
    if invocation.output != OutputMode::Json
        && verbose
        && let Err(code) = check_stdout_write(writeln!(out, "{summary}"))
    {
        return code;
    }
    let today = audit_policy::today_utc(audit_today);
    let inputs = AuditInputs {
        effective: &effective,
        excludes: &loaded.excludes,
        nonce,
        pid,
        query_runner,
        runner,
        sets: &sets,
        temp_dir,
        today: &today,
        unowned: &loaded.unowned,
        workspace,
    };
    let run = run_families(invocation, &request, &inputs);
    conclude_audit(
        invocation,
        &inputs,
        out,
        err,
        run,
        &planned_reports,
        OutputFlags {
            stdout_report,
            verbose,
        },
    )
}

fn conclude_audit(
    invocation: &Invocation,
    audit: &AuditInputs<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
    mut run: FamilyRun,
    planned_reports: &[PlannedReport],
    flags: OutputFlags,
) -> i32 {
    if let Some(accepted) = run.accepted.take() {
        return report_accepted(invocation, out, err, accepted);
    }
    let report = AuditReport::aggregate(mem::take(&mut run.outcomes));
    let mut exit = outcome::exit_code(&report);
    let mut sarif_complete = !run.any_incomplete && report.incomplete().is_empty();
    let counts = severity_counts(&run.diagnostics);
    match emit_diagnostics(out, err, invocation, &run.diagnostics, flags.stdout_report) {
        Ok(true) => {}
        Ok(false) => {
            exit = 1i32;
            sarif_complete = false;
        }
        Err(code) => return code,
    }
    let ctx = ReportCtx {
        effective: audit.effective,
        invocation,
        run: &run,
        sarif_complete,
        today: audit.today,
        verbose: flags.verbose,
        workspace: audit.workspace,
    };
    match write_reports(out, err, &ctx, planned_reports) {
        Ok(true) => {}
        Ok(false) => {
            return report_write_failed(out, invocation, flags.verbose, counts)
                .unwrap_or_else(|code| code);
        }
        Err(code) => return code,
    }
    let summary = AuditSummary {
        complete: sarif_complete,
        counts,
        effective: audit.effective,
        exit,
        invocation,
        report: &report,
        run: &run,
        verbose: flags.verbose,
    };
    let finished = if invocation.output == OutputMode::Json {
        json_summary(out, err, &summary)
    } else {
        text_summary(out, err, &summary)
    };
    finished.map_or_else(|code| code, |()| exit)
}

fn report_write_failed(
    out: &mut dyn Write,
    invocation: &Invocation,
    verbose: bool,
    counts: [u64; 3],
) -> Result<i32, i32> {
    if invocation.output == OutputMode::Json {
        let finished = command_finished(
            1,
            &FinishedCounts {
                results_complete: Some(false),
                diagnostics: Some(counts),
                ..FinishedCounts::default()
            },
        );
        emit_event(out, &finished)?;
    }
    if invocation.output != OutputMode::Json && verbose {
        check_stdout_write(writeln!(out, "dx security/license: report write failed"))?;
    }
    Ok(1)
}
