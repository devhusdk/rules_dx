use crate::audit_accept::Acceptance;
use crate::audit_accept::LicenseCandidate;
use crate::audit_accept::Rejected;
use crate::audit_accept::accept_license;
use crate::audit_accept::accept_security;
use crate::audit_license::CrateLicenseBuild;
use crate::audit_license::run_license;
use crate::audit_locks::AuditTarget;
use crate::audit_security::SecurityInputs;
use crate::audit_security::run_security;
use crate::audit_uncovered::FoundFiles;
use alloc::collections::BTreeMap;
use alloc::collections::BTreeSet;
use dx_audit::outcome::FamilyOutcome;
use dx_audit::outcome::FamilyStatus;
use dx_error::code::ErrorCode;
use dx_error::{DxError, Location};
use dx_output::DiagnosticEvent;
use dx_output::OutputMode;
use dx_plan::args::Command;
use dx_plan::args::Invocation;
use dx_plan::resolve::QueryRunner;
use std::path::Path;

pub(crate) struct LicenseResult {
    pub(crate) candidates: Vec<LicenseCandidate>,
    pub(crate) code: ErrorCode,
    pub(crate) detail: String,
    pub(crate) diagnostics: Vec<DiagnosticEvent>,
    pub(crate) location: Option<Location>,
    pub(crate) status: FamilyStatus,
    pub(crate) unchecked: Option<String>,
}

pub(crate) struct AuditInputs<'input> {
    pub(crate) effective: &'input [String],
    pub(crate) excludes: &'input [String],
    pub(crate) found: &'input FoundFiles,
    pub(crate) license_roots: &'input [String],
    pub(crate) nonce: u64,
    pub(crate) pid: u32,
    pub(crate) query_runner: &'input dyn QueryRunner,
    pub(crate) runner: &'input dyn dx_process::Runner,
    pub(crate) sets: &'input [AuditTarget<'input>],
    pub(crate) targets: &'input [String],
    pub(crate) temp_dir: &'input Path,
    pub(crate) today: &'input str,
    pub(crate) workspace: &'input Path,
}

#[derive(Default)]
pub(crate) struct FamilyRun {
    pub(crate) accepted: Option<Result<Vec<String>, Rejected>>,
    pub(crate) any_incomplete: bool,
    pub(crate) diagnostics: Vec<DiagnosticEvent>,
    pub(crate) family_codes: BTreeMap<String, ErrorCode>,
    pub(crate) family_locations: BTreeMap<String, Location>,
    pub(crate) family_messages: BTreeMap<String, String>,
    pub(crate) outcomes: Vec<FamilyOutcome>,
    pub(crate) sarif_tools: BTreeSet<String>,
    pub(crate) unchecked: Option<String>,
}

impl FamilyRun {
    fn record(
        &mut self,
        family: dx_audit::AuditFamily,
        status: FamilyStatus,
        detail: String,
        code: ErrorCode,
        location: Option<Location>,
    ) {
        if status == FamilyStatus::Incomplete {
            self.any_incomplete = true;
        }
        self.family_messages
            .extend([(family.as_str().to_owned(), detail)]);
        self.family_codes
            .extend([(family.as_str().to_owned(), code)]);
        self.family_locations
            .extend(location.map(|place| (family.as_str().to_owned(), place)));
        self.outcomes.push(FamilyOutcome { family, status });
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

pub(crate) const fn audit_family_of(command: Command) -> Option<dx_audit::AuditFamily> {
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
        | Command::Add
        | Command::Remove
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

fn rejection_of(
    family: dx_audit::AuditFamily,
    status: FamilyStatus,
    detail: &str,
    code: ErrorCode,
    location: Option<&Location>,
) -> Option<Rejected> {
    (status == FamilyStatus::Incomplete).then(|| Rejected {
        code,
        error: DxError::failure(format!("audit {}: {detail}", family.as_str()))
            .with_location(location.cloned()),
    })
}

fn lists_all(invocation: &Invocation) -> bool {
    invocation.verbose || invocation.output == OutputMode::Json
}

fn run_security_family(invocation: &Invocation, audit: &AuditInputs<'_>, run: &mut FamilyRun) {
    let result = run_security(&SecurityInputs {
        workspace: audit.workspace,
        runner: audit.runner,
        temp_dir: audit.temp_dir,
        pid: audit.pid,
        nonce: audit.nonce,
        sets: audit.sets,
        scopes: audit.targets,
        excludes: audit.excludes,
        fail_on: invocation.fail_on,
        found: audit.found,
        list_all: lists_all(invocation),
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
                incomplete: rejection_of(
                    dx_audit::AuditFamily::Security,
                    result.status,
                    &result.detail,
                    result.code,
                    result.location.as_ref(),
                ),
            },
            &result.candidates,
            &result.packages,
        ));
    }
    for tool in ["gitleaks", "trivy", "vuln"] {
        run.sarif_tools.extend([tool.to_owned()]);
    }
    run.diagnostics.extend(result.diagnostics);
    run.unchecked = result.unchecked;
    run.record(
        dx_audit::AuditFamily::Security,
        result.status,
        result.detail,
        result.code,
        result.location,
    );
}

fn run_license_family(invocation: &Invocation, audit: &AuditInputs<'_>, run: &mut FamilyRun) {
    let result = run_license(
        audit.workspace,
        audit.sets,
        audit.found,
        audit.license_roots,
        invocation.fail_on,
        audit.today,
        &CrateLicenseBuild {
            bazel_options: invocation.raw_bazel_options(),
            excludes: audit.excludes,
            nonce: audit.nonce,
            offline: invocation.offline,
            pid: audit.pid,
            queries: audit.query_runner,
            runner: audit.runner,
            startup: &invocation.bazel_startup_options,
            list_all: lists_all(invocation),
            registry_manifests: &|urls| audit.query_runner.fetch_registry_files(urls),
            temp_dir: audit.temp_dir,
        },
    );
    if let Some((specs, reason, expires)) = accept_request(invocation) {
        run.accepted = Some(accept_license(
            audit.workspace,
            &Acceptance {
                specs,
                reason,
                expires,
                today: audit.today,
                incomplete: rejection_of(
                    dx_audit::AuditFamily::License,
                    result.status,
                    &result.detail,
                    result.code,
                    result.location.as_ref(),
                ),
            },
            &result.candidates,
        ));
    }
    run.sarif_tools.extend(["license".to_owned()]);
    run.unchecked = result.unchecked;
    run.diagnostics.extend(result.diagnostics);
    run.record(
        dx_audit::AuditFamily::License,
        result.status,
        result.detail,
        result.code,
        result.location,
    );
}

pub(crate) fn audit_request(
    invocation: &Invocation,
    family: dx_audit::AuditFamily,
) -> dx_audit::AuditRequest {
    dx_audit::AuditRequest {
        families: vec![family],
        scope: if invocation.targets.is_empty() {
            dx_audit::AuditScope::Default
        } else {
            dx_audit::AuditScope::Only(invocation.targets.clone())
        },
    }
}

pub(crate) fn run_families(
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
