use crate::audit_cyclonedx;
use crate::audit_families::FamilyRun;
use crate::audit_spdx;
use alloc::collections::BTreeMap;
use dx_audit::AuditFamily;
use dx_audit::outcome::AuditReport;
use dx_audit::outcome::FamilyStatus;
use dx_audit::vuln::VULN_RULE_PREFIX;
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::common;
use dx_exec_core::common::ReportWriteError;
use dx_exec_core::common::check_stdout_write;
use dx_exec_core::common::emit_built;
use dx_exec_core::common::emit_event;
use dx_exec_core::common::offline_summary;
use dx_exec_core::common::report_dx_error;
use dx_exec_core::common::report_failed;
use dx_exec_core::common::text_finding;
use dx_exec_core::common::write_report_document;
use dx_exec_core::failure::report_next;
use dx_exec_core::guidance::REPORT_BUG_NEXT;
use dx_exec_core::guidance::sarif_render_next;
use dx_output::DiagnosticEvent;
use dx_output::FindingRecord;
use dx_output::FinishedCounts;
use dx_output::NoticeEvent;
use dx_output::OutputMode;
use dx_output::Severity;
use dx_output::command_finished;
use dx_output::diagnostic_event;
use dx_output::located_event;
use dx_output::notice_event;
use dx_output::report_event;
use dx_plan::args::Invocation;
use dx_plan::reports;
use dx_plan::reports::Destination;
use dx_plan::reports::PlannedReport;
use std::env;
use std::io::Write;
use std::path::Path;

pub(crate) struct ReportCtx<'input> {
    pub(crate) effective: &'input [String],
    pub(crate) invocation: &'input Invocation,
    pub(crate) run: &'input FamilyRun,
    pub(crate) sarif_complete: bool,
    pub(crate) today: &'input str,
    pub(crate) verbose: bool,
    pub(crate) workspace: &'input Path,
}

pub(crate) struct AuditSummary<'input> {
    pub(crate) complete: bool,
    pub(crate) counts: [u64; 3],
    pub(crate) effective: &'input [String],
    pub(crate) exit: i32,
    pub(crate) invocation: &'input Invocation,
    pub(crate) report: &'input AuditReport,
    pub(crate) run: &'input FamilyRun,
    pub(crate) verbose: bool,
}

impl AuditSummary<'_> {
    fn failure_code(&self, family_name: &str) -> ErrorCode {
        self.run
            .family_codes
            .get(family_name)
            .copied()
            .unwrap_or(ErrorCode::AuditFailed)
    }
    pub(crate) fn message(&self, family_name: &str, fallback: &str) -> String {
        self.run
            .family_messages
            .get(family_name)
            .cloned()
            .unwrap_or_else(|| fallback.to_owned())
    }
}

pub(crate) fn report_accepted(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    accepted: Result<Vec<String>, DxError>,
) -> i32 {
    let lines = match accepted {
        Ok(lines) => lines,
        Err(error) => {
            return report_dx_error(
                invocation.output,
                out,
                err,
                ErrorCode::InvalidArguments,
                &error,
            );
        }
    };
    if invocation.output == OutputMode::Json {
        for line in lines {
            let notice = notice_event(&NoticeEvent {
                related_command: Some(invocation.command.name().to_owned()),
                ..NoticeEvent::info(NoticeCode::AuditAccepted, line)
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

pub(crate) fn emit_diagnostics(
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
                        located_event(
                            ErrorCode::InvalidResult,
                            &format!("invalid {} finding: {error}", diagnostic.tool),
                            None,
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

fn fail_render(
    out: &mut dyn Write,
    err: &mut dyn Write,
    ctx: &ReportCtx<'_>,
    message: &str,
    next: &str,
) -> Result<bool, i32> {
    report_failed(out, err, ctx.invocation.output, message, next)?;
    Ok(false)
}

fn fail_write(
    out: &mut dyn Write,
    err: &mut dyn Write,
    ctx: &ReportCtx<'_>,
    name: &str,
    error: &ReportWriteError,
) -> Result<bool, i32> {
    common::report_write_failed(out, err, ctx.invocation.output, name, error)?;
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
            return fail_render(
                out,
                err,
                ctx,
                &format!("failed to render {name} report: {error}"),
                REPORT_BUG_NEXT,
            );
        }
    };
    if let Err(error) = write_report_document(out, ctx.workspace, &planned.destination, &document) {
        return fail_write(out, err, ctx, name, &error);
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
    let noted_tool = if ctx.run.sarif_tools.contains(VULN_RULE_PREFIX) {
        VULN_RULE_PREFIX
    } else {
        "license"
    };
    let notes: BTreeMap<String, Vec<String>> = ctx
        .run
        .unchecked
        .iter()
        .map(|note| (noted_tool.to_owned(), vec![note.clone()]))
        .collect();
    let document = match reports::render_sarif_with_notes(
        &tools,
        &ctx.run.diagnostics,
        &snapshots,
        ctx.sarif_complete,
        &notes,
    ) {
        Ok(document) => document,
        Err(error) => {
            return fail_render(
                out,
                err,
                ctx,
                &format!("failed to render SARIF report: {error}"),
                sarif_render_next(&error),
            );
        }
    };
    if let Err(error) = write_report_document(out, ctx.workspace, &planned.destination, &document) {
        return fail_write(out, err, ctx, "sarif", &error);
    }
    announce_report(out, ctx, planned, "sarif", ctx.sarif_complete)?;
    Ok(true)
}

pub(crate) fn write_reports(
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

fn write_failed_family(err: &mut dyn Write, code: ErrorCode, family_name: &str, message: &str) {
    for line in message.lines() {
        dx_output::write_stderr(
            err,
            format_args!("dx: {}: audit {family_name}: {line}\n", code.name()),
        );
    }
    report_next(err, code);
}

#[inline]
#[must_use]
pub const fn audit_clean_code(family: AuditFamily) -> NoticeCode {
    match family {
        AuditFamily::Security => NoticeCode::AuditSecurityClean,
        AuditFamily::License => NoticeCode::AuditLicenseClean,
    }
}

pub(crate) fn json_summary(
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
                    ..NoticeEvent::info(
                        if summary.run.unchecked.is_some() {
                            NoticeCode::AuditNotChecked
                        } else {
                            audit_clean_code(outcome.family)
                        },
                        message,
                    )
                }),
            )?,
            FamilyStatus::Findings | FamilyStatus::Incomplete => {
                let code = summary.failure_code(family_name);
                emit_built(
                    out,
                    located_event(
                        code,
                        &format!("audit {family_name}: {message}"),
                        summary.run.family_locations.get(family_name),
                    ),
                )?;
                write_failed_family(err, code, family_name, &message);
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

pub(crate) fn text_summary(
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
                } else if summary.run.unchecked.is_some() {
                    dx_output::write_stderr(err, format_args!("audit {family_name}: {message}\n"));
                }
            }
            FamilyStatus::Findings | FamilyStatus::Incomplete => {
                let code = summary.failure_code(family_name);
                write_failed_family(err, code, family_name, &message);
            }
        }
    }
    if summary.verbose {
        let passed = summary
            .report
            .outcomes
            .iter()
            .filter(|outcome| outcome.status == FamilyStatus::Clean)
            .count();
        let failed = summary.report.outcomes.len().saturating_sub(passed);
        check_stdout_write(writeln!(
            out,
            "dx security/license: {passed} {}, {failed} failed",
            if passed > 0 && summary.run.unchecked.is_some() {
                "partly checked"
            } else {
                "clean"
            }
        ))?;
    }
    Ok(())
}

pub(crate) fn severity_counts(diagnostics: &[DiagnosticEvent]) -> [u64; 3] {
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

pub(crate) fn run_summary_line(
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
    offline_summary(
        format!("Running audit {families} for {scopes}"),
        invocation.offline,
    )
}

pub(crate) fn report_write_failed(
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
