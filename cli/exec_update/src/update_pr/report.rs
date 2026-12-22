use super::Outcome;
use crate::update_outdated::report_lookups;
use core::fmt::Display;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_error::{EXIT_INFRA, ErrorKind};
use dx_exec_core::common::check_stdout_write;
use dx_exec_core::common::emit_built;
use dx_exec_core::failure::report_problems;
use dx_output::FinishedCounts;
use dx_output::NoticeEvent;
use dx_output::command_finished;
use dx_output::error_event;
use dx_output::notice_event;
use dx_update::discover::Candidate;
use dx_update::discover::Findings;
use std::io::Write;

pub(super) fn report_outcomes(
    out: &mut dyn Write,
    err: &mut dyn Write,
    outcomes: &[Outcome],
    found: &Findings,
    json: bool,
) -> i32 {
    let failures: Vec<String> = outcomes
        .iter()
        .filter_map(|outcome| {
            let reason = outcome.result.as_ref().err()?;
            Some(format!("{}: {reason}", outcome.branch))
        })
        .collect();
    let infra = found.io_failed
        || outcomes.iter().any(|outcome| {
            outcome
                .result
                .as_ref()
                .is_err_and(|error| error.kind() == ErrorKind::Infra)
        });
    let exit = if infra {
        EXIT_INFRA
    } else {
        i32::from(!failures.is_empty() || !found.errors.is_empty())
    };
    report_lookups(err, ErrorCode::UpdatePrLookupFailed, &found.errors);
    if let Err(code) = emit(out, outcomes, json, exit) {
        return code;
    }
    if !json {
        report_problems(err, ErrorCode::UpdatePrFailed, &failures);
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
                ..NoticeEvent::info(NoticeCode::UpdatePrSkipped, line)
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
                    ..NoticeEvent::info(
                        NoticeCode::UpdatePr,
                        format!("{}: {message}", outcome.branch),
                    )
                }),
            )?,
            (Err(reason), true) => emit_built(
                out,
                error_event(
                    ErrorCode::UpdatePrFailed,
                    &format!("{}: {reason}", outcome.branch),
                    None,
                    None,
                    Some("execute"),
                ),
            )?,
            (Ok(message), false) => {
                check_stdout_write(writeln!(out, "{}: {message}", outcome.branch))?;
            }
            (Err(_), false) => {}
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
