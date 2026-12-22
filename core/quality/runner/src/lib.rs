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
use quality_parse::outcome::{FileInput, RunnerError, StageSpec};
use quality_result::{MAX_COMPLETED_ROUNDS, proto::Convergence};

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
