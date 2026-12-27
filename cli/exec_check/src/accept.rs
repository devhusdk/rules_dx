use crate::pass::{Pass, Passes};
use core::fmt;
use dx_adopt::FileSnapshot;
use dx_error::DxError;
use dx_exec_core::common::{Env, PhaseKind};
use dx_exec_quality::WriteAtomic;
use dx_exec_quality::accept::{AcceptOutcome, Acceptance, GuardedFiles, LeftReason, RunFindings};
use dx_ignore_insert::{Form, reason_rule, refusing_form};
use dx_plan::args::{Command, UmbrellaRequest};
use dx_process::runner::StopHold;
use dx_process_core::interrupted;

#[derive(Clone, Copy)]
pub struct AcceptOptions<'input> {
    pub diff_only: bool,
    pub forms: &'input [Form],
    pub reason: &'input str,
    pub write: &'input WriteAtomic,
}

impl fmt::Debug for AcceptOptions<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcceptOptions")
            .field("diff_only", &self.diff_only)
            .field("forms", &self.forms)
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AcceptEnd {
    Complete,
    Failed(DxError),
    Incomplete,
    Stopped(i32),
    Unchecked,
}

#[derive(Debug)]
pub struct Accepted {
    pub end: AcceptEnd,
    pub hold: Option<StopHold>,
    pub last: Pass,
    pub outcome: AcceptOutcome,
}

#[inline]
pub fn accept_existing<'env>(
    request: &'env UmbrellaRequest,
    env: &Env<'env>,
    options: AcceptOptions<'_>,
) -> Result<Accepted, DxError> {
    if refusing_form(options.reason, options.forms).is_some() {
        return Err(DxError::usage(format!(
            "the reason `{}` is refused: {}",
            options.reason.escape_debug(),
            reason_rule()
        )));
    }
    let mut passes = Passes::new(request, env);
    let mut last = passes.run();
    let before = findings_of(&last);
    let mut end = end_of(&last);
    if end != AcceptEnd::Complete {
        return Ok(Accepted {
            end,
            hold: None,
            last,
            outcome: before.leave(LeftReason::Unproven),
        });
    }
    let guarded = match GuardedFiles::read(env.tree, env.query_runner) {
        Ok(guarded) => guarded,
        Err(error) => {
            return Ok(Accepted {
                end: AcceptEnd::Failed(error),
                hold: None,
                last,
                outcome: before.leave(LeftReason::Unproven),
            });
        }
    };
    let mut acceptance = Acceptance::plan(
        before,
        &guarded,
        (options.forms, options.reason),
        (options.write, env.workspace),
    );
    let mut hold = None;
    if !options.diff_only && acceptance.has_edits() {
        hold = Some(StopHold::start());
        acceptance.write();
        end = prove(&mut acceptance, &mut passes, &mut last);
        if !matches!(end, AcceptEnd::Complete | AcceptEnd::Unchecked) {
            acceptance.put_all_back();
        }
        env.tree.forget();
        FileSnapshot::forget();
    }
    Ok(Accepted {
        end,
        hold,
        last,
        outcome: acceptance.finish(),
    })
}

fn prove(acceptance: &mut Acceptance<'_>, passes: &mut Passes<'_>, last: &mut Pass) -> AcceptEnd {
    if !acceptance.has_edits() && acceptance.restored_every_file() {
        return AcceptEnd::Complete;
    }
    for is_last in [false, true] {
        if let Some(signo) = interrupted() {
            return AcceptEnd::Stopped(signo);
        }
        *last = passes.run();
        let end = end_of(last);
        if end != AcceptEnd::Complete || !acceptance.undo_unproven(&findings_of(last), is_last) {
            return end;
        }
    }
    AcceptEnd::Unchecked
}

fn end_of(pass: &Pass) -> AcceptEnd {
    if let Some(signo) = interrupted() {
        AcceptEnd::Stopped(signo)
    } else if pass.complete() && pass.readable && pass.ended.is_none() {
        AcceptEnd::Complete
    } else {
        AcceptEnd::Incomplete
    }
}

fn findings_of(pass: &Pass) -> RunFindings {
    let generates = pass.phases.iter().any(|phase| {
        phase.phase == Command::Generate
            && phase.run.is_some_and(|run| run.kind == PhaseKind::Findings)
    });
    let found = pass
        .phases
        .iter()
        .filter_map(|phase| Some((phase.phase, phase.findings.as_ref()?)));
    RunFindings::collect(found, generates)
}
