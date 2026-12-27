use super::{
    Buffered, UMBRELLA_PHASES, VerifyContext, explain_selection_stop, phase_walls, settled_kind,
    verify_phase,
};
use core::fmt;
use dx_adopt::FileSnapshot;
use dx_exec_core::common::{Env, PhaseKind, PhaseRun};
use dx_exec_quality::check_build::{QualityFindings, UmbrellaChecks};
use dx_output::PhaseWall;
use dx_plan::args::{Command, UmbrellaRequest};
use dx_plan::resolve::MemoizedGraphQuery;
use std::time::Instant;

#[derive(Debug)]
pub struct PassPhase {
    pub findings: Option<QualityFindings>,
    pub phase: Command,
    pub run: Option<PhaseRun>,
}

impl PassPhase {
    #[inline]
    #[must_use]
    pub fn complete(&self) -> bool {
        self.run
            .is_some_and(|run| matches!(run.kind, PhaseKind::Clean | PhaseKind::Findings))
    }
}

#[derive(Debug)]
pub struct Pass {
    pub ended: Option<i32>,
    pub err: Vec<u8>,
    pub out: Vec<u8>,
    pub phases: Vec<PassPhase>,
    pub readable: bool,
    pub unplaced_files: bool,
    pub walls: Vec<PhaseWall>,
}

impl Pass {
    #[inline]
    #[must_use]
    pub fn complete(&self) -> bool {
        self.phases.iter().all(PassPhase::complete)
    }
}

pub struct Passes<'input> {
    context: VerifyContext<'input>,
    memo: MemoizedGraphQuery<'input>,
    request: &'input UmbrellaRequest,
    _files: FileSnapshot,
}

impl fmt::Debug for Passes<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Passes")
            .field("request", &self.request)
            .finish_non_exhaustive()
    }
}

impl<'input> Passes<'input> {
    #[inline]
    #[must_use]
    pub fn new(request: &'input UmbrellaRequest, env: &Env<'input>) -> Self {
        Self {
            context: VerifyContext {
                actions: env.actions,
                audit_today: env.audit_today,
                ci: env.ci,
                edit_commit_json: env.edit_commit_json,
                nonce: env.nonce,
                pid: env.pid,
                proc_root: env.proc_root,
                query_runner: env.query_runner,
                runner: env.runner,
                temp_dir: env.temp_dir,
                tree: env.tree,
                workspace: env.workspace,
            },
            memo: MemoizedGraphQuery::new(env.query_runner),
            request,
            _files: FileSnapshot::begin(),
        }
    }

    #[inline]
    #[must_use]
    pub fn run(&mut self) -> Pass {
        self.memo.invalidate();
        self.context.tree.forget();
        FileSnapshot::forget();
        let context = VerifyContext {
            query_runner: &self.memo,
            ..self.context
        };
        let mut buffered = Buffered::new();
        let mut shared = UmbrellaChecks::capturing(self.request);
        let mut stopped = false;
        let mut phases = Vec::new();
        let mut walls = Vec::new();
        for (index, phase) in UMBRELLA_PHASES.into_iter().enumerate() {
            let run = (!stopped).then(|| {
                run_phase(
                    self.request,
                    context.following(index),
                    phase,
                    &mut shared,
                    (&mut buffered, &mut walls),
                )
            });
            stopped |=
                buffered.ended.is_some() || run.is_some_and(|ran| !ran.kind.continues(false));
            phases.push(PassPhase {
                findings: shared.take_findings(),
                phase,
                run,
            });
        }
        self.context = self.context.following(UMBRELLA_PHASES.len());
        let Buffered {
            ended,
            err,
            out,
            readable,
        } = buffered;
        Pass {
            ended,
            err,
            out,
            phases,
            readable,
            unplaced_files: shared.has_unplaced_files(),
            walls,
        }
    }
}

fn run_phase(
    request: &UmbrellaRequest,
    context: VerifyContext<'_>,
    phase: Command,
    shared: &mut UmbrellaChecks,
    (buffered, walls): (&mut Buffered, &mut Vec<PhaseWall>),
) -> PhaseRun {
    let output = request.common.output;
    let mut out = Vec::new();
    let mut err = Vec::new();
    let started = Instant::now();
    let mut ran = verify_phase(request, context, phase, shared, (&mut out, &mut err));
    ran.kind = settled_kind(ran.code, ran.kind);
    if ran.kind == PhaseKind::Selection && ran.code != 0i32 {
        explain_selection_stop(output, phase.name(), ran.code, (&mut out, &mut err));
    }
    buffered.forward(
        output,
        request.command.name(),
        phase.name(),
        (&out, &err),
        ran.code,
    );
    let (timed, _) = phase_walls(
        output,
        context.actions,
        shared,
        (phase.name(), started.elapsed()),
        &mut buffered.err,
    );
    walls.extend(timed);
    ran
}
