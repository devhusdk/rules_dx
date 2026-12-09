#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

pub mod entry;
mod real;
pub mod request;
pub mod split;

#[cfg(test)]
#[path = "lib_determinism.rs"]
mod lib_determinism;
#[cfg(test)]
#[path = "lib_gates.rs"]
mod lib_gates;
#[cfg(test)]
#[path = "lib_pipeline.rs"]
mod lib_pipeline;
#[cfg(test)]
#[path = "lib_synthetic.rs"]
pub(crate) mod synthetic;

use alloc::collections::{BTreeMap, BTreeSet};
use std::collections::HashSet;

use dx_digest::{DIGEST_LEN, blake3 as digest};
use quality_result::{
    MAX_COMPLETED_ROUNDS,
    proto::{
        Capability, Convergence, Diagnostic, Edit, FileEdits, FileSnapshot, QualityResult, Stage,
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageSpec {
    pub class_ids: Vec<String>,
    pub source_paths: Vec<String>,
    pub tool_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInput {
    pub bytes: Vec<u8>,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunnerError {
    #[error("duplicate file {path:?}")]
    DuplicateFile { path: String },
    #[error("empty class ids at stage {stage}")]
    EmptyClassIds { stage: usize },
    #[error("empty producer: want a non-empty producer")]
    EmptyProducer,
    #[error("empty stage sources at stage {stage}")]
    EmptyStageSources { stage: usize },
    #[error("empty stages: want at least one stage")]
    EmptyStages,
    #[error("empty tool id at stage {stage}")]
    EmptyToolId { stage: usize },
    #[error("invalid UTF-8 for {path:?}: {reason}")]
    InvalidUtf8 { path: String, reason: String },
    #[error("missing file {path:?}")]
    MissingFile { path: String },
    #[error("tool execution failed for {tool_id}: {detail}")]
    ToolExecution { detail: String, tool_id: String },
    #[error("invalid tool output for {tool_id}: {detail}")]
    ToolOutput { detail: String, tool_id: String },
    #[error("unknown capability {capability:?}: want lint, typecheck, format, or audit")]
    UnknownCapability { capability: String },
    #[error("unknown tool {tool_id:?}")]
    UnknownTool { tool_id: String },
    #[error("unplaceable finding for {tool_id}: {detail}")]
    UnplaceableFinding { detail: String, tool_id: String },
}

pub(crate) type Texts = BTreeMap<String, String>;

#[must_use]
#[inline]
pub fn max_rounds_for_capability(capability: &str) -> u32 {
    if matches!(capability, "audit" | "typecheck") {
        1
    } else {
        MAX_COMPLETED_ROUNDS
    }
}

fn parse_capability(capability: &str) -> Result<i32, RunnerError> {
    match capability {
        "lint" => Ok(Capability::Lint as i32),
        "typecheck" => Ok(Capability::Typecheck as i32),
        "format" => Ok(Capability::Format as i32),
        "audit" => Ok(Capability::Audit as i32),
        _ => Err(RunnerError::UnknownCapability {
            capability: capability.to_owned(),
        }),
    }
}

fn state_digest(files: &BTreeMap<String, String>) -> [u8; 32] {
    let mut canonical = Vec::with_capacity(files.len() * 2 * DIGEST_LEN);
    for (path, body) in files {
        canonical.extend_from_slice(&digest(path.as_bytes()));
        canonical.extend_from_slice(&digest(body.as_bytes()));
    }
    digest(&canonical)
}

pub(crate) fn full_selection(stages: &[StageSpec]) -> Vec<BTreeSet<String>> {
    stages
        .iter()
        .map(|stage| stage.source_paths.iter().cloned().collect())
        .collect()
}

fn round_targets(
    stage: &StageSpec,
    selected: Option<&BTreeSet<String>>,
    touched: &BTreeSet<String>,
) -> Vec<String> {
    let mut targets: Vec<String> = Vec::new();
    for path in &stage.source_paths {
        let wanted = selected.is_some_and(|set| set.contains(path)) || touched.contains(path);
        if wanted && !targets.contains(path) {
            targets.push(path.clone());
        }
    }
    targets
}

fn run_convergence<F>(
    initial: &BTreeMap<String, String>,
    stages: &[StageSpec],
    max_rounds: u32,
    round1: &[BTreeSet<String>],
    mut apply: F,
) -> Result<(BTreeMap<String, String>, u32, Convergence), RunnerError>
where
    F: FnMut(usize, &StageSpec, &Texts, &[String]) -> Result<Texts, RunnerError>,
{
    let mut current = initial.clone();
    let mut seen = HashSet::with_capacity(max_rounds.min(1024) as usize + 1);
    let mut prev_id = state_digest(initial);
    let _unused = seen.insert(prev_id);
    let mut completed_rounds = 0;
    let mut dirty: BTreeSet<String> = BTreeSet::new();
    for round in 1..=max_rounds {
        completed_rounds = round;
        let mut touched: BTreeSet<String> = BTreeSet::new();
        for (index, stage) in stages.iter().enumerate() {
            let selected = if round == 1 {
                round1.get(index)
            } else {
                Some(&dirty)
            };
            let targets = round_targets(stage, selected, &touched);
            if targets.is_empty() {
                continue;
            }
            for path in &targets {
                if !current.contains_key(path) {
                    return Err(RunnerError::MissingFile { path: path.clone() });
                }
            }
            let mut fixed = apply(index, stage, &current, &targets)?;
            if let Some(extra) = fixed.keys().find(|path| !targets.contains(path)) {
                return Err(RunnerError::ToolOutput {
                    detail: format!("fixer returned unrequested file {extra:?}"),
                    tool_id: stage.tool_id.clone(),
                });
            }
            for path in &targets {
                let next = fixed
                    .remove(path)
                    .ok_or_else(|| RunnerError::MissingFile { path: path.clone() })?;
                if current.get(path) != Some(&next) {
                    let _unused_touched = touched.insert(path.clone());
                }
                let _unused_current = current.insert(path.clone(), next);
            }
        }
        if touched.is_empty() {
            return Ok((current, completed_rounds, Convergence::Stable));
        }
        let id = state_digest(&current);
        if id == prev_id {
            return Ok((current, completed_rounds, Convergence::Oscillation));
        }
        if !seen.insert(id) {
            return Ok((current, completed_rounds, Convergence::Oscillation));
        }
        prev_id = id;
        dirty = touched;
    }
    Ok((current, completed_rounds, Convergence::IterationLimit))
}

fn snapshot(files: &BTreeMap<String, String>) -> Vec<FileSnapshot> {
    files
        .iter()
        .map(|(path, body)| FileSnapshot {
            path: path.clone(),
            digest: digest(body.as_bytes()).to_vec(),
        })
        .collect()
}

fn minimal_edit(original: &str, terminal: &str) -> Edit {
    let orig = original.as_bytes();
    let term = terminal.as_bytes();
    let mut prefix = 0;
    while prefix < orig.len() && prefix < term.len() && orig.get(prefix) == term.get(prefix) {
        prefix += 1;
    }
    while prefix > 0 && !original.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let mut suffix = 0;
    while suffix < orig.len() - prefix
        && suffix < term.len() - prefix
        && orig.get(orig.len() - 1 - suffix) == term.get(term.len() - 1 - suffix)
    {
        suffix += 1;
    }
    while suffix > 0
        && (!original.is_char_boundary(orig.len() - suffix)
            || !terminal.is_char_boundary(term.len() - suffix))
    {
        suffix -= 1;
    }
    Edit {
        start_byte: prefix as u64,
        end_byte: (orig.len() - suffix) as u64,
        replacement: term
            .get(prefix..term.len() - suffix)
            .unwrap_or_default()
            .to_vec(),
    }
}

fn sort_diagnostics(diagnostics: &mut [Diagnostic]) {
    diagnostics.sort_by(|item, right| {
        (
            &item.path,
            item.start_byte,
            item.end_byte,
            item.severity,
            &item.tool_id,
            &item.rule_id,
            &item.message,
        )
            .cmp(&(
                &right.path,
                right.start_byte,
                right.end_byte,
                right.severity,
                &right.tool_id,
                &right.rule_id,
                &right.message,
            ))
    });
}

fn validate_request<F>(
    producer: &str,
    capability: &str,
    stages: &[StageSpec],
    files: &[FileInput],
    tool_known: F,
) -> Result<(i32, BTreeMap<String, String>), RunnerError>
where
    F: Fn(&str) -> bool,
{
    if producer.is_empty() {
        return Err(RunnerError::EmptyProducer);
    }
    let capability_value = parse_capability(capability)?;
    if stages.is_empty() {
        return Err(RunnerError::EmptyStages);
    }
    for (index, stage) in stages.iter().enumerate() {
        if stage.tool_id.is_empty() {
            return Err(RunnerError::EmptyToolId { stage: index });
        }
        if !tool_known(&stage.tool_id) {
            return Err(RunnerError::UnknownTool {
                tool_id: stage.tool_id.clone(),
            });
        }
        if stage.class_ids.is_empty() {
            return Err(RunnerError::EmptyClassIds { stage: index });
        }
        if stage.source_paths.is_empty() {
            return Err(RunnerError::EmptyStageSources { stage: index });
        }
    }
    let mut initial: BTreeMap<String, String> = BTreeMap::new();
    for file in files {
        if initial.contains_key(&file.path) {
            return Err(RunnerError::DuplicateFile {
                path: file.path.clone(),
            });
        }
        let text = core::str::from_utf8(&file.bytes).map_err(|error| RunnerError::InvalidUtf8 {
            path: file.path.clone(),
            reason: error.to_string(),
        })?;
        let _unused = initial.insert(file.path.clone(), text.to_owned());
    }
    for stage in stages {
        for path in &stage.source_paths {
            if !initial.contains_key(path) {
                return Err(RunnerError::MissingFile { path: path.clone() });
            }
        }
    }
    Ok((capability_value, initial))
}

fn assemble(
    producer: &str,
    capability_value: i32,
    stages: &[StageSpec],
    initial: &BTreeMap<String, String>,
    terminal: &BTreeMap<String, String>,
    diagnostics: (Vec<Diagnostic>, Vec<Diagnostic>),
    outcome: (u32, Convergence),
) -> Result<QualityResult, RunnerError> {
    let (mut initial_diagnostics, mut terminal_diagnostics) = diagnostics;
    let (completed_rounds, convergence) = outcome;
    sort_diagnostics(&mut initial_diagnostics);
    sort_diagnostics(&mut terminal_diagnostics);
    let stable = convergence == Convergence::Stable;
    let mut replacements = Vec::new();
    for (path, original) in initial {
        let terminal_body = terminal
            .get(path)
            .ok_or_else(|| RunnerError::MissingFile { path: path.clone() })?;
        if stable && terminal_body != original {
            replacements.push(FileEdits {
                path: path.clone(),
                original_digest: digest(original.as_bytes()).to_vec(),
                edits: vec![minimal_edit(original, terminal_body)],
            });
        }
    }
    for diagnostic in &mut initial_diagnostics {
        let resolved = replacements
            .iter()
            .any(|edits| edits.path == diagnostic.path);
        let persists = terminal_diagnostics.iter().any(|terminal_diagnostic| {
            terminal_diagnostic.tool_id == diagnostic.tool_id
                && terminal_diagnostic.message == diagnostic.message
                && terminal_diagnostic.path == diagnostic.path
        });
        diagnostic.fixable = stable && resolved && !persists;
        diagnostic.unfixable_reason = if diagnostic.fixable || diagnostic.path.is_empty() {
            String::new()
        } else if !stable {
            "unstable".to_owned()
        } else if !resolved {
            "no_change".to_owned()
        } else {
            "persists".to_owned()
        };
    }
    let stages_proto = stages
        .iter()
        .map(|stage| Stage {
            tool_id: stage.tool_id.clone(),
            class_ids: stage.class_ids.clone(),
            source_paths: stage.source_paths.clone(),
        })
        .collect();
    Ok(QualityResult {
        producer: producer.to_owned(),
        capability: capability_value,
        stages: stages_proto,
        completed_rounds,
        convergence: convergence as i32,
        original_snapshot: snapshot(initial),
        terminal_snapshot: snapshot(terminal),
        initial_diagnostics,
        terminal_diagnostics,
        replacements,
    })
}

fn stage_subset(
    stage: &StageSpec,
    files: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, RunnerError> {
    let mut out = BTreeMap::new();
    for path in &stage.source_paths {
        let body = files
            .get(path)
            .ok_or_else(|| RunnerError::MissingFile { path: path.clone() })?;
        let _unused = out.insert(path.clone(), body.clone());
    }
    Ok(out)
}
