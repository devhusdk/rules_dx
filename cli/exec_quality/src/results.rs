#[cfg(test)]
#[path = "results_tests.rs"]
mod tests;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use std::fs;

use dx_output::{DiagnosticEvent, Origin, RelatedEvent, Severity, Snapshot};
use dx_plan::plan::OUTPUT_GROUP;
use dx_plan::resolve::path_in_filter;
use std::path::{Path, PathBuf};

use crate::quality_emit::equivalent;
use crate::quality_reconcile::{Conflict, Producer, reconcile};
use quality_result::{build_deps, decode_validated, proto};

use dx_exec_core::common::{FileChange, apply_to_bytes, own_account};

#[derive(Default)]
struct Staged {
    build_deps: BTreeMap<BuildDepKey, Option<Insert>>,
    changes: Vec<FileChange>,
    digests: Vec<(String, [u8; 32])>,
    initial: Vec<DiagnosticEvent>,
    originals: Vec<(String, [u8; 32])>,
    terminal: Vec<DiagnosticEvent>,
    tools: Vec<String>,
    unstable: Vec<Unstable>,
}

const BUILD_NAMES: [&str; 2] = ["BUILD.bazel", "BUILD"];

pub(crate) type RepoMapping<'input> = &'input dyn Fn() -> Option<BTreeMap<String, String>>;

type BuildDepKey = (String, u64, u64, String, Option<String>, String);

/// BUILD file texts read while staging one collection's results. A package's
/// depcheck findings each look at its BUILD file twice (keep tag, placement)
/// in both snapshots; this reads the file once for all of them.
struct BuildFiles<'input> {
    texts: BTreeMap<String, Option<String>>,
    workspace: &'input Path,
}

impl<'input> BuildFiles<'input> {
    const fn new(workspace: &'input Path) -> Self {
        Self {
            texts: BTreeMap::new(),
            workspace,
        }
    }

    fn text(&mut self, relative: &str) -> Option<&str> {
        let workspace = self.workspace;
        self.texts
            .entry(relative.to_owned())
            .or_insert_with(|| fs::read_to_string(workspace.join(relative)).ok())
            .as_deref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Insert {
    label: String,
    target: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unstable {
    pub configuration: Option<String>,
    pub convergence: &'static str,
    pub label: String,
    pub producer: String,
    pub rounds: u32,
    pub tools: Vec<String>,
}

impl Unstable {
    pub(crate) fn describe(&self) -> String {
        let mut text = self.label.clone();
        if self.producer.trim_start_matches("@@") != self.label {
            write!(text, " ({})", self.producer).unwrap_or_default();
        }
        if let Some(configuration) = &self.configuration {
            write!(text, " in configuration {configuration}").unwrap_or_default();
        }
        write!(
            text,
            " did not converge: {} after {} round(s) of {}",
            self.convergence,
            self.rounds,
            self.tools.join(", ")
        )
        .unwrap_or_default();
        text
    }
}

/// Skip notes, keyed by the label of the target that reported them.
pub(crate) type SkipNotes = BTreeMap<String, BTreeSet<String>>;

pub(crate) struct Collected {
    pub changes: Vec<FileChange>,
    pub complete: bool,
    pub conflicts: Vec<Conflict>,
    pub initial: Vec<DiagnosticEvent>,
    pub original_digests: BTreeMap<String, [u8; 32]>,
    pub problems: Vec<String>,
    pub quiet: BTreeSet<String>,
    pub skip_notes: SkipNotes,
    pub targets: BTreeSet<String>,
    pub terminal: Vec<DiagnosticEvent>,
    pub terminal_digests: BTreeMap<String, [u8; 32]>,
    pub tools: Vec<String>,
    pub unstable: Vec<Unstable>,
}

impl Collected {
    pub(crate) fn absorb(&mut self, other: Self) {
        for change in other.changes {
            let held = self
                .changes
                .iter()
                .any(|kept| kept.path == change.path && kept.edits == change.edits);
            if !held {
                self.changes.push(change);
            }
        }
        self.complete = self.complete && other.complete;
        self.conflicts.extend(other.conflicts);
        fold_diagnostics(&mut self.initial, other.initial);
        for (path, digest) in other.original_digests {
            let _unused12 = self.original_digests.entry(path).or_insert(digest);
        }
        for problem in other.problems {
            if !self.problems.contains(&problem) {
                self.problems.push(problem);
            }
        }
        self.quiet.extend(other.quiet);
        for (label, notes) in other.skip_notes {
            self.skip_notes.entry(label).or_default().extend(notes);
        }
        self.targets.extend(other.targets);
        fold_diagnostics(&mut self.terminal, other.terminal);
        for (path, digest) in other.terminal_digests {
            let _unused13 = self.terminal_digests.entry(path).or_insert(digest);
        }
        for tool in other.tools {
            if !self.tools.contains(&tool) {
                self.tools.push(tool);
            }
        }
        self.unstable.extend(other.unstable);
    }

    pub(crate) fn is_clean(&self) -> bool {
        self.complete
            && self.changes.is_empty()
            && self.conflicts.is_empty()
            && self.initial.is_empty()
            && self.problems.is_empty()
            && self.terminal.is_empty()
            && self.unstable.is_empty()
    }

    pub(crate) fn absorb_host_result(&mut self, bytes: &[u8], label: &str, workspace: &Path) {
        let Some(mut staged) = stage_artifact(bytes, &mut BuildFiles::new(workspace)) else {
            self.problems
                .push(format!("{label} reported an invalid quality result"));
            return;
        };
        for origin in staged
            .initial
            .iter_mut()
            .chain(staged.terminal.iter_mut())
            .flat_map(|diagnostic| diagnostic.origins.iter_mut())
        {
            label.clone_into(&mut origin.target);
        }
        for tool in staged.tools {
            if !self.tools.contains(&tool) {
                self.tools.push(tool);
            }
        }
        self.initial.extend(staged.initial);
        self.terminal.extend(staged.terminal);
        for (path, digest) in staged.digests {
            let _unused3 = self.terminal_digests.entry(path).or_insert(digest);
        }
        for (path, digest) in staged.originals {
            let _unused4 = self.original_digests.entry(path).or_insert(digest);
        }
    }

    pub(crate) fn keep_paths(&mut self, filter: &[String]) {
        let wanted = |path: &str| path_in_filter(path, filter);
        let wanted_event = |event: &DiagnosticEvent| event.path.as_deref().is_none_or(wanted);
        self.initial.retain(wanted_event);
        self.terminal.retain(wanted_event);
        self.changes.retain(|change| wanted(&change.path));
        self.conflicts.retain(|conflict| wanted(&conflict.path));
        self.original_digests.retain(|path, _| wanted(path));
        self.terminal_digests.retain(|path, _| wanted(path));
    }

    pub(crate) fn problem_detail(&self) -> Option<String> {
        let first = self.problems.first()?;
        Some(match self.problems.len() {
            1 => first.clone(),
            count => format!("{count} missing or invalid results: {first}"),
        })
    }
}

type Place = (Snapshot, Option<String>, Option<(u64, u64)>);

fn place(diagnostic: &DiagnosticEvent) -> Place {
    (
        diagnostic.snapshot,
        diagnostic.path.clone(),
        diagnostic.range,
    )
}

/// Merges `more` into `held`: each incoming finding folds its origins into the
/// first not yet matched equivalent finding held before the call, else it is
/// appended. Equivalent findings share a place, so the held findings are
/// indexed by place instead of scanned once per incoming finding.
fn fold_diagnostics(held: &mut Vec<DiagnosticEvent>, more: Vec<DiagnosticEvent>) {
    let mut unmatched: BTreeMap<Place, Vec<usize>> = BTreeMap::new();
    for (index, kept) in held.iter().enumerate() {
        unmatched.entry(place(kept)).or_default().push(index);
    }
    for diagnostic in more {
        let twin = unmatched.get_mut(&place(&diagnostic)).and_then(|indices| {
            let at = indices.iter().position(|index| {
                held.get(*index)
                    .is_some_and(|kept| equivalent(kept, &diagnostic))
            })?;
            Some(indices.remove(at))
        });
        match twin.and_then(|index| held.get_mut(index)) {
            Some(kept) => {
                for origin in diagnostic.origins {
                    if !kept.origins.contains(&origin) {
                        kept.origins.push(origin);
                    }
                }
                kept.origins.sort();
            }
            None => held.push(diagnostic),
        }
    }
}

enum DepFix {
    Insert(Insert),
    Remove,
    Skip,
}

fn build_dep_fix(dep: &proto::BuildDep) -> DepFix {
    if !dep.missing {
        return DepFix::Remove;
    }
    let label = if let Some(label) = build_deps::short_label(&dep.package, &dep.label, None) {
        label
    } else {
        let Some(_unused1) = build_deps::canonical_repo(&dep.label) else {
            return DepFix::Skip;
        };
        dep.label.clone()
    };
    DepFix::Insert(Insert {
        target: dep.target.clone(),
        label,
    })
}

fn stage_build_dep(staged: &mut Staged, diagnostic: &proto::Diagnostic, mapped: &DiagnosticEvent) {
    let Some(dep) = &diagnostic.build_dep else {
        return;
    };
    if !diagnostic.path.is_empty() {
        return;
    }
    let Some(key) = build_dep_key(mapped) else {
        return;
    };
    let fix = match build_dep_fix(dep) {
        DepFix::Insert(insert) => Some(insert),
        DepFix::Remove => None,
        DepFix::Skip => return,
    };
    let _unused2 = staged.build_deps.insert(key, fix);
}

fn build_dep_key(event: &DiagnosticEvent) -> Option<BuildDepKey> {
    let (start, end) = event.range?;
    Some((
        event.path.clone()?,
        start,
        end,
        event.tool.clone(),
        event.rule.clone(),
        event.message.clone(),
    ))
}

fn stage_artifact(bytes: &[u8], files: &mut BuildFiles<'_>) -> Option<Staged> {
    stage_result(&decode_validated(bytes).ok()?, files)
}

fn stage_result(result: &proto::QualityResult, files: &mut BuildFiles<'_>) -> Option<Staged> {
    let mut staged = Staged::default();
    for stage in &result.stages {
        staged.tools.push(stage.tool_id.clone());
    }
    if let Some(convergence) = quality_result::unstable(result.convergence) {
        staged.unstable.push(Unstable {
            label: String::new(),
            configuration: None,
            producer: result.producer.clone(),
            convergence,
            rounds: result.completed_rounds,
            tools: staged.tools.clone(),
        });
    }
    for snapshot in &result.terminal_snapshot {
        let digest: [u8; 32] = snapshot.digest.as_slice().try_into().ok()?;
        staged.digests.push((snapshot.path.clone(), digest));
    }
    for snapshot in &result.original_snapshot {
        let digest: [u8; 32] = snapshot.digest.as_slice().try_into().ok()?;
        staged.originals.push((snapshot.path.clone(), digest));
    }
    let origin = Origin {
        producer: result.producer.clone(),
        target: result.producer.clone(),
        configuration: None,
    };
    for diagnostic in &result.initial_diagnostics {
        if kept_by_tag(diagnostic, files) {
            continue;
        }
        let mut mapped = map_diagnostic(diagnostic, Snapshot::Initial, files)?;
        mapped.origins.push(origin.clone());
        stage_build_dep(&mut staged, diagnostic, &mapped);
        staged.initial.push(mapped);
    }
    for diagnostic in &result.terminal_diagnostics {
        if kept_by_tag(diagnostic, files) {
            continue;
        }
        let mut mapped = map_diagnostic(diagnostic, Snapshot::Terminal, files)?;
        mapped.origins.push(origin.clone());
        stage_build_dep(&mut staged, diagnostic, &mapped);
        staged.terminal.push(mapped);
    }
    for file in &result.replacements {
        staged.changes.push(map_change(file)?);
    }
    Some(staged)
}

fn map_severity(value: i32) -> Option<Severity> {
    match proto::Severity::try_from(value).ok()? {
        proto::Severity::Unspecified => None,
        proto::Severity::Info => Some(Severity::Info),
        proto::Severity::Warning => Some(Severity::Warning),
        proto::Severity::Error => Some(Severity::Error),
    }
}

fn build_file(package: &str, name: &str) -> String {
    if package.is_empty() {
        name.to_owned()
    } else {
        format!("{package}/{name}")
    }
}

fn place_build_dep(
    dep: &proto::BuildDep,
    files: &mut BuildFiles<'_>,
) -> Option<(String, (u64, u64))> {
    for name in BUILD_NAMES {
        let relative = build_file(&dep.package, name);
        let Some(text) = files.text(&relative) else {
            continue;
        };
        let (start, end) = if dep.missing {
            build_deps::locate_deps_list(text, &dep.target)?
        } else {
            build_deps::locate(text, &dep.target, &dep.dependency)?
        };
        return Some((relative, (start as u64, end as u64)));
    }
    None
}

fn record_placed_build_files<'input>(
    workspace: &Path,
    events: impl Iterator<Item = &'input DiagnosticEvent>,
    originals: &mut BTreeMap<String, Option<[u8; 32]>>,
    terminal_digests: &mut BTreeMap<String, [u8; 32]>,
) {
    for event in events {
        let Some(path) = event.path.as_deref().filter(|_| event.range.is_some()) else {
            continue;
        };
        if !matches!(path.rsplit('/').next(), Some("BUILD" | "BUILD.bazel"))
            || originals.contains_key(path)
            || terminal_digests.contains_key(path)
        {
            continue;
        }
        let Ok(bytes) = fs::read(workspace.join(path)) else {
            continue;
        };
        let digest = dx_digest::blake3(&bytes);
        let _unused5 = originals.insert(path.to_owned(), Some(digest));
        let _unused6 = terminal_digests.insert(path.to_owned(), digest);
    }
}

fn kept_by_tag(diagnostic: &proto::Diagnostic, files: &mut BuildFiles<'_>) -> bool {
    let Some(dep) = &diagnostic.build_dep else {
        return false;
    };
    BUILD_NAMES.iter().any(|name| {
        files
            .text(&build_file(&dep.package, name))
            .is_some_and(|text| build_deps::has_keep_tag(text, &dep.target))
    })
}

fn map_diagnostic(
    diagnostic: &proto::Diagnostic,
    snapshot: Snapshot,
    files: &mut BuildFiles<'_>,
) -> Option<DiagnosticEvent> {
    let mut range = match (diagnostic.start_byte, diagnostic.end_byte) {
        (Some(start), Some(end)) => Some((start, end)),
        (None, None) => None,
        _ => return None,
    };
    let mut path = (!diagnostic.path.is_empty()).then(|| diagnostic.path.clone());
    if let (None, Some(dep)) = (&path, &diagnostic.build_dep)
        && let Some((found, at)) = place_build_dep(dep, files)
    {
        path = Some(found);
        range = Some(at);
    }
    if path.is_none() && range.is_some() {
        return None;
    }
    Some(DiagnosticEvent {
        rule: (!diagnostic.rule_id.is_empty()).then(|| diagnostic.rule_id.clone()),
        path,
        range,
        snapshot,
        fixable: diagnostic.fixable,
        unfixable_reason: (!diagnostic.unfixable_reason.is_empty())
            .then(|| diagnostic.unfixable_reason.clone()),
        related: diagnostic.related.iter().map(map_related).collect(),
        ..DiagnosticEvent::new(
            map_severity(diagnostic.severity)?,
            diagnostic.tool_id.clone(),
            diagnostic.message.clone(),
        )
    })
}

fn map_related(item: &proto::Related) -> RelatedEvent {
    let located = !item.path.is_empty();
    RelatedEvent {
        role: item.role.clone(),
        message: item.message.clone(),
        path: located.then(|| item.path.clone()),
        range: match (located, item.start_byte, item.end_byte) {
            (true, Some(start), Some(end)) => Some((start, end)),
            _ => None,
        },
        replacement: item.replacement.clone(),
        applicability: (!item.applicability.is_empty()).then(|| item.applicability.clone()),
    }
}

fn map_change(change: &proto::FileEdits) -> Option<FileChange> {
    let original_digest: [u8; 32] = change.original_digest.as_slice().try_into().ok()?;
    let mut edits = Vec::with_capacity(change.edits.len());
    for edit in &change.edits {
        edits.push((
            edit.start_byte,
            edit.end_byte,
            String::from_utf8(edit.replacement.clone()).ok()?,
        ));
    }
    Some(FileChange {
        path: change.path.clone(),
        original_digest,
        edits,
    })
}

fn build_dep_producer(
    workspace: &Path,
    keys: &BTreeMap<BuildDepKey, Option<Insert>>,
) -> (Option<Producer>, BTreeSet<BuildDepKey>) {
    let mut by_path: BTreeMap<&str, Vec<(&BuildDepKey, &Option<Insert>)>> = BTreeMap::new();
    for item @ (key, _) in keys {
        by_path.entry(&key.0).or_default().push(item);
    }
    let mut producer = Producer {
        label: "dx deps".to_owned(),
        tools: keys.keys().map(|key| key.3.clone()).collect(),
        changes: Vec::new(),
        digests: Vec::new(),
        originals: Vec::new(),
        terminal: Vec::new(),
    };
    producer.tools.dedup();
    let mut fixed = BTreeSet::new();
    for (path, items) in by_path {
        let Ok(bytes) = fs::read(workspace.join(path)) else {
            continue;
        };
        let Ok(text) = core::str::from_utf8(&bytes) else {
            continue;
        };
        let mut cuts: Vec<(usize, usize)> = items
            .iter()
            .filter(|(_, fix)| fix.is_none())
            .map(|(key, _)| {
                (
                    usize::try_from(key.1).unwrap_or(usize::MAX),
                    usize::try_from(key.2).unwrap_or(usize::MAX),
                )
            })
            .filter(|(start, end)| start <= end && *end <= text.len())
            .filter(|(start, end)| text.is_char_boundary(*start) && text.is_char_boundary(*end))
            .map(|(start, end)| build_deps::removal(text, start, end))
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut edits: Vec<(u64, u64, String)> = Vec::new();
        let mut kept_end = 0;
        for (from, to) in cuts {
            if from < kept_end {
                continue;
            }
            kept_end = to;
            edits.push((from as u64, to as u64, String::new()));
        }
        let Some(removed) = apply_to_bytes(&bytes, &edits) else {
            continue;
        };
        let Ok(mut after) = String::from_utf8(removed) else {
            continue;
        };
        let has_edits = !edits.is_empty();
        for (key, fix) in &items {
            match fix {
                None if has_edits => {
                    let _unused7 = fixed.insert((*key).clone());
                }
                None => {}
                Some(insert) => {
                    let Some((at, add)) =
                        build_deps::insertion(&after, &insert.target, &insert.label)
                    else {
                        continue;
                    };
                    after.insert_str(at, &add);
                    let _unused8 = fixed.insert((*key).clone());
                }
            }
        }
        let Some(edit) = whole_edit(&bytes, after.as_bytes()) else {
            continue;
        };
        let file_edits = vec![edit];
        let original = dx_digest::blake3(&bytes);
        producer.originals.push((path.to_owned(), original));
        producer
            .digests
            .push((path.to_owned(), dx_digest::blake3(after.as_bytes())));
        producer.changes.push(FileChange {
            path: path.to_owned(),
            original_digest: original,
            edits: file_edits,
        });
    }
    ((!producer.changes.is_empty()).then_some(producer), fixed)
}

fn whole_edit(before: &[u8], after: &[u8]) -> Option<(u64, u64, String)> {
    if before == after {
        return None;
    }
    let prefix = before
        .iter()
        .zip(after)
        .take_while(|(left_value, second)| left_value == second)
        .count();
    let suffix = before
        .iter()
        .skip(prefix)
        .rev()
        .zip(after.iter().skip(prefix).rev())
        .take_while(|(left_value, second)| left_value == second)
        .count();
    let middle = String::from_utf8(after.get(prefix..after.len() - suffix)?.to_vec()).ok()?;
    Some((prefix as u64, (before.len() - suffix) as u64, middle))
}

pub(crate) fn invert_repo_mapping(json: &[u8]) -> Option<BTreeMap<String, String>> {
    let map: BTreeMap<String, String> = serde_json::from_slice(json).ok()?;
    let mut inverted = BTreeMap::new();
    for (apparent, canonical) in map {
        if !apparent.is_empty() && !canonical.is_empty() {
            let _unused9 = inverted.entry(canonical).or_insert(apparent);
        }
    }
    Some(inverted)
}

fn name_external_repos(
    keys: &mut BTreeMap<BuildDepKey, Option<Insert>>,
    repo_mapping: RepoMapping<'_>,
) {
    let external = |insert: &Insert| build_deps::canonical_repo(&insert.label).is_some();
    if !keys.values().flatten().any(external) {
        return;
    }
    let mapping = repo_mapping();
    keys.retain(|_, fix| {
        let Some(insert) = fix.as_mut().filter(|insert| external(insert)) else {
            return true;
        };
        let named = build_deps::short_label("", &insert.label, mapping.as_ref());
        named.map(|label| insert.label = label).is_some()
    });
}

pub(crate) fn collect_results(
    events: &dx_bep::OutputEvents,
    foreign: &dx_bep::Foreign,
    workspace: &Path,
    repo_mapping: RepoMapping<'_>,
) -> Result<Collected, dx_error::DxError> {
    collect_results_in(events, foreign, OUTPUT_GROUP, workspace, repo_mapping)
}

fn account_problems(account: &dx_bep::OutputAccount) -> Vec<String> {
    let mut problems = Vec::new();
    if let Some(problem) = &account.problem {
        problems.push(format!("build events cut off at {problem}"));
    }
    let missing =
        |gap: &&dx_bep::EventGap| !gap.is_skipped() && gap.aborted.as_deref() != Some("NO_BUILD");
    for gap in account.gaps.iter().filter(missing) {
        problems.push(gap.describe());
    }
    if !account.ended {
        problems.push("build events ended before Bazel's last event".to_owned());
    }
    problems
}

fn label_origins(staged: &mut Staged, target: &dx_bep::TargetOutput) {
    for origin in staged
        .initial
        .iter_mut()
        .chain(staged.terminal.iter_mut())
        .flat_map(|diagnostic| diagnostic.origins.iter_mut())
    {
        origin.target.clone_from(&target.label);
        origin.configuration.clone_from(&target.configuration);
    }
}

fn merge_originals(
    originals: &mut BTreeMap<String, Option<[u8; 32]>>,
    incoming: &[(String, [u8; 32])],
) {
    for (path, digest) in incoming {
        let _unused10 = originals
            .entry(path.clone())
            .and_modify(|held| {
                if *held != Some(*digest) {
                    *held = None;
                }
            })
            .or_insert(Some(*digest));
    }
}

fn stage_target(
    target: &dx_bep::TargetOutput,
    files: &mut BuildFiles<'_>,
    seen: &mut BTreeSet<PathBuf>,
) -> Option<Vec<Staged>> {
    let mut parts = Vec::new();
    for artifact in &target.artifacts {
        if !seen.insert(artifact.exec_path.clone()) {
            continue;
        }
        parts.push(stage_artifact(&artifact.bytes, files)?);
    }
    Some(parts)
}

fn mark_removals_fixable(
    initial: &mut [DiagnosticEvent],
    changes: &[FileChange],
    removed_paths: &BTreeSet<String>,
    fixed: &BTreeSet<BuildDepKey>,
) {
    for event in initial {
        let applied = event
            .path
            .as_ref()
            .is_some_and(|path| changes.iter().any(|change| &change.path == path));
        if applied
            && removed_paths.contains(event.path.as_deref().unwrap_or(""))
            && build_dep_key(event).is_some_and(|key| fixed.contains(&key))
        {
            event.fixable = true;
        }
    }
}

pub(crate) fn collect_results_in(
    events: &dx_bep::OutputEvents,
    foreign: &dx_bep::Foreign,
    group: &str,
    workspace: &Path,
    repo_mapping: RepoMapping<'_>,
) -> Result<Collected, dx_error::DxError> {
    let account = own_account(events, group, workspace, foreign)?;
    let mut tools = BTreeSet::new();
    let mut initial = Vec::new();
    let mut producers = Vec::new();
    let mut originals: BTreeMap<String, Option<[u8; 32]>> = BTreeMap::new();
    let mut unstable = Vec::new();
    let mut build_dep_keys = BTreeMap::new();
    let mut complete = true;
    let mut seen = BTreeSet::new();
    let mut reported = BTreeSet::new();
    let mut quiet: BTreeSet<String> = account
        .no_work
        .iter()
        .map(|target| target.label.clone())
        .collect();
    let mut problems = account_problems(&account);
    let mut build_files = BuildFiles::new(workspace);
    for target in &account.targets {
        if target.incomplete {
            problems.push(format!(
                "{} reported an incomplete {group} output group",
                target.label
            ));
        }
        if !target.success {
            complete = false;
            continue;
        }
        let Some(parts) = stage_target(target, &mut build_files, &mut seen) else {
            problems.push(format!(
                "{} reported an invalid quality result",
                target.label
            ));
            continue;
        };
        if target.artifacts.is_empty() {
            let _quiet = quiet.insert(target.label.clone());
        } else {
            let _unused11 = reported.insert(target.label.clone());
        }
        let mut target_initial = Vec::new();
        for mut staged in parts {
            label_origins(&mut staged, target);
            tools.extend(staged.tools.iter().cloned());
            for mut item in staged.unstable {
                item.label.clone_from(&target.label);
                item.configuration.clone_from(&target.configuration);
                unstable.push(item);
            }
            merge_originals(&mut originals, &staged.originals);
            build_dep_keys.extend(staged.build_deps);
            fold_diagnostics(&mut target_initial, staged.initial);
            producers.push(Producer {
                label: target.label.clone(),
                tools: staged.tools,
                changes: staged.changes,
                digests: staged.digests,
                originals: staged.originals.clone(),
                terminal: staged.terminal,
            });
        }
        initial.extend(target_initial);
    }
    unstable
        .sort_by(|left_value: &Unstable, second: &Unstable| left_value.label.cmp(&second.label));
    name_external_repos(&mut build_dep_keys, repo_mapping);
    let (removal, fixed) = build_dep_producer(workspace, &build_dep_keys);
    let removed: BTreeSet<&str> = removal
        .iter()
        .flat_map(|producer| producer.changes.iter().map(|change| change.path.as_str()))
        .collect();
    let is_fixed =
        |event: &DiagnosticEvent| build_dep_key(event).is_some_and(|key| fixed.contains(&key));
    for producer in &mut producers {
        producer.terminal.retain(|event| !is_fixed(event));
    }
    let removed_paths: BTreeSet<String> = removed.iter().map(|path| (*path).to_owned()).collect();
    if let Some(producer) = removal {
        merge_originals(&mut originals, &producer.originals);
        producers.push(producer);
    }
    let reconciled = reconcile(workspace, producers);
    mark_removals_fixable(&mut initial, &reconciled.changes, &removed_paths, &fixed);
    let mut terminal_digests = reconciled.digests;
    record_placed_build_files(
        workspace,
        initial.iter().chain(&reconciled.terminal),
        &mut originals,
        &mut terminal_digests,
    );
    Ok(Collected {
        tools: tools.into_iter().collect(),
        targets: reported,
        initial,
        terminal: reconciled.terminal,
        changes: reconciled.changes,
        terminal_digests,
        original_digests: originals
            .into_iter()
            .filter_map(|(path, digest)| Some((path, digest?)))
            .collect(),
        conflicts: reconciled.conflicts,
        unstable,
        complete: complete && problems.is_empty(),
        problems,
        quiet,
        skip_notes: BTreeMap::new(),
    })
}
