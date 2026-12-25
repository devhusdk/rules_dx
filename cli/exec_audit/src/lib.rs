extern crate alloc;

mod advisory_live;

#[cfg(test)]
#[path = "audit_tests.rs"]
mod tests;

mod audit_accept;
mod audit_cyclonedx;
mod audit_error;
mod audit_families;
mod audit_images;
mod audit_license;
mod audit_locks;
mod audit_reports;
mod audit_secrets;
mod audit_security;
mod audit_spdx;
mod audit_thresholds;
mod audit_uncovered;
mod package_origins;

pub use audit_error::AuditError;
pub use audit_locks::resolve_configured_audit_sets;
pub use audit_reports::audit_clean_code;
pub use audit_secrets::{SecretsScan, excluded_dirs, run_secrets};
pub use audit_thresholds::{load_license_policy, tier_for_roots};
pub use package_origins::{origin_of_addition, package_origins};

#[cfg(test)]
use audit_locks::parse_locked_for_configured;
#[cfg(test)]
use audit_security::uncovered_message;
#[cfg(test)]
use dx_exec_reports::pinned_tool::QueryBazel;

use crate::audit_families::AuditInputs;
use crate::audit_families::FamilyRun;
use crate::audit_families::audit_family_of;
use crate::audit_families::audit_request;
use crate::audit_families::run_families;
use crate::audit_locks::AuditTarget;
use crate::audit_locks::no_dependency_sets;
use crate::audit_reports::AuditSummary;
use crate::audit_reports::ReportCtx;
use crate::audit_reports::emit_diagnostics;
use crate::audit_reports::json_summary;
use crate::audit_reports::report_accepted;
use crate::audit_reports::report_write_failed;
use crate::audit_reports::run_summary_line;
use crate::audit_reports::severity_counts;
use crate::audit_reports::text_summary;
use crate::audit_reports::write_reports;
use crate::audit_uncovered::{AuditTree, Uncovered};
use core::mem;
use dx_adopt::SourceTree;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::{DependencySet, ResolvedSet};
use dx_audit::DEFAULT_SCOPE;
use dx_audit::exception::{UncoveredAcceptance, validate_uncovered};
use dx_audit::outcome;
use dx_audit::outcome::AuditReport;
use dx_error::{DxError, EXIT_FAILURE};
use dx_exec_core::audit_policy;
use dx_exec_core::common::Env;
use dx_exec_core::common::check_stdout_write;
use dx_exec_core::common::emit_built;
use dx_exec_core::common::pre_exec;
use dx_exec_core::common::{Failure, report_failure};
use dx_output::OutputMode;
use dx_output::command_started;
use dx_plan::args::Command;
use dx_plan::args::Invocation;
use dx_plan::reports::Destination;
use dx_plan::reports::PlannedReport;
use dx_plan::reports::plan_reports;
use dx_plan::resolve::{QueryRunner, exclude};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;

struct LoadedAudit {
    configured_sets: Vec<ResolvedSet>,
    excludes: Vec<String>,
    uncovered: Vec<Uncovered>,
}

#[derive(Clone, Copy)]
struct OutputFlags {
    stdout_report: bool,
    verbose: bool,
}

fn check_uncovered(workspace: &Path, found: &[Uncovered], today: &str) -> Result<(), Failure> {
    if found.is_empty() {
        return Ok(());
    }
    let policy = audit_policy::load_security_policy(workspace).map_err(|problem| {
        let error = AuditError::from(problem);
        Failure::new(error.code(), &error.to_string(), EXIT_FAILURE)
            .with_location(DxError::from(&error).location().cloned())
    })?;
    let accepted: Vec<&UncoveredAcceptance> = policy
        .uncovered
        .iter()
        .filter(|entry| validate_uncovered(entry, today).is_ok())
        .collect();
    let open = found
        .iter()
        .find(|item| !accepted.iter().any(|entry| item.is_accepted(entry)));
    open.map_or(Ok(()), |item| {
        let error = item.without_sets();
        Err(Failure::invalid_arguments(&error.to_string()).with_location(error.location().cloned()))
    })
}

fn load_audit(
    invocation: &Invocation,
    tree: &SourceTree,
    effective: &[String],
    query_runner: &dyn QueryRunner,
    today: &str,
) -> Result<LoadedAudit, Failure> {
    let workspace = tree.root();
    let maybe_registry =
        dependency_sets::load(workspace).map_err(|error| Failure::dependency_sets(&error))?;
    let excludes = exclude::load(tree).map_err(|error| Failure::resolve(&error))?;
    let Some(registry) = maybe_registry else {
        if effective.iter().any(|scope| scope != DEFAULT_SCOPE) {
            return Err(Failure::invalid_arguments(&no_dependency_sets()));
        }
        let sources = AuditTree::new(workspace, &excludes, query_runner);
        let uncovered = audit_uncovered::find_uncovered(&sources, &BTreeSet::new())
            .map_err(|error| Failure::dependency_sets(&error))?;
        let accepting = invocation.command == Command::Security && !invocation.accept.is_empty();
        if !accepting {
            check_uncovered(workspace, &uncovered, today)?;
        }
        return Ok(LoadedAudit {
            configured_sets: Vec::new(),
            excludes,
            uncovered,
        });
    };
    let configured_sets = resolve_configured_audit_sets(&registry, effective, &excludes)
        .map_err(|error| Failure::invalid_arguments(&error.to_string()))?;
    let uncovered = if invocation.command == Command::Security {
        let audited: Vec<&DependencySet> = registry
            .sets
            .iter()
            .filter(|set| !audit_locks::is_excluded(set, &excludes))
            .collect();
        let mut members = Vec::new();
        for set in &audited {
            match dependency_sets::locked_members(workspace, set) {
                Ok(found) => members.extend(found),
                Err(error) if configured_sets.iter().all(|run| run.name != set.name) => {
                    return Err(Failure::dependency_sets(&error));
                }
                Err(_) => {}
            }
        }
        let owned: BTreeSet<&str> = audited
            .iter()
            .flat_map(|set| set.locks.iter().chain(&set.manifests))
            .chain(&members)
            .map(String::as_str)
            .collect();
        let sources = AuditTree::new(workspace, &excludes, query_runner);
        audit_uncovered::find_uncovered(&sources, &owned)
            .map_err(|error| Failure::dependency_sets(&error))?
    } else {
        Vec::new()
    };
    Ok(LoadedAudit {
        configured_sets,
        excludes,
        uncovered,
    })
}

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
    let today = audit_policy::today_utc(audit_today);
    let loaded = match load_audit(invocation, env.tree, &effective, query_runner, &today) {
        Ok(loaded) => loaded,
        Err(failure) => return report_failure(invocation.output, out, err, &failure),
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
        uncovered: &loaded.uncovered,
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
