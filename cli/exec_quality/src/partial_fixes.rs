use alloc::collections::{BTreeMap, BTreeSet};

use dx_exec_core::common::{FileChange, REASON_BREAKS_BUILD};
use dx_output::DiagnosticEvent;
use dx_plan::args::QualityRequest;

use crate::quality_apply::{ApplyOutcome, apply_collected_changes};
use crate::results::Collected;
use crate::{Env, Round, ShowFailure, WriteAtomic, interrupted, still_builds};

const MOST_TRIALS: usize = 8;

type Rule = (String, String);

type Edit = (u64, u64, String);

pub(crate) struct LeftOut {
    pub files: BTreeSet<String>,
    pub rules: BTreeSet<String>,
    pub stopped: Option<i32>,
}

fn rule_of(path: &str, edit: &Edit, findings: &[DiagnosticEvent]) -> Option<Rule> {
    let (start, end, _) = edit;
    findings
        .iter()
        .filter(|finding| finding.path.as_deref() == Some(path))
        .find(|finding| {
            finding
                .range
                .is_some_and(|(from, to)| *start <= to && from <= *end)
        })
        .and_then(|finding| Some((finding.tool.clone(), finding.rule.clone()?)))
}

fn only(
    changes: &[FileChange],
    findings: &[DiagnosticEvent],
    rules: &BTreeSet<Option<Rule>>,
) -> Vec<FileChange> {
    changes
        .iter()
        .filter_map(|change| {
            let edits: Vec<Edit> = change
                .edits
                .iter()
                .filter(|edit| rules.contains(&rule_of(&change.path, edit, findings)))
                .cloned()
                .collect();
            (!edits.is_empty()).then(|| FileChange {
                edits,
                original_digest: change.original_digest,
                path: change.path.clone(),
            })
        })
        .collect()
}

fn most_edits_first(changes: &[FileChange], findings: &[DiagnosticEvent]) -> Vec<Option<Rule>> {
    let mut counts: BTreeMap<Option<Rule>, usize> = BTreeMap::new();
    for change in changes {
        for edit in &change.edits {
            *counts
                .entry(rule_of(&change.path, edit, findings))
                .or_default() += 1;
        }
    }
    let mut rules: Vec<(Option<Rule>, usize)> = counts.into_iter().collect();
    rules.sort_by_key(|(_, edits)| core::cmp::Reverse(*edits));
    rules.into_iter().map(|(rule, _)| rule).collect()
}

pub(crate) fn keep_what_builds(
    request: &QualityRequest,
    env: &mut Env<'_>,
    round: &Round<'_>,
    fs: &WriteAtomic,
    broken: &BTreeSet<String>,
    (collected, outcome): (&mut Collected, &mut ApplyOutcome),
) -> Option<LeftOut> {
    let changes: Vec<FileChange> = collected
        .changes
        .iter()
        .filter(|change| broken.contains(&change.path))
        .cloned()
        .collect();
    let rules = most_edits_first(&changes, &collected.initial);
    if rules.len() < 2 || !outcome.kept.is_empty() {
        return None;
    }
    let mut kept = BTreeSet::new();
    let mut built = None;
    let mut stopped = None;
    for rule in rules.iter().take(MOST_TRIALS) {
        let mut trying = kept.clone();
        let _added = trying.insert(rule.clone());
        let trial = only(&changes, &collected.initial, &trying);
        let mut step = apply_collected_changes(fs, env.workspace, true, true, &trial);
        if !step.wrote() {
            continue;
        }
        env.tree.forget();
        let ran = still_builds(request, env, round, ShowFailure::No);
        let _all = step.put_back(fs, env.workspace, &trial, REASON_BREAKS_BUILD);
        env.tree.forget();
        if !step.kept.is_empty() {
            outcome.kept.append(&mut step.kept);
            outcome.causes.append(&mut step.causes);
            return None;
        }
        stopped = interrupted();
        if stopped.is_some() {
            break;
        }
        if let Ok(rebuilt) = ran {
            kept = trying;
            built = Some(rebuilt);
        }
    }
    let mut left = LeftOut {
        files: BTreeSet::new(),
        rules: rules
            .iter()
            .filter(|rule| !kept.contains(rule))
            .map(|rule| {
                rule.as_ref()
                    .map_or_else(|| "unnamed rules".to_owned(), |(_, name)| name.clone())
            })
            .collect(),
        stopped,
    };
    let Some(rebuilt) = built.filter(|_| stopped.is_none()) else {
        return stopped.is_some().then_some(left);
    };
    let fixes = only(&changes, &collected.initial, &kept);
    let step = apply_collected_changes(fs, env.workspace, true, true, &fixes);
    env.tree.forget();
    for fix in fixes {
        if step.applied.get(&fix.path) != Some(&true) {
            continue;
        }
        let _written = outcome.applied.insert(fix.path.clone(), true);
        outcome.not_applied.retain(|(path, _)| *path != fix.path);
        let _new = left.files.insert(fix.path.clone());
        if let Some(change) = collected
            .changes
            .iter_mut()
            .find(|change| change.path == fix.path)
        {
            change.edits = fix.edits;
        }
    }
    collected.terminal = rebuilt.initial;
    Some(left)
}
