use crate::advisory_live;
use crate::audit_accept::VulnCandidate;
use crate::audit_error::{AuditError, entry_problem, joined};
use crate::audit_images;
use crate::audit_locks::AuditTarget;
use crate::audit_locks::LockPaths;
use crate::audit_locks::bazel_inputs_for_configured;
use crate::audit_locks::check_is_current;
use crate::audit_locks::jsr_packages;
use crate::audit_locks::lock_texts_for_configured;
use crate::audit_locks::package_ref;
use crate::audit_locks::parse_locked_for_configured;
use crate::audit_locks::unrecorded_note;
use crate::audit_locks::upstream_coverage_diagnostic;
use crate::audit_secrets::SecretsOutcome;
use crate::audit_secrets::SecretsScan;
use crate::audit_secrets::run_secrets;
use crate::audit_thresholds::meets_audit_threshold;
use crate::audit_thresholds::severity_for_level;
use crate::audit_unchecked::Unchecked;
use crate::audit_uncovered::FoundFiles;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use core::mem;
use dx_adopt::dependency_sets::{Ecosystem, selects_workspace};
use dx_audit::AuditFamily;
use dx_audit::advisory;
use dx_audit::advisory_fetch;
use dx_audit::advisory_live::{AdvisoryLoadError, FamilyAdvisories};
use dx_audit::exception;
use dx_audit::exception::ExceptionProblem;
use dx_audit::exception::PackageException;
use dx_audit::exception::PackageTarget;
use dx_audit::exception::SecurityPolicy;
use dx_audit::exception::{ExceptionTarget, RiskException};
use dx_audit::locks;
use dx_audit::outcome::FamilyStatus;
use dx_audit::ubuntu;
use dx_audit::upstream::{self, Ask, Candidate, Lookup};
use dx_audit::vuln;
use dx_audit::vuln::Advisory;
use dx_audit::vuln::AdvisoryKind;
use dx_audit::vuln::LockedPackage;
use dx_audit::vuln::PackageSource;
use dx_audit::vuln::Unassessed;
use dx_audit::vuln::UnassessedReason;
use dx_audit::vuln::VULN_RULE_PREFIX;
use dx_audit::vuln::VulnFinding;
use dx_error::code::ErrorCode;
use dx_error::stdio::counted;
use dx_error::{DxError, Location};
use dx_exec_core::audit_policy;
use dx_exec_reports::pinned_tool::QueryBazel;
use dx_output::DiagnosticEvent;
use dx_output::Severity;
use dx_output::Threshold;
use dx_plan::resolve::QueryRunner;
use std::path::Path;

pub(crate) struct SecurityResult {
    pub(crate) candidates: Vec<VulnCandidate>,
    pub(crate) code: ErrorCode,
    pub(crate) detail: String,
    pub(crate) diagnostics: Vec<DiagnosticEvent>,
    pub(crate) location: Option<Location>,
    pub(crate) status: FamilyStatus,
    pub(crate) unchecked: Option<String>,
    pub(crate) packages: Vec<PackageTarget>,
}

#[derive(Clone, Copy)]
pub(crate) struct SecurityInputs<'input> {
    pub(crate) bazel_options: &'input [String],
    pub(crate) excludes: &'input [String],
    pub(crate) fail_on: Threshold,
    pub(crate) found: &'input FoundFiles,
    pub(crate) list_all: bool,
    pub(crate) nonce: u64,
    pub(crate) offline: bool,
    pub(crate) pid: u32,
    pub(crate) query_runner: &'input dyn QueryRunner,
    pub(crate) runner: &'input dyn dx_process::Runner,
    pub(crate) scopes: &'input [String],
    pub(crate) sets: &'input [AuditTarget<'input>],
    pub(crate) startup: &'input [String],
    pub(crate) temp_dir: &'input Path,
    pub(crate) today: &'input str,
    pub(crate) workspace: &'input Path,
}

struct Assessable {
    jsr: usize,
    advisories: Rc<[Advisory]>,
    exception_set: String,
    label: String,
    lock_paths: LockPaths,
    mirrored: Vec<String>,
    packages: Vec<LockedPackage>,
    yanked: Vec<Advisory>,
}

struct PolicyChecks<'input> {
    accepted_packages: Vec<&'input PackageException>,
    live_exceptions: Vec<&'input RiskException>,
    problems: Vec<DxError>,
}

#[derive(Clone, Copy)]
struct TargetCtx<'input> {
    accepted_packages: &'input [&'input PackageException],
    live_exceptions: &'input [&'input RiskException],
    ask: &'input Ask<'input>,
    offline: bool,
    policy: &'input SecurityPolicy,
    today: &'input str,
    workspace: &'input Path,
}

struct SecurityAcc {
    candidates: Vec<VulnCandidate>,
    diagnostics: Vec<DiagnosticEvent>,
    incomplete: Vec<DxError>,
    incomplete_code: ErrorCode,
    mirrored: Vec<String>,
    unassessed: Vec<DxError>,
    private_registry: bool,
    unchecked: Unchecked,
    outside_packages: Vec<PackageTarget>,
    unaccepted: Vec<PackageTarget>,
    vuln_findings: Vec<VulnFinding>,
}

impl SecurityAcc {
    fn note_incomplete(&mut self, code: ErrorCode, error: DxError) {
        if self.incomplete.is_empty() {
            self.incomplete_code = code;
        }
        self.incomplete.push(error);
    }
}

impl<'input> SecurityInputs<'input> {
    pub(crate) fn bazel(&self) -> QueryBazel<'input> {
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
            advisory_base: advisory::source_base().as_deref(),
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
            offline: self.offline,
            bazel_options: self.bazel_options,
        })
    }

    pub(crate) fn secrets(&self, bazel: &QueryBazel<'_>) -> SecretsOutcome {
        run_secrets(&SecretsScan {
            bazel,
            nonce: self.nonce,
            offline: self.offline,
            pid: self.pid,
            query_runner: self.query_runner,
            runner: self.runner,
            temp_dir: self.temp_dir,
            workspace: self.workspace,
        })
    }
}

pub(crate) fn resolve_mirrors(
    policy: &SecurityPolicy,
    packages: &mut Vec<LockedPackage>,
) -> Vec<String> {
    let mut mirrored = Vec::new();
    for package in packages.iter_mut() {
        if let PackageSource::PrivateRegistry(ref mut url) = package.source
            && policy.is_mirror(url)
        {
            mirrored.push(mem::take(url));
            package.source = PackageSource::Registry;
        }
    }
    locks::sort_unique(packages);
    mirrored
}

struct LockedSet {
    lock_paths: LockPaths,
    packages: Vec<LockedPackage>,
    texts: Vec<(String, String)>,
}

fn read_locked(workspace: &Path, target: &AuditTarget<'_>) -> Result<LockedSet, DxError> {
    let set = target.set;
    let texts = lock_texts_for_configured(workspace, set).map_err(|error| {
        DxError::from(&error).with_context(format!("failed to assess {}", set.name))
    })?;
    let (packages, lock_paths) = parse_locked_for_configured(workspace, target, &texts)
        .map_err(|error| DxError::from(&error))?;
    Ok(LockedSet {
        lock_paths,
        packages,
        texts,
    })
}

fn count_locked(workspace: &Path, target: &AuditTarget<'_>) -> Result<usize, DxError> {
    let locked = read_locked(workspace, target)?;
    let set = target.set;
    check_is_current(workspace, set, &locked.texts).map_err(|error| {
        DxError::from(&error).with_context(format!("failed to assess {}", set.name))
    })?;
    Ok(locked.packages.len())
}

fn collect_target(
    workspace: &Path,
    target: &AuditTarget<'_>,
    family: &str,
    policy: &SecurityPolicy,
    offline: bool,
    known: &mut FamilyAdvisories<'_>,
) -> Result<Assessable, (ErrorCode, DxError)> {
    let set = target.set;
    let label = set.name.clone();
    let LockedSet {
        lock_paths,
        mut packages,
        texts,
    } = read_locked(workspace, target).map_err(|error| (ErrorCode::AuditFailed, error))?;
    check_is_current(workspace, set, &texts).map_err(|error| {
        (
            ErrorCode::AuditFailed,
            DxError::from(&error).with_context(format!("failed to assess {label}")),
        )
    })?;
    let family = if set.ecosystem == Ecosystem::Apt {
        ubuntu::advisory_family(texts.iter().map(|entry| entry.1.as_str())).map_err(|error| {
            (
                ErrorCode::AuditFailed,
                error.with_context(format!("failed to assess {label}")),
            )
        })?
    } else {
        family.to_owned()
    };
    let mirrored = resolve_mirrors(policy, &mut packages);
    let fail = |load_error: AdvisoryLoadError| {
        let error = AuditError::from(load_error);
        (
            error.code(),
            DxError::from(&error).with_context(format!("failed to assess {label}")),
        )
    };
    let jsr = jsr_packages(set.ecosystem, &texts)
        .map_err(|error| (error.code(), DxError::from(&error)))?;
    let advisories = known.load(&family, &label).map_err(fail)?;
    let source = advisory::source_base();
    let yanked = advisory_live::load_yanked(
        workspace,
        &family,
        &label,
        &packages,
        offline,
        source.as_deref(),
    )
    .map_err(fail)?;
    Ok(Assessable {
        advisories,
        exception_set: set.ecosystem.name().to_owned(),
        jsr,
        label,
        lock_paths,
        mirrored,
        packages,
        yanked,
    })
}

struct UpstreamInputs {
    candidates: Vec<Candidate>,
    lock_paths: LockPaths,
    note: Option<String>,
}

fn upstream_inputs(
    workspace: &Path,
    target: &AuditTarget<'_>,
) -> Result<UpstreamInputs, AuditError> {
    let set = target.set;
    if set.ecosystem == Ecosystem::Bazel {
        let (inventory, lock_rel) = bazel_inputs_for_configured(workspace, set)?;
        return Ok(UpstreamInputs {
            candidates: upstream::bazel_candidates(&inventory.inputs),
            note: unrecorded_note(&inventory, &lock_rel),
            lock_paths: LockPaths {
                by_package: BTreeMap::new(),
                fallback: lock_rel,
            },
        });
    }
    let texts = lock_texts_for_configured(workspace, set)?;
    let (_, lock_paths) = parse_locked_for_configured(workspace, target, &texts)?;
    check_is_current(workspace, set, &texts)?;
    let mut candidates = Vec::new();
    for (rel, text) in &texts {
        candidates.extend(upstream::dx_lock_candidates(text).map_err(|error| {
            AuditError::LockParse {
                rel: rel.clone(),
                detail: DxError::failure(error.to_string()),
            }
        })?);
    }
    Ok(UpstreamInputs {
        candidates,
        lock_paths,
        note: None,
    })
}

fn collect_upstream(
    ctx: &TargetCtx<'_>,
    target: &AuditTarget<'_>,
    acc: &mut SecurityAcc,
) -> Result<Assessable, (ErrorCode, DxError)> {
    let set = target.set;
    let label = set.name.clone();
    let ecosystem = set.ecosystem.name();
    let failed = |error: AuditError| {
        (
            error.code(),
            DxError::from(&error).with_context(format!("failed to assess {label}")),
        )
    };
    let UpstreamInputs {
        candidates,
        lock_paths,
        note,
    } = upstream_inputs(ctx.workspace, target).map_err(failed)?;
    let source = advisory::source_base();
    let found = Lookup {
        ask: ctx.ask,
        base: source.as_deref(),
        is_mirror: &|registry| ctx.policy.is_mirror(registry),
        label: &label,
        offline: ctx.offline,
        set: ecosystem,
        workspace: ctx.workspace,
    }
    .check(&candidates)
    .map_err(|error| failed(AuditError::from(error)))?;
    let skipped = found.unmatched.values().map(Vec::len).sum::<usize>();
    if skipped > 0 {
        acc.unchecked.add_packages(ecosystem, skipped);
    }
    acc.diagnostics.push(upstream_coverage_diagnostic(
        set,
        &found,
        note.as_deref(),
        &lock_paths.fallback,
    ));
    Ok(Assessable {
        advisories: Rc::from(found.advisories),
        exception_set: ecosystem.to_owned(),
        jsr: 0,
        label,
        lock_paths,
        mirrored: Vec::new(),
        packages: found.packages,
        yanked: Vec::new(),
    })
}

fn vuln_diagnostic(finding: &VulnFinding, lock_paths: &LockPaths) -> DiagnosticEvent {
    let lock_path = lock_paths.of(&finding.package, &finding.version);
    let also = if finding.aliases.is_empty() {
        String::new()
    } else {
        format!("also {}; ", finding.aliases.join(", "))
    };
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
                    "{}@{} vulnerable to {} ({also}severity {}; {fixed})",
                    finding.package, finding.version, finding.advisory, finding.severity
                )
            } else {
                format!(
                    "{}@{} has {} advisory {} ({also}severity {}; {fixed})",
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

fn check_policy<'input>(
    policy: &'input SecurityPolicy,
    today: &str,
    is_stale: &dyn Fn(&PackageException) -> bool,
    is_unknown_set: &dyn Fn(&str) -> bool,
) -> PolicyChecks<'input> {
    let mut accepted_packages: Vec<&PackageException> = Vec::new();
    let mut exception_problems: Vec<DxError> = Vec::new();
    for acceptance in &policy.packages {
        let checked = exception::validate_package(acceptance, today).and_then(|()| {
            if is_stale(acceptance) {
                return Err(ExceptionProblem::PackageObsolete {
                    target: acceptance.entry_label(),
                });
            }
            Ok(())
        });
        match checked {
            Ok(()) => accepted_packages.push(acceptance),
            Err(problem) => exception_problems.push(entry_problem(
                "security.toml",
                acceptance.line,
                &acceptance.entry_label(),
                &problem,
            )),
        }
    }
    let mut live_exceptions: Vec<&RiskException> = Vec::new();
    for exception in &policy.exceptions {
        let checked = exception::validate_exception(exception, today).and_then(|()| {
            if let ExceptionTarget::Set(set) = &exception.target
                && is_unknown_set(set)
            {
                return Err(ExceptionProblem::UnknownSet { set: set.clone() });
            }
            Ok(())
        });
        match checked {
            Ok(()) => live_exceptions.push(exception),
            Err(problem) => exception_problems.push(entry_problem(
                "security.toml",
                exception.line,
                &exception.entry_label(),
                &problem,
            )),
        }
    }
    PolicyChecks {
        accepted_packages,
        live_exceptions,
        problems: exception_problems,
    }
}

fn assess_target(
    ctx: &TargetCtx<'_>,
    target: &AuditTarget<'_>,
    known: &mut FamilyAdvisories<'_>,
    acc: &mut SecurityAcc,
) {
    let TargetCtx {
        workspace,
        policy,
        accepted_packages,
        live_exceptions,
        today,
        offline,
        ..
    } = *ctx;
    let set = target.set;
    if let Some(error) = set.unread.as_ref() {
        acc.note_incomplete(
            ErrorCode::AuditFailed,
            DxError::from(error).with_context(format!("failed to assess {}", set.name)),
        );
    }
    let assessable = if matches!(set.ecosystem, Ecosystem::Bazel | Ecosystem::Zig) {
        collect_upstream(ctx, target, acc)
    } else if let Some(family) = set.ecosystem.advisory_family() {
        collect_target(workspace, target, family, policy, offline, known)
    } else {
        match count_locked(workspace, target) {
            Err(error) => acc.note_incomplete(ErrorCode::AuditFailed, error),
            Ok(count) => acc.unchecked.add_packages(set.ecosystem.name(), count),
        }
        return;
    };
    let assessable = match assessable {
        Err((code, error)) => {
            acc.note_incomplete(code, error);
            return;
        }
        Ok(assessable) => assessable,
    };
    let Assessable {
        jsr,
        label,
        packages,
        lock_paths,
        advisories,
        exception_set,
        mut mirrored,
        yanked,
    } = assessable;
    acc.mirrored.append(&mut mirrored);
    if jsr > 0 {
        acc.unchecked.add_packages("jsr", jsr);
    }
    let (findings, unassessed) = vuln::match_packages(&packages, advisories.iter().chain(&yanked));
    acc.candidates
        .extend(findings.iter().map(|finding| VulnCandidate {
            advisory: finding.advisory.clone(),
            aliases: finding.aliases.clone(),
            package: finding.package.clone(),
            target: ExceptionTarget::Set(label.clone()),
            lock_set: exception_set.clone(),
            version: finding.version.clone(),
        }));
    let set_exceptions: Vec<RiskException> = live_exceptions
        .iter()
        .filter(|exception| exception.target.is_set(&label))
        .map(|exception| {
            let mut renamed = (*exception).clone();
            renamed.target = ExceptionTarget::Set(exception_set.clone());
            renamed
        })
        .collect();
    let (mut unexempted, problems) = vuln::apply_exceptions(&findings, &set_exceptions, today);
    for finding in &mut unexempted {
        if !policy.fails_on(finding.kind) {
            finding.level = "info";
        }
    }
    for problem in &problems {
        acc.note_incomplete(
            ErrorCode::AuditFailed,
            DxError::failure(format!("failed to assess {label}: {problem}"))
                .with_location(Some(Location::new("security.toml"))),
        );
    }
    for finding in &unexempted {
        acc.diagnostics.push(vuln_diagnostic(finding, &lock_paths));
    }
    note_unassessed(&label, &unassessed, accepted_packages, acc);
    acc.vuln_findings.extend(unexempted);
}

fn note_unassessed(
    label: &str,
    unassessed: &[Unassessed],
    accepted: &[&PackageException],
    acc: &mut SecurityAcc,
) {
    for item in unassessed {
        let is_accepted = accepted
            .iter()
            .any(|entry| entry.covers_package(label, item));
        if !is_accepted {
            acc.unassessed.push(DxError::failure(format!(
                "incomplete assessment: {} in {label} {item}",
                item.package
            )));
        }
        if let UnassessedReason::Source(ref source) = item.reason
            && let Some(address) = source.acceptable_address()
        {
            let target = PackageTarget {
                package: item.package.clone(),
                revision: item.revision.clone(),
                set: label.to_owned(),
                source: address,
            };
            if !is_accepted {
                acc.private_registry |= matches!(source, PackageSource::PrivateRegistry(_));
                acc.unaccepted.push(target.clone());
            }
            acc.outside_packages.push(target);
        }
    }
    for entry in accepted {
        let is_stale = entry.target.set == label
            && !unassessed
                .iter()
                .any(|item| entry.covers_package(label, item));
        if is_stale {
            let target = entry.entry_label();
            acc.unassessed.push(entry_problem(
                "security.toml",
                entry.line,
                &target,
                &ExceptionProblem::PackageObsolete {
                    target: target.clone(),
                },
            ));
        }
    }
}

fn note_unused_mirrors(policy: &SecurityPolicy, acc: &mut SecurityAcc) {
    for mirror in &policy.registry_mirrors {
        if !acc.mirrored.iter().any(|url| mirror.covers(url)) {
            acc.unassessed.push(entry_problem(
                "security.toml",
                mirror.line(),
                &mirror.address(),
                &ExceptionProblem::MirrorObsolete,
            ));
        }
    }
}

fn remedy(unaccepted: &[PackageTarget], private_registry: bool) -> Option<DxError> {
    let first = unaccepted.first()?;
    let mirror = if private_registry {
        " add the address of a registry that only mirrors the public one to `registry_mirrors` in security.toml,"
    } else {
        ""
    };
    Some(DxError::failure(format!(
        "advisories cover only registry releases; use a release from the registry,{mirror} or accept a package you have reviewed: dx security --accept 'package:{}' --reason '<reason>' --expires <YYYY-MM-DD>",
        first.label().replace('\'', r"'\''")
    )))
}

fn status_and_detail(
    incomplete: Option<&str>,
    secrets: usize,
    vulns: usize,
    uncovered: Option<usize>,
) -> (FamilyStatus, String) {
    let failing = secrets > 0 || vulns > 0 || uncovered.is_some();
    if let Some(problem) = incomplete {
        return (FamilyStatus::Incomplete, problem.to_owned());
    }
    if failing {
        return (
            FamilyStatus::Findings,
            format!(
                "{}, {}, {}",
                counted(secrets, "secret finding", "secret findings"),
                counted(vulns, "vulnerability finding", "vulnerability findings"),
                counted(
                    uncovered.unwrap_or(0),
                    "uncovered file or hub",
                    "uncovered files or hubs"
                )
            ),
        );
    }
    (FamilyStatus::Clean, "clean".to_owned())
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
        location: DxError::from(error).location().cloned(),
        candidates: Vec::new(),
        unchecked: None,
        packages: Vec::new(),
    }
}

pub(crate) fn run_security(inputs: &SecurityInputs<'_>) -> SecurityResult {
    let workspace = inputs.workspace;
    let sets = inputs.sets;
    let fail_on = inputs.fail_on;
    let today = inputs.today;
    let offline = inputs.offline;
    let bazel = inputs.bazel();
    let (secret_findings, secrets_incomplete, diagnostics) = inputs.secrets(&bazel);
    let policy = match audit_policy::load_security_policy(workspace).map_err(AuditError::from) {
        Ok(policy) => policy,
        Err(error) => return policy_failure(&error, diagnostics),
    };
    let names = |is_covered: bool| -> Vec<&str> {
        sets.iter()
            .filter(|target| target.advisory_covered() == is_covered)
            .map(AuditTarget::name)
            .collect()
    };
    let (assessed, unchecked) = (names(true), names(false));
    let is_whole = inputs.scopes.iter().any(|scope| selects_workspace(scope));
    let PolicyChecks {
        accepted_packages,
        live_exceptions,
        problems: exception_problems,
    } = check_policy(
        &policy,
        today,
        &|entry| {
            let set = entry.target.set.as_str();
            unchecked.contains(&set) || is_whole && !assessed.contains(&set)
        },
        &|set| is_whole && !sets.iter().any(|target| target.name() == set),
    );
    let ctx = TargetCtx {
        ask: &advisory_fetch::query,
        workspace,
        policy: &policy,
        accepted_packages: &accepted_packages,
        live_exceptions: &live_exceptions,
        today,
        offline,
    };
    let mut acc = SecurityAcc {
        diagnostics,
        vuln_findings: Vec::new(),
        unassessed: Vec::new(),
        outside_packages: Vec::new(),
        unaccepted: Vec::new(),
        candidates: Vec::new(),
        incomplete: exception_problems
            .into_iter()
            .chain(secrets_incomplete)
            .collect(),
        incomplete_code: ErrorCode::AuditFailed,
        mirrored: Vec::new(),
        private_registry: false,
        unchecked: inputs.found.unchecked.clone(),
    };
    let mut known = FamilyAdvisories::new(workspace, offline, advisory::source_base());
    for target in sets {
        assess_target(&ctx, target, &mut known, &mut acc);
    }
    if is_whole && acc.incomplete.is_empty() {
        note_unused_mirrors(&policy, &mut acc);
    }
    let images = inputs.images(&bazel, &policy, &live_exceptions);
    acc.diagnostics.extend(images.diagnostics);
    acc.candidates.extend(images.candidates);
    for image in &images.excluded {
        acc.unchecked.add_excluded_image(image);
    }
    acc.incomplete.extend(images.incomplete);
    let problems: Vec<DxError> = acc
        .incomplete
        .into_iter()
        .chain(inputs.found.broken.iter().cloned())
        .chain(acc.unassessed)
        .chain(remedy(&acc.unaccepted, acc.private_registry))
        .collect();
    let incomplete = joined(&problems);
    let uncovered_count = inputs.found.uncovered.len();
    acc.diagnostics.extend(
        inputs
            .found
            .uncovered
            .iter()
            .map(|item| item.diagnostic(AuditFamily::Security)),
    );
    let failing_uncovered =
        dx_output::meets_threshold(Severity::Warning, fail_on) && uncovered_count > 0;
    let failing_vuln_count = acc
        .vuln_findings
        .iter()
        .filter(|finding| {
            policy.fails_on(finding.kind) && meets_audit_threshold(finding.level, fail_on)
        })
        .count()
        .saturating_add(images.failing);
    let (status, base_detail) = status_and_detail(
        incomplete.as_ref().map(DxError::message),
        secret_findings.len(),
        failing_vuln_count,
        failing_uncovered.then_some(uncovered_count),
    );
    let mut detail =
        acc.unchecked
            .detail(&base_detail, status == FamilyStatus::Clean, inputs.list_all);
    for row in &images.rows {
        detail.push_str("; ");
        detail.push_str(row);
    }
    SecurityResult {
        status,
        diagnostics: acc.diagnostics,
        detail,
        code: acc.incomplete_code,
        location: incomplete.and_then(|error| error.location().cloned()),
        candidates: acc.candidates,
        unchecked: acc.unchecked.note(),
        packages: acc.outside_packages,
    }
}
