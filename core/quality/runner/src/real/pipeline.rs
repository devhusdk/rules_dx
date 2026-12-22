use super::real_fix::FixSession;
use super::{RealBackend, StagedScratch, cleaned, delegated, execution, failed};
use crate::{
    Convergence, FileInput, QualityResult, RunnerError, StageSpec, assemble, full_selection,
    max_rounds_for_capability, run_convergence, stage_subset, validate_request,
};
use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::RefCell;
use core::{mem, str};
use quality_exec_schema::schema::{ParseStage, Run, UpstreamReports};
use quality_result::proto::Diagnostic;
use std::env;

type Converged = (BTreeMap<String, String>, u32, Convergence);

impl RealBackend {
    #[cfg(test)]
    #[inline]
    pub(crate) fn diagnose(
        &self,
        tool_id: &str,
        capability: &str,
        files: &BTreeMap<String, String>,
    ) -> Result<Vec<Diagnostic>, RunnerError> {
        self.diagnose_with_siblings(tool_id, capability, files, &BTreeMap::new())
    }

    #[inline]
    pub(crate) fn diagnose_with_resolve(
        &self,
        tool_id: &str,
        capability: &str,
        files: &BTreeMap<String, String>,
        siblings: &BTreeMap<String, String>,
        resolve: &BTreeMap<String, String>,
    ) -> Result<Vec<Diagnostic>, RunnerError> {
        self.last_stderr.borrow_mut().clear();
        let tool = self.tool(tool_id)?;
        let staged = self.stage_scratch(tool_id, tool, files, siblings, resolve)?;
        let collected = self.run_check(tool_id, tool, capability, &staged)?;
        let StagedScratch {
            scratch,
            pairs,
            resolve_pairs: _resolve_pairs,
            sibling_pairs: _sibling_pairs,
        } = staged;
        let mut diagnostics =
            quality_parse::place(tool_id, &collected, &pairs, files).map_err(failed)?;
        diagnostics.extend(delegated::build_dep_diagnostics(tool_id, tool)?);
        cleaned(tool_id, scratch, diagnostics)
    }

    fn diagnose_call(
        &self,
        capability: &str,
        call: &StageCall<'_>,
    ) -> Result<Vec<Diagnostic>, RunnerError> {
        self.diagnose_with_resolve(
            &call.stage.tool_id,
            capability,
            call.files,
            call.siblings,
            call.resolve,
        )
    }

    fn parse_runs(
        &self,
        stage: &ParseStage,
        runs: &[Run],
        call: &StageCall<'_>,
    ) -> Result<Vec<Diagnostic>, RunnerError> {
        let tool_id = stage.tool.as_str();
        self.last_stderr.borrow_mut().clear();
        let cwd =
            env::current_dir().map_err(|err| execution(tool_id, format!("exec root: {err}")))?;
        let execroot = cwd.to_str().ok_or_else(|| {
            execution(
                tool_id,
                format!("exec root is not UTF-8: {}", cwd.display()),
            )
        })?;
        let scratch = self.fresh_scratch(tool_id)?;
        let around: BTreeMap<&String, &String> = call.siblings.iter().chain(call.resolve).collect();
        let diagnostics = quality_parse::diagnose(
            stage, runs, call.files, &around, &scratch, execroot,
        )
        .map_err(|parse_failed| {
            *self.last_stderr.borrow_mut() = parse_failed.stderr;
            failed(parse_failed.failure)
        })?;
        cleaned(tool_id, scratch, diagnostics)
    }

    fn parse_upstream(
        &self,
        capability: &str,
        reports: &UpstreamReports,
        call: &StageCall<'_>,
    ) -> Result<Vec<Diagnostic>, RunnerError> {
        let tool_id = call.stage.tool_id.as_str();
        self.last_stderr.borrow_mut().clear();
        let scratch = self.fresh_scratch(tool_id)?;
        let diagnostics =
            quality_parse::delegated::diagnose(tool_id, capability, reports, call.files, &scratch)
                .map_err(failed)?;
        cleaned(tool_id, scratch, diagnostics)
    }

    #[cfg(test)]
    #[inline]
    pub(crate) fn diagnose_with_siblings(
        &self,
        tool_id: &str,
        capability: &str,
        files: &BTreeMap<String, String>,
        siblings: &BTreeMap<String, String>,
    ) -> Result<Vec<Diagnostic>, RunnerError> {
        self.diagnose_with_resolve(tool_id, capability, files, siblings, &BTreeMap::new())
    }
}

#[cfg(test)]
#[inline]
pub(crate) fn run_real_pipeline(
    producer: &str,
    capability: &str,
    stages: &[StageSpec],
    files: &[FileInput],
    backend: &RealBackend,
) -> Result<QualityResult, RunnerError> {
    run_real_pipeline_with_siblings(producer, capability, stages, files, &[], backend)
}

#[inline]
pub(crate) fn run_real_pipeline_with_resolve(
    producer: &str,
    capability: &str,
    stages: &[StageSpec],
    files: &[FileInput],
    siblings: &[FileInput],
    resolve: &[FileInput],
    backend: &RealBackend,
) -> Result<QualityResult, RunnerError> {
    run_stages(
        producer, capability, stages, files, siblings, resolve, backend,
    )
    .map_err(|err| backend.located(err))
}

#[cfg(test)]
#[inline]
pub(crate) fn run_real_pipeline_with_siblings(
    producer: &str,
    capability: &str,
    stages: &[StageSpec],
    files: &[FileInput],
    siblings: &[FileInput],
    backend: &RealBackend,
) -> Result<QualityResult, RunnerError> {
    run_real_pipeline_with_resolve(producer, capability, stages, files, siblings, &[], backend)
}

pub(crate) struct ParsedRuns<'plan> {
    pub(crate) stages: &'plan [ParseStage],
    pub(crate) runs: Vec<Run>,
}

struct StageCall<'call> {
    files: &'call BTreeMap<String, String>,
    index: usize,
    recheck: bool,
    resolve: &'call BTreeMap<String, String>,
    siblings: &'call BTreeMap<String, String>,
    stage: &'call StageSpec,
}

#[inline]
pub(crate) fn run_replayed_pipeline(
    producer: &str,
    capability: &str,
    stages: &[StageSpec],
    inputs: (&[FileInput], &[FileInput], &[FileInput]),
    backend: &RealBackend,
    capture: Converged,
    parsed: ParsedRuns<'_>,
) -> Result<QualityResult, RunnerError> {
    let (changed, rounds, convergence) = capture;
    let pending = RefCell::new(parsed.runs);
    run_stages_with(
        producer,
        capability,
        stages,
        inputs,
        backend,
        |initial, _known| {
            let mut terminal = initial.clone();
            for (path, text) in changed {
                if !terminal.contains_key(&path) {
                    return Err(RunnerError::MissingFile { path });
                }
                let _unused = terminal.insert(path, text);
            }
            Ok((terminal, rounds, convergence))
        },
        |call| {
            let planned = parsed.stages.get(call.index);
            if let Some(reports) = planned.and_then(|stage| stage.upstream.as_ref()) {
                return backend.parse_upstream(capability, reports, call);
            }
            let Some(parse_stage) = planned.filter(|stage| !stage.parsers.is_empty()) else {
                return backend.diagnose_call(capability, call);
            };
            let (runs, rest): (Vec<Run>, Vec<Run>) = mem::take(&mut *pending.borrow_mut())
                .into_iter()
                .partition(|run| {
                    run.recheck == call.recheck
                        && usize::try_from(run.stage).is_ok_and(|stage| stage == call.index)
                });
            *pending.borrow_mut() = rest;
            backend.parse_runs(parse_stage, &runs, call)
        },
    )
    .and_then(|result| backend.finish_replay(producer).map(|()| result))
    .and_then(|result| {
        pending
            .borrow()
            .iter()
            .find(|run| !run.optional)
            .map_or(Ok(result), |run| {
                Err(RunnerError::ToolOutput {
                    detail: format!("capture run {:?} was never parsed", run.args),
                    tool_id: producer.to_owned(),
                })
            })
    })
    .map_err(|err| backend.located(err))
}

fn run_stages(
    producer: &str,
    capability: &str,
    stages: &[StageSpec],
    files: &[FileInput],
    siblings: &[FileInput],
    resolve: &[FileInput],
    backend: &RealBackend,
) -> Result<QualityResult, RunnerError> {
    run_stages_with(
        producer,
        capability,
        stages,
        (files, siblings, resolve),
        backend,
        |initial, known| {
            let mut session = FixSession::new(backend, capability, known);
            let converged = run_convergence(
                initial,
                stages,
                max_rounds_for_capability(capability),
                &full_selection(stages),
                |index, stage, current, targets| session.fix(index, stage, current, targets),
            )?;
            session.close()?;
            Ok(converged)
        },
        |call| backend.diagnose_call(capability, call),
    )
}

fn run_stages_with(
    producer: &str,
    capability: &str,
    stages: &[StageSpec],
    inputs: (&[FileInput], &[FileInput], &[FileInput]),
    backend: &RealBackend,
    converge: impl FnOnce(
        &BTreeMap<String, String>,
        &BTreeSet<String>,
    ) -> Result<Converged, RunnerError>,
    diagnose: impl Fn(&StageCall<'_>) -> Result<Vec<Diagnostic>, RunnerError>,
) -> Result<QualityResult, RunnerError> {
    let (files, siblings, resolve) = inputs;
    let (capability_value, initial) =
        validate_request(producer, capability, stages, files, |tool| {
            backend.supports(tool)
        })?;
    let mut sibling_texts = BTreeMap::new();
    for sibling in siblings {
        if initial.contains_key(&sibling.path) || sibling_texts.contains_key(&sibling.path) {
            return Err(RunnerError::DuplicateFile {
                path: sibling.path.clone(),
            });
        }
        let text = str::from_utf8(&sibling.bytes).map_err(|error| RunnerError::InvalidUtf8 {
            path: sibling.path.clone(),
            reason: error.to_string(),
        })?;
        let _unused = sibling_texts.insert(sibling.path.clone(), text.to_owned());
    }
    let mut resolve_texts = BTreeMap::new();
    for item in resolve {
        if initial.contains_key(&item.path)
            || sibling_texts.contains_key(&item.path)
            || resolve_texts.contains_key(&item.path)
        {
            return Err(RunnerError::DuplicateFile {
                path: item.path.clone(),
            });
        }
        let text = str::from_utf8(&item.bytes).map_err(|error| RunnerError::InvalidUtf8 {
            path: item.path.clone(),
            reason: error.to_string(),
        })?;
        let _unused = resolve_texts.insert(item.path.clone(), text.to_owned());
    }
    let diagnosed = |texts: &BTreeMap<String, String>, recheck: bool| {
        let mut diagnostics = Vec::new();
        for (index, stage) in stages.iter().enumerate() {
            diagnostics.extend(diagnose(&StageCall {
                files: &stage_subset(stage, texts)?,
                index,
                recheck,
                resolve: &resolve_texts,
                siblings: &sibling_texts,
                stage,
            })?);
        }
        Ok::<_, RunnerError>(diagnostics)
    };
    let initial_diagnostics = diagnosed(&initial, false)?;
    let known: BTreeSet<String> = resolve_texts
        .keys()
        .chain(sibling_texts.keys())
        .chain(initial.keys())
        .cloned()
        .collect();
    let (terminal, completed_rounds, convergence) = converge(&initial, &known)?;
    let terminal_diagnostics = if terminal == initial {
        initial_diagnostics.clone()
    } else {
        diagnosed(&terminal, true)?
    };
    assemble(
        producer,
        capability_value,
        stages,
        &initial,
        &terminal,
        (initial_diagnostics, terminal_diagnostics),
        (completed_rounds, convergence),
    )
}
