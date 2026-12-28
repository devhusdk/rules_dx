use super::Outcome;
use crate::update_outdated::report_lookups;
use core::fmt::Display;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_error::{EXIT_INFRA, ErrorKind};
use dx_exec_core::common::check_stdout_write;
use dx_exec_core::common::emit_built;
use dx_exec_core::failure::report_next;
use dx_exec_core::failure::report_problem;
use dx_output::FinishedCounts;
use dx_output::NoticeEvent;
use dx_output::command_finished;
use dx_output::error_event;
use dx_output::notice_event;
use dx_update::discover::Candidate;
use dx_update::discover::Findings;
use dx_update::pr::change;
use std::io::Write;

pub(super) fn emit_skip(
    out: &mut dyn Write,
    json: bool,
    ch: &Candidate,
    reason: &dyn Display,
) -> Result<(), i32> {
    let line = format!("skipped {}: {reason}", change(ch));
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

pub(super) fn report_outcome(
    out: &mut dyn Write,
    err: &mut dyn Write,
    outcome: &Outcome,
    json: bool,
) -> Result<(), i32> {
    let branch = &outcome.branch;
    match (outcome.result.as_ref(), json) {
        (Ok(message), true) => emit_built(
            out,
            notice_event(&NoticeEvent {
                scope: Some(vec![branch.clone()]),
                ..NoticeEvent::info(NoticeCode::UpdatePr, format!("{branch}: {message}"))
            }),
        ),
        (Err(reason), true) => emit_built(
            out,
            error_event(
                ErrorCode::UpdatePrFailed,
                &format!("{branch}: {reason}"),
                None,
                None,
                Some("execute"),
            ),
        ),
        (Ok(message), false) => check_stdout_write(writeln!(out, "{branch}: {message}")),
        (Err(reason), false) => {
            report_problem(
                err,
                ErrorCode::UpdatePrFailed,
                &format!("{branch}: {reason}"),
            );
            Ok(())
        }
    }
}

pub(super) fn report_end(
    out: &mut dyn Write,
    err: &mut dyn Write,
    outcomes: &[Outcome],
    found: &Findings,
    json: bool,
) -> i32 {
    let failed = outcomes.iter().any(|outcome| outcome.result.is_err());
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
        i32::from(failed || !found.errors.is_empty())
    };
    if failed && !json {
        report_next(err, ErrorCode::UpdatePrFailed);
    }
    report_lookups(err, ErrorCode::UpdatePrLookupFailed, &found.errors);
    let written = if json {
        emit_built(
            out,
            Ok(command_finished(
                exit,
                &FinishedCounts {
                    results_complete: Some(exit == 0i32),
                    ..FinishedCounts::default()
                },
            )),
        )
    } else if outcomes.is_empty() {
        let line = if found.candidates.is_empty()
            && found.errors.is_empty()
            && found.overridden.is_empty()
            && found.unknown.is_empty()
        {
            "nothing is outdated"
        } else {
            "no update to publish"
        };
        check_stdout_write(writeln!(out, "{line}"))
    } else {
        Ok(())
    };
    written.err().unwrap_or(exit)
}
