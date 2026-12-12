use super::CODE_UPDATE_PR;
use super::CODE_UPDATE_PR_FAILED;
use super::CODE_UPDATE_PR_LOOKUP;
use super::CODE_UPDATE_PR_SKIPPED;
use super::Outcome;
use core::fmt::Display;
use dx_exec_core::common::check_stdout_write;
use dx_exec_core::common::emit_built;
use dx_output::FinishedCounts;
use dx_output::NoticeEvent;
use dx_output::command_finished;
use dx_output::error_event;
use dx_output::notice_event;
use dx_update::discover::Candidate;
use dx_update::discover::LookupError;
use std::io::Write;

pub(super) fn report_outcomes(
    out: &mut dyn Write,
    err: &mut dyn Write,
    outcomes: &[Outcome],
    errors: &[LookupError],
    json: bool,
) -> i32 {
    let failed = outcomes.iter().any(|outcome| outcome.result.is_err());
    let exit = i32::from(failed || !errors.is_empty());
    for error in errors {
        dx_output::write_stderr(
            err,
            format_args!(
                "dx: {CODE_UPDATE_PR_LOOKUP}: {}:{} ({})\n",
                error.set, error.package, error.reason
            ),
        );
    }
    if let Err(code) = emit(out, outcomes, json, exit) {
        return code;
    }
    exit
}

pub(super) fn emit_skip(
    out: &mut dyn Write,
    json: bool,
    ch: &Candidate,
    reason: &dyn Display,
) -> Result<(), i32> {
    let line = format!(
        "skipped {}:{} {} -> {}: {}",
        ch.set, ch.package, ch.current, ch.latest, reason
    );
    if json {
        emit_built(
            out,
            notice_event(&NoticeEvent {
                scope: Some(vec![format!("{}:{}", ch.set, ch.package)]),
                ..NoticeEvent::info(CODE_UPDATE_PR_SKIPPED, line)
            }),
        )
    } else {
        check_stdout_write(writeln!(out, "{line}"))
    }
}

pub(super) fn emit(
    out: &mut dyn Write,
    outcomes: &[Outcome],
    json: bool,
    exit: i32,
) -> Result<(), i32> {
    if outcomes.is_empty() && !json {
        return check_stdout_write(writeln!(out, "nothing is outdated"));
    }
    for outcome in outcomes {
        match (outcome.result.as_ref(), json) {
            (Ok(message), true) => emit_built(
                out,
                notice_event(&NoticeEvent {
                    scope: Some(vec![outcome.branch.clone()]),
                    ..NoticeEvent::info(CODE_UPDATE_PR, format!("{}: {message}", outcome.branch))
                }),
            )?,
            (Err(reason), true) => emit_built(
                out,
                error_event(
                    CODE_UPDATE_PR_FAILED,
                    &format!("{}: {reason}", outcome.branch),
                    None,
                    None,
                    Some("execute"),
                ),
            )?,
            (Ok(message), false) => {
                check_stdout_write(writeln!(out, "{}: {message}", outcome.branch))?;
            }
            (Err(reason), false) => {
                check_stdout_write(writeln!(out, "{}: failed: {reason}", outcome.branch))?;
            }
        }
    }
    if json {
        emit_built(
            out,
            Ok(command_finished(
                exit,
                &FinishedCounts {
                    results_complete: Some(exit == 0i32),
                    ..FinishedCounts::default()
                },
            )),
        )?;
    }
    Ok(())
}
