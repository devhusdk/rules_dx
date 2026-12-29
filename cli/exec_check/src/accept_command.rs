use crate::Base;
use crate::accept::{AcceptEnd, AcceptOptions, Accepted, accept_existing};
use core::str;
use dx_diff::{FilePatch, PatchKind, render_patch};
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_exec_core::common::{
    Env, check_stdout_write, emit_built, emit_event, kept_child, refusal_dx_error,
};
use dx_exec_core::failure::{Failure, cancel, error_event_of, report_failure, report_problem};
use dx_exec_quality::accept::{AcceptOutcome, Cause, ChangedFile, LeftReason, ToolOutcome};
use dx_ignore_insert::registered_forms;
use dx_output::{
    DiagnosticEvent, FindingsAcceptedEvent, FinishedCounts, LeftCount, OutputMode,
    command_finished, findings_accepted_event,
};
use dx_plan::resolve::QueryRunner;
use dx_process::operational_code;
use dx_tool_configs::TOOL_CONFIGS;
use std::collections::BTreeMap;
use std::io::Write;

const SHOWN_CAUSES: usize = 3;

pub(crate) fn run_accept(
    base: &Base<'_>,
    query_runner: &dyn QueryRunner,
    reason: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let output = base.request.common.output;
    let diff_only = output == OutputMode::Diff;
    let forms = match registered_forms() {
        Ok(forms) => forms,
        Err(error) => {
            let message = format!("dx has a broken ignore form: {error}");
            let failure = Failure::new(ErrorCode::InvalidResult, &message, operational_code());
            return report_failure(output, out, err, &failure);
        }
    };
    let mut request = base.request.clone();
    if diff_only {
        request.common.output = OutputMode::Text {
            quiet: request.common.quiet,
        };
    }
    let accepted = accept_existing(
        &request,
        &Env {
            query_runner,
            ..base.env(base.nonce, out, err)
        },
        AcceptOptions {
            diff_only,
            forms: &forms,
            reason,
            write: &dx_atomic_fs::write_user_file,
        },
    );
    match accepted {
        Ok(accepted) => {
            let code = deliver(base, &accepted, out, err).unwrap_or_else(|exit| exit);
            drop(accepted);
            code
        }
        Err(error) => refusal_dx_error(output, out, err, &error),
    }
}

fn deliver(
    base: &Base<'_>,
    accepted: &Accepted,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32, i32> {
    let output = base.request.common.output;
    let (last, outcome) = (&accepted.last, &accepted.outcome);
    if output == OutputMode::Diff {
        check_stdout_write(err.write_all(&last.out))?;
    } else {
        check_stdout_write(out.write_all(&last.out))?;
    }
    check_stdout_write(err.write_all(&last.err))?;
    for (tool, found) in &outcome.tools {
        match output {
            OutputMode::Json => emit_built(out, findings_accepted_event(&event_of(tool, found)))?,
            OutputMode::Diff => {
                dx_output::write_stderr(err, format_args!("{}\n", tool_line(tool, found, true)));
            }
            OutputMode::Text { .. } => {
                let line = tool_line(tool, found, false);
                check_stdout_write(writeln!(out, "{line}"))?;
            }
        }
    }
    let problems = problems_of(accepted);
    for problem in &problems {
        report_problem(err, ErrorCode::VerificationFailed, problem);
        if output == OutputMode::Json {
            let failure = Failure::new(ErrorCode::VerificationFailed, problem, 1i32);
            emit_event(out, &error_event_of(&failure)?)?;
        }
    }
    match &accepted.end {
        AcceptEnd::Stopped(signo) => return Ok(cancel(output, out, err, *signo)),
        AcceptEnd::Failed(error) => return Ok(refusal_dx_error(output, out, err, error)),
        AcceptEnd::Complete | AcceptEnd::Incomplete | AcceptEnd::Unchecked => {}
    }
    if output == OutputMode::Diff {
        match patch_of(&outcome.changed) {
            Ok(patch) => check_stdout_write(out.write_all(patch.as_bytes()))?,
            Err(error) => {
                let failure =
                    Failure::new(ErrorCode::DiffFailed, error.message(), operational_code());
                return Ok(report_failure(output, out, err, &failure));
            }
        }
    }
    let phases = last.phases.iter().filter_map(|phase| phase.run);
    let code = phases
        .map(|run| run.code)
        .find(|code| *code != 0i32)
        .unwrap_or_else(|| {
            let failed = accepted.end != AcceptEnd::Complete || last.unplaced_files;
            i32::from(failed || !problems.is_empty())
        });
    if output == OutputMode::Json {
        let finished = command_finished(
            code,
            &FinishedCounts {
                actions: base.actions.total(),
                bes_url: base.actions.bes_url(),
                phases: last.walls.clone(),
                results_complete: Some(last.complete()),
                ..FinishedCounts::default()
            },
        );
        if let Err(exit) = emit_event(out, &finished) {
            return Ok(kept_child(err, code, exit));
        }
    }
    Ok(code)
}

fn problems_of(accepted: &Accepted) -> Vec<String> {
    let AcceptOutcome {
        causes,
        not_restored,
        ..
    } = &accepted.outcome;
    let mut problems = Vec::new();
    if !causes.is_empty() {
        let mut named: Vec<String> = causes.iter().take(SHOWN_CAUSES).map(cause_text).collect();
        let more = causes.len().saturating_sub(SHOWN_CAUSES);
        if more > 0 {
            named.push(format!("{more} more"));
        }
        problems.push(format!(
            "dx took ignores back because the check result changed: {}",
            named.join(", ")
        ));
    }
    match accepted.end {
        AcceptEnd::Incomplete => {
            problems.push("the check did not finish, so dx accepted nothing".to_owned());
        }
        AcceptEnd::Unchecked => problems.push(
            "dx took ignores back after its last check, so the findings above are not the current \
             ones: run `dx check` again"
                .to_owned(),
        ),
        AcceptEnd::Complete | AcceptEnd::Failed(_) | AcceptEnd::Stopped(_) => {}
    }
    if !not_restored.is_empty() {
        let paths: Vec<&str> = not_restored.iter().map(String::as_str).collect();
        problems.push(format!("dx could not put back {}", paths.join(" ")));
    }
    problems
}

fn cause_text(cause: &Cause) -> String {
    match cause {
        Cause::Appeared(finding) => format!("{} appeared", finding_text(finding)),
        Cause::Disappeared(finding) => format!("{} disappeared", finding_text(finding)),
        Cause::Generation => "the generated files are out of date".to_owned(),
    }
}

fn finding_text(finding: &DiagnosticEvent) -> String {
    let mut text = finding.tool.clone();
    if let Some(rule) = &finding.rule {
        text.push(' ');
        text.push_str(rule);
    }
    if let Some(path) = &finding.path {
        text.push_str(" in ");
        text.push_str(path);
    }
    text
}

fn left_counts(found: &ToolOutcome) -> Vec<(LeftReason, u64)> {
    let mut counts: BTreeMap<&str, (LeftReason, u64)> = BTreeMap::new();
    for left in &found.left {
        let entry = counts
            .entry(left.reason.name())
            .or_insert((left.reason, 0u64));
        entry.1 = entry.1.saturating_add(1);
    }
    counts.into_values().collect()
}

fn event_of(tool: &str, found: &ToolOutcome) -> FindingsAcceptedEvent {
    let left = left_counts(found)
        .into_iter()
        .map(|(reason, count)| LeftCount {
            count,
            reason: reason.name().to_owned(),
        });
    FindingsAcceptedEvent {
        accepted: u64::try_from(found.accepted.len()).unwrap_or(u64::MAX),
        left: left.collect(),
        tool: tool.to_owned(),
    }
}

fn tool_line(tool: &str, found: &ToolOutcome, diff_only: bool) -> String {
    let accepted = found.accepted.len();
    let verb = if diff_only {
        "would accept"
    } else {
        "accepted"
    };
    let mut line = format!("{tool}: {verb} {accepted}, left {}", found.left.len());
    if found.left.is_empty() {
        return line;
    }
    let reasons: Vec<String> = left_counts(found)
        .into_iter()
        .map(|(reason, count)| format!("{count}: {}", reason.text()))
        .collect();
    line = format!("{line} ({})", reasons.join("; "));
    let config = TOOL_CONFIGS
        .iter()
        .find(|config| config.id == tool && !config.rule_keys.is_empty())
        .map(|config| config.root_name)
        .filter(|name| !name.is_empty());
    match config {
        Some(name) => format!("{line}; to turn a rule off, edit {name}"),
        None => line,
    }
}

fn patch_of(changed: &[ChangedFile]) -> Result<String, DxError> {
    let text = |file: &ChangedFile, bytes: &'_ [u8]| {
        str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|error| DxError::usage(format!("cannot show {}: {error}", file.path)))
    };
    let owned = changed
        .iter()
        .map(|file| Ok((text(file, &file.original)?, text(file, &file.written)?)))
        .collect::<Result<Vec<(String, String)>, DxError>>()?;
    let patches: Vec<FilePatch<'_>> = changed
        .iter()
        .zip(&owned)
        .map(|(file, (original, candidate))| FilePatch {
            candidate,
            kind: PatchKind::Modify,
            original,
            path: &file.path,
        })
        .collect();
    render_patch(&patches)
        .map_err(|error| DxError::usage(format!("failed to render patch: {error}")))
}
