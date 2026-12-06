use super::real_fix::FixSession;
use super::{RealBackend, StagedScratch, cleaned, delegated};
use crate::{
    Convergence, FileInput, QualityResult, RunnerError, StageSpec, assemble, full_selection,
    max_rounds_for_capability, run_convergence, stage_subset, validate_request,
};
use alloc::collections::{BTreeMap, BTreeSet};
use core::str;
use quality_adapter::{PlacementText, place_finding_with};
use quality_result::proto::Diagnostic;
use std::collections::HashMap;
use std::ffi::OsStr;

type Converged = (BTreeMap<String, String>, u32, Convergence);

impl RealBackend {
    /// Diagnose.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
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

    /// Diagnose with resolve.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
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
        let mut by_absolute: HashMap<&OsStr, &str> = HashMap::new();
        let mut by_workspace: HashMap<&str, &str> = HashMap::new();
        let mut texts: HashMap<&str, PlacementText<'_>> = HashMap::new();
        for pair in &pairs {
            let workspace = &pair.0;
            let absolute = &pair.1;
            let _unused_absolute = by_absolute.insert(absolute.as_os_str(), workspace);
            let _unused_workspace = by_workspace.insert(workspace, workspace);
            if let Some(text) = files.get(workspace) {
                let placement =
                    PlacementText::new(text).map_err(|err| RunnerError::UnplaceableFinding {
                        tool_id: tool_id.to_owned(),
                        detail: format!("{workspace}: {err}"),
                    })?;
                let _unused_text = texts.insert(workspace, placement);
            }
        }
        let mut diagnostics = Vec::with_capacity(collected.len());
        for found in &collected {
            let workspace = by_absolute
                .get(OsStr::new(&found.file))
                .map(|name| (*name).to_owned())
                .ok_or_else(|| RunnerError::UnplaceableFinding {
                    tool_id: tool_id.to_owned(),
                    detail: format!("finding names unstaged file: {}", found.file),
                })?;
            let text = texts
                .get(workspace.as_str())
                .ok_or(RunnerError::MissingFile {
                    path: workspace.clone(),
                })?;
            diagnostics.push(
                place_finding_with(&found.finding, &workspace, text, |file| {
                    let name = by_workspace
                        .get(file)
                        .or_else(|| by_absolute.get(OsStr::new(file)))?;
                    Some(((*name).to_owned(), texts.get(name)?))
                })
                .map_err(|err| RunnerError::UnplaceableFinding {
                    tool_id: tool_id.to_owned(),
                    detail: err.to_string(),
                })?,
            );
        }
        diagnostics.extend(delegated::build_dep_diagnostics(tool_id, tool)?);
        cleaned(tool_id, scratch, diagnostics)
    }

    /// Diagnose with siblings.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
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

/// Run real pipeline.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Run real pipeline with resolve.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Run real pipeline with siblings.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Runs the parse half of a split shard: the checks answer from the capture and the fixes are the capture's changed files.
///
/// # Errors
///
/// Returns an error when the capture does not match the checks the request runs.
#[inline]
pub(crate) fn run_replayed_pipeline(
    producer: &str,
    capability: &str,
    stages: &[StageSpec],
    files: &[FileInput],
    siblings: &[FileInput],
    backend: &RealBackend,
    capture: Converged,
) -> Result<QualityResult, RunnerError> {
    let (changed, rounds, convergence) = capture;
    run_stages_with(
        producer,
        capability,
        stages,
        (files, siblings, &[]),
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
    )
    .and_then(|result| backend.finish_replay().map(|()| result))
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
    let mut initial_diagnostics = Vec::new();
    for stage in stages {
        let subset = stage_subset(stage, &initial)?;
        initial_diagnostics.extend(backend.diagnose_with_resolve(
            &stage.tool_id,
            capability,
            &subset,
            &sibling_texts,
            &resolve_texts,
        )?);
    }
    let known: BTreeSet<String> = resolve_texts
        .keys()
        .chain(sibling_texts.keys())
        .chain(initial.keys())
        .cloned()
        .collect();
    let (terminal, completed_rounds, convergence) = converge(&initial, &known)?;
    let mut terminal_diagnostics = Vec::new();
    if terminal == initial {
        terminal_diagnostics.clone_from(&initial_diagnostics);
    } else {
        for stage in stages {
            let subset = stage_subset(stage, &terminal)?;
            terminal_diagnostics.extend(backend.diagnose_with_resolve(
                &stage.tool_id,
                capability,
                &subset,
                &sibling_texts,
                &resolve_texts,
            )?);
        }
    }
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
