extern crate alloc;

mod advisory_live;

#[cfg(test)]
#[path = "audit_tests.rs"]
mod tests;

mod audit_accept;
mod audit_bazel_licenses;
mod audit_error;
mod audit_families;
mod audit_images;
mod audit_license;
mod audit_lock_files;
mod audit_locks;
mod audit_reports;
mod audit_secrets;
mod audit_security;
mod audit_thresholds;
mod audit_unchecked;
mod audit_uncovered;
mod go_builds;
mod npm_advice;
mod package_origins;

pub use audit_error::AuditError;
pub use audit_lock_files::{lock_lines, scope_gaps};
pub use audit_reports::audit_clean_code;
pub use audit_secrets::{SecretsScan, excluded_dirs, run_secrets};
pub use audit_thresholds::{load_license_policy, tier_for_roots};
pub use package_origins::{lock_packages, origin_of_addition, package_origins, version_files};

#[cfg(test)]
use audit_locks::parse_locked_for_configured;
#[cfg(test)]
use dx_exec_reports::pinned_tool::QueryBazel;

use crate::audit_families::AuditInputs;
use crate::audit_families::FamilyRun;
use crate::audit_families::audit_family_of;
use crate::audit_families::audit_request;
use crate::audit_families::run_families;
use crate::audit_lock_files::{choose_lock_files, module_set, note_gaps};
use crate::audit_locks::AuditTarget;
use crate::audit_reports::AuditSummary;
use crate::audit_reports::ReportCtx;
use crate::audit_reports::emit_diagnostics;
use crate::audit_reports::json_summary;
use crate::audit_reports::report_accepted;
use crate::audit_reports::run_summary_line;
use crate::audit_reports::severity_counts;
use crate::audit_reports::text_summary;
use crate::audit_reports::write_reports;
use crate::audit_uncovered::{AuditTree, FoundFiles};
use crate::go_builds::read_go_builds;
use core::mem;
use dx_adopt::SourceTree;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::{DependencySet, Registry, ResolvedSet};
use dx_audit::DEFAULT_SCOPE;
use dx_audit::locks::GoBuilds;
use dx_audit::outcome;
use dx_audit::outcome::AuditReport;
use dx_ecosystems::Ecosystem;
use dx_error::code::ErrorCode;
use dx_error::{DxError, EXIT_FAILURE};
use dx_exec_core::audit_policy;
use dx_exec_core::common::Env;
use dx_exec_core::common::check_stdout_write;
use dx_exec_core::common::emit_built;
use dx_exec_core::common::pre_exec;
use dx_exec_core::common::{Failure, report_failure};
use dx_exec_core::lock_scope::LockScope;
use dx_output::OutputMode;
use dx_output::command_started;
use dx_plan::args::Command;
use dx_plan::args::Invocation;
use dx_plan::reports::Destination;
use dx_plan::reports::PlannedReport;
use dx_plan::reports::plan_reports;
use dx_plan::resolve::{QueryRunner, exclude};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

struct LoadedAudit {
    configured_sets: Vec<ResolvedSet>,
    excludes: Vec<String>,
    found: FoundFiles,
    go_builds: BTreeMap<String, GoBuilds>,
    license_roots: Vec<String>,
    lock_lines: Vec<String>,
    targets: Vec<String>,
}

#[derive(Clone, Copy)]
struct OutputFlags {
    stdout_report: bool,
    verbose: bool,
}

fn check_found(found: &FoundFiles) -> Result<(), Failure> {
    if let Some(item) = found.uncovered.first() {
        let error = item.without_sets();
        return Err(
            Failure::invalid_arguments(&error.to_string()).with_location(error.location().cloned())
        );
    }
    found.broken.first().map_or(Ok(()), |error| {
        Err(
            Failure::new(ErrorCode::AuditFailed, error.message(), EXIT_FAILURE)
                .with_location(error.location().cloned()),
        )
    })
}

fn license_roots(chosen: &LockScope<'_>) -> Vec<String> {
    let mut roots = chosen.targets.clone();
    if chosen.names_sets || roots.is_empty() {
        roots.push(DEFAULT_SCOPE.to_owned());
    }
    roots
}

fn load_audit(
    invocation: &Invocation,
    tree: &SourceTree,
    effective: &[String],
    query_runner: &dyn QueryRunner,
) -> Result<LoadedAudit, Failure> {
    let workspace = tree.root();
    let registry = dependency_sets::load(workspace)
        .map_err(|error| Failure::dependency_sets(&error))?
        .unwrap_or(Registry { sets: Vec::new() });
    let excludes = exclude::load(tree).map_err(|error| Failure::resolve(&error))?;
    let modules = module_set(invocation.command, workspace, &registry, effective);
    let mut chosen = choose_lock_files(
        invocation.command,
        tree,
        query_runner,
        &invocation.bazel_startup_options,
        &registry,
        effective,
        matches!(modules, Ok(Some(_))),
    )?;
    let mut configured_sets: Vec<ResolvedSet> = mem::take(&mut chosen.selected)
        .into_iter()
        .map(|target| target.set)
        .collect();
    let unchecked_modules = modules.as_ref().err().copied();
    configured_sets.extend(modules.ok().flatten());
    let is_in_run = |set: &DependencySet| configured_sets.iter().any(|run| run.name == set.name);
    let mut broken = Vec::new();
    let mut members = Vec::new();
    for set in &registry.sets {
        match dependency_sets::locked_members(workspace, set) {
            Ok(paths) => members.extend(paths),
            Err(error) if !is_in_run(set) => return Err(Failure::dependency_sets(&error)),
            Err(error) => {
                let problem = DxError::from(&error);
                let is_lock = problem
                    .location()
                    .is_some_and(|place| set.locks.iter().any(|lock| lock == place.file()));
                if !is_lock {
                    broken.push(problem);
                }
            }
        }
    }
    let owned: BTreeSet<&str> = registry
        .sets
        .iter()
        .flat_map(|set| {
            let read_with_lock = if set.ecosystem == Ecosystem::Npm {
                1
            } else {
                set.manifests.len()
            };
            set.locks
                .iter()
                .chain(set.manifests.iter().take(read_with_lock))
        })
        .chain(&members)
        .map(String::as_str)
        .collect();
    let mut found = AuditTree::new(tree, &excludes, query_runner)
        .search(&owned)
        .map_err(|error| Failure::dependency_sets(&error))?;
    let accepting = invocation.command == Command::Security && !invocation.accept.is_empty();
    if registry.sets.is_empty() && !accepting {
        check_found(&found)?;
    }
    found.broken.extend(broken);
    note_gaps(&chosen, &mut found.unchecked);
    if let Some(reason) = unchecked_modules {
        found.unchecked.add_modules(reason);
    }
    let go_builds = read_go_builds(
        workspace,
        query_runner,
        &invocation.bazel_startup_options,
        registry.sets.iter().filter(|set| is_in_run(set)),
        &mut found,
    );
    Ok(LoadedAudit {
        configured_sets,
        excludes,
        found,
        go_builds,
        license_roots: license_roots(&chosen),
        lock_lines: lock_lines(&chosen),
        targets: chosen.targets,
    })
}

#[inline]
#[must_use]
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
    let loaded = match load_audit(invocation, env.tree, &effective, query_runner) {
        Ok(loaded) => loaded,
        Err(failure) => return report_failure(invocation.output, out, err, &failure),
    };
    let sets: Vec<AuditTarget<'_>> = loaded
        .configured_sets
        .iter()
        .map(|set| AuditTarget {
            go_builds: loaded.go_builds.get(&set.name),
            set,
        })
        .collect();
    if invocation.output == OutputMode::Json
        && let Err(code) = emit_built(out, command_started(invocation.command.name(), "default"))
    {
        return code;
    }
    if invocation.output != OutputMode::Json && verbose {
        if let Err(code) = check_stdout_write(writeln!(out, "{summary}")) {
            return code;
        }
        for line in &loaded.lock_lines {
            if let Err(code) = check_stdout_write(writeln!(out, "{line}")) {
                return code;
            }
        }
    }
    let inputs = AuditInputs {
        effective: &effective,
        excludes: &loaded.excludes,
        license_roots: &loaded.license_roots,
        nonce,
        pid,
        query_runner,
        runner,
        sets: &sets,
        targets: &loaded.targets,
        temp_dir,
        today: &today,
        found: &loaded.found,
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
        invocation,
        run: &run,
        sarif_complete,
        verbose: flags.verbose,
        workspace: audit.workspace,
    };
    let written = match write_reports(out, err, &ctx, planned_reports) {
        Ok(written) => written,
        Err(code) => return code,
    };
    if !written {
        exit = 1i32;
    }
    let summary = AuditSummary {
        complete: sarif_complete && written,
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
        text_summary(out, err, &summary).and_then(|()| {
            if written || !flags.verbose {
                return Ok(());
            }
            check_stdout_write(writeln!(out, "dx security/license: report write failed"))
        })
    };
    finished.map_or_else(|code| code, |()| exit)
}
