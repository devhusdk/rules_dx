use crate::clippy_fixes::ClippyFixes;
use crate::delegated::Upstream;
use crate::outcome::{FileInput, RunnerError, StageSpec, assemble, stage_subset, validate_request};
use crate::{Failure, delegated, diagnose};
use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::RefCell;
use core::{mem, str};
use quality_exec_schema::schema::{ParsePlan, ParseStage, Run, UpstreamReports};
use quality_exec_schema::scratch::Scratch;
use quality_result::proto::{Convergence, Diagnostic, QualityResult};
use std::env;
use std::path::{Path, PathBuf};

pub type Converged = (BTreeMap<String, String>, u32, Convergence);

pub type SessionInputs<'input> = (
    &'input [FileInput],
    &'input [FileInput],
    &'input [FileInput],
);

#[derive(Debug, Clone, Copy)]
pub struct StageCall<'call> {
    pub files: &'call BTreeMap<String, String>,
    pub index: usize,
    pub recheck: bool,
    pub resolve: &'call BTreeMap<String, String>,
    pub siblings: &'call BTreeMap<String, String>,
    pub stage: &'call StageSpec,
}

#[derive(Debug)]
pub struct ParseSession<'plan> {
    clippy_fixes: RefCell<ClippyFixes>,
    last_stderr: RefCell<Vec<u8>>,
    plan: &'plan ParsePlan,
    scratch_parent: &'plan Path,
    scratch_roots: RefCell<Vec<PathBuf>>,
    shard: &'plan str,
}

impl<'plan> ParseSession<'plan> {
    fn apply_clippy_fixes(
        &self,
        initial: &BTreeMap<String, String>,
        unsafe_fixes: bool,
    ) -> Result<Converged, RunnerError> {
        let mut terminal = initial.clone();
        for stage in &self.plan.stages {
            let Some(planned) = stage
                .upstream
                .as_ref()
                .filter(|_| stage.tool == "clippy" && self.plan.capability != "typecheck")
            else {
                continue;
            };
            let paths: Vec<PathBuf> = planned.reports.iter().map(PathBuf::from).collect();
            let targets: BTreeSet<String> = stage.files.iter().cloned().collect();
            let fixed = Upstream::read(&stage.tool, &paths, &[])
                .and_then(|upstream| {
                    self.clippy_fixes.borrow_mut().apply(
                        &upstream,
                        &terminal,
                        &targets.into_iter().collect::<Vec<_>>(),
                        unsafe_fixes,
                    )
                })
                .map_err(failed)?;
            terminal.extend(fixed);
        }
        let rounds = if terminal == *initial { 1 } else { 2 };
        Ok((terminal, rounds, Convergence::Stable))
    }

    fn fresh_scratch(&self, tool_id: &str) -> Result<Scratch, RunnerError> {
        let scratch = Scratch::create(self.scratch_parent)
            .map_err(|err| execution(tool_id, format!("scratch: {err}")))?;
        let mut roots = self.scratch_roots.borrow_mut();
        roots.push(scratch.root().to_path_buf());
        if let Some(name) = scratch.root().file_name() {
            roots.push(self.scratch_parent.join(name));
        }
        Ok(scratch)
    }

    fn located(&self, err: RunnerError) -> RunnerError {
        located(
            err,
            self.shard,
            |tool_id| {
                self.plan
                    .stages
                    .iter()
                    .find(|stage| stage.tool == tool_id)?
                    .config
                    .as_deref()
            },
            &self.last_stderr.borrow(),
        )
    }

    #[inline]
    #[must_use]
    pub fn new(plan: &'plan ParsePlan, shard: &'plan str, scratch_parent: &'plan Path) -> Self {
        Self {
            clippy_fixes: RefCell::default(),
            last_stderr: RefCell::new(Vec::new()),
            plan,
            scratch_parent,
            scratch_roots: RefCell::new(Vec::new()),
            shard,
        }
    }

    fn parse_runs(
        &self,
        stage: &ParseStage,
        runs: &[Run],
        call: &StageCall<'_>,
    ) -> Result<Vec<Diagnostic>, RunnerError> {
        let tool_id = stage.tool.as_str();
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
        let diagnostics = diagnose(stage, runs, call.files, &around, &scratch, execroot).map_err(
            |parse_failed| {
                *self.last_stderr.borrow_mut() = parse_failed.stderr;
                failed(parse_failed.failure)
            },
        )?;
        cleaned(tool_id, scratch, diagnostics)
    }

    fn parse_upstream(
        &self,
        reports: &UpstreamReports,
        call: &StageCall<'_>,
    ) -> Result<Vec<Diagnostic>, RunnerError> {
        let tool_id = call.stage.tool_id.as_str();
        let scratch = self.fresh_scratch(tool_id)?;
        let diagnostics = delegated::diagnose(
            tool_id,
            &self.plan.capability,
            reports,
            call.files,
            &scratch,
            &self.clippy_fixes.borrow(),
        )
        .map_err(failed)?;
        cleaned(tool_id, scratch, diagnostics)
    }

    #[inline]
    pub fn run(
        &self,
        inputs: SessionInputs<'_>,
        converged: Converged,
        runs: Vec<Run>,
    ) -> Result<QualityResult, RunnerError> {
        let (changed, rounds, convergence) = converged;
        self.run_with(inputs, runs, |initial| {
            let mut terminal = initial.clone();
            for (path, text) in changed {
                if !terminal.contains_key(&path) {
                    return Err(RunnerError::MissingFile { path });
                }
                let _unused = terminal.insert(path, text);
            }
            Ok((terminal, rounds, convergence))
        })
    }

    #[inline]
    pub fn run_upstream(
        &self,
        inputs: SessionInputs<'_>,
        unsafe_fixes: bool,
    ) -> Result<QualityResult, RunnerError> {
        self.run_with(inputs, Vec::new(), |initial| {
            self.apply_clippy_fixes(initial, unsafe_fixes)
        })
    }

    fn run_with(
        &self,
        inputs: SessionInputs<'_>,
        runs: Vec<Run>,
        converge: impl FnOnce(&BTreeMap<String, String>) -> Result<Converged, RunnerError>,
    ) -> Result<QualityResult, RunnerError> {
        let stages: Vec<StageSpec> = self
            .plan
            .stages
            .iter()
            .map(|stage| StageSpec {
                class_ids: stage.classes.clone(),
                source_paths: stage.files.clone(),
                tool_id: stage.tool.clone(),
            })
            .collect();
        let pending = RefCell::new(runs);
        run_stages_with(
            &self.plan.producer,
            &self.plan.capability,
            &stages,
            inputs,
            |_tool| true,
            |initial, _known| converge(initial),
            |call| {
                let planned = self.plan.stages.get(call.index).ok_or_else(|| {
                    execution(
                        &call.stage.tool_id,
                        format!("the parse plan has no stage {}", call.index),
                    )
                })?;
                if let Some(reports) = planned.upstream.as_ref() {
                    return self.parse_upstream(reports, call);
                }
                let (matching, rest): (Vec<Run>, Vec<Run>) = mem::take(&mut *pending.borrow_mut())
                    .into_iter()
                    .partition(|run| {
                        run.recheck == call.recheck
                            && usize::try_from(run.stage).is_ok_and(|stage| stage == call.index)
                    });
                *pending.borrow_mut() = rest;
                self.parse_runs(planned, &matching, call)
            },
        )
        .and_then(|result| {
            pending
                .borrow()
                .iter()
                .find(|run| !run.optional)
                .map_or(Ok(result), |run| {
                    Err(RunnerError::ToolOutput {
                        detail: format!("capture run {:?} was never parsed", run.args),
                        tool_id: self.plan.producer.clone(),
                    })
                })
        })
        .map_err(|err| self.located(err))
    }

    #[inline]
    #[must_use]
    pub fn scratch_roots(&self) -> Vec<PathBuf> {
        self.scratch_roots.borrow().clone()
    }
}

#[inline]
pub fn run_stages_with(
    producer: &str,
    capability: &str,
    stages: &[StageSpec],
    inputs: (&[FileInput], &[FileInput], &[FileInput]),
    supported: impl Fn(&str) -> bool,
    converge: impl FnOnce(
        &BTreeMap<String, String>,
        &BTreeSet<String>,
    ) -> Result<Converged, RunnerError>,
    diagnose: impl Fn(&StageCall<'_>) -> Result<Vec<Diagnostic>, RunnerError>,
) -> Result<QualityResult, RunnerError> {
    let (files, siblings, resolve) = inputs;
    let (capability_value, initial) =
        validate_request(producer, capability, stages, files, supported)?;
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

#[inline]
#[must_use]
pub fn execution(tool_id: &str, detail: String) -> RunnerError {
    RunnerError::ToolExecution {
        tool_id: tool_id.to_owned(),
        detail,
    }
}

#[inline]
#[must_use]
pub fn failed(failure: Failure) -> RunnerError {
    match failure {
        Failure::Execution { detail, tool_id } => RunnerError::ToolExecution { detail, tool_id },
        Failure::MissingFile { path } => RunnerError::MissingFile { path },
        Failure::Output { detail, tool_id } => RunnerError::ToolOutput { detail, tool_id },
        Failure::Unplaceable { detail, tool_id } => {
            RunnerError::UnplaceableFinding { detail, tool_id }
        }
    }
}

#[inline]
#[must_use]
pub fn located<'config>(
    mut err: RunnerError,
    shard: &str,
    config_of: impl FnOnce(&str) -> Option<&'config str>,
    stderr: &[u8],
) -> RunnerError {
    let (RunnerError::ToolExecution { tool_id, detail }
    | RunnerError::ToolOutput { tool_id, detail }) = &mut err
    else {
        return err;
    };
    let mut place = Vec::new();
    if !shard.is_empty() {
        place.push(format!("shard {shard}"));
    }
    if let Some(config) = config_of(tool_id) {
        place.push(format!("config {config}"));
    }
    if !place.is_empty() {
        *detail = format!("{detail} ({})", place.join(", "));
    }
    with_stderr(err, stderr)
}

fn with_stderr(err: RunnerError, stderr: &[u8]) -> RunnerError {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text.trim().lines().collect();
    let tail = lines
        .get(lines.len().saturating_sub(20)..)
        .unwrap_or_default()
        .join("\n");
    let already = matches!(&err,
        &RunnerError::ToolOutput { ref detail, .. } | &RunnerError::ToolExecution { ref detail, .. }
        if detail.contains(&tail));
    if tail.is_empty() || already {
        return err;
    }
    match err {
        RunnerError::ToolOutput { tool_id, detail } => RunnerError::ToolOutput {
            tool_id,
            detail: format!("{detail}: {tail}"),
        },
        RunnerError::ToolExecution { tool_id, detail } => RunnerError::ToolExecution {
            tool_id,
            detail: format!("{detail}: {tail}"),
        },
        other @ (RunnerError::EmptyProducer
        | RunnerError::UnknownCapability { .. }
        | RunnerError::EmptyStages
        | RunnerError::EmptyToolId { .. }
        | RunnerError::UnknownTool { .. }
        | RunnerError::EmptyClassIds { .. }
        | RunnerError::EmptyStageSources { .. }
        | RunnerError::DuplicateFile { .. }
        | RunnerError::InvalidUtf8 { .. }
        | RunnerError::MissingFile { .. }
        | RunnerError::UnplaceableFinding { .. }) => other,
    }
}

#[inline]
pub fn cleaned<T>(tool_id: &str, scratch: Scratch, value: T) -> Result<T, RunnerError> {
    scratch
        .close()
        .map_err(|err| execution(tool_id, format!("scratch cleanup: {err}")))?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::{ParseSession, RunnerError, execution, with_stderr};
    use quality_exec_schema::schema::{ParsePlan, ParseStage};
    use std::path::Path;

    #[test]
    fn a_parse_failure_names_the_shard_the_config_and_the_stderr_tail() {
        let plan = ParsePlan {
            stages: vec![ParseStage {
                config: Some("conf/ruff.toml".to_owned()),
                tool: "ruff".to_owned(),
                ..ParseStage::default()
            }],
            ..ParsePlan::default()
        };
        let session = ParseSession::new(&plan, "py", Path::new("/scratch"));
        *session.last_stderr.borrow_mut() = b"first\nboom\n".to_vec();
        assert_eq!(
            session
                .located(execution("ruff", "exit 2".to_owned()))
                .to_string(),
            "tool execution failed for ruff: exit 2 (shard py, config conf/ruff.toml): first\nboom"
        );
        assert_eq!(
            session
                .located(execution("black", "exit 2".to_owned()))
                .to_string(),
            "tool execution failed for black: exit 2 (shard py): first\nboom"
        );
    }

    #[test]
    fn an_output_error_carries_the_tool_stderr_tail() {
        use core::fmt::Write as _;
        let error = || RunnerError::ToolOutput {
            tool_id: "fsharplint".to_owned(),
            detail: "exit 1 (want 0)".to_owned(),
        };
        let stderr = (1i32..=25i32).fold(String::new(), |mut text, n| {
            writeln!(text, "line {n}").unwrap();
            text
        });
        let RunnerError::ToolOutput { detail, .. } = with_stderr(error(), stderr.as_bytes()) else {
            panic!("kind changed");
        };
        assert!(detail.starts_with("exit 1 (want 0): line 6\n"), "{detail}");
        assert!(detail.ends_with("line 25"), "{detail}");
        assert_eq!(
            with_stderr(error(), b" \n").to_string(),
            error().to_string()
        );
    }
}
