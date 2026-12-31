#[cfg(test)]
#[path = "results_tests.rs"]
mod tests;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use core::iter;
use std::fs;

use dx_atomic_fs::path_io::{read_file_if_exists, read_reason};
use dx_output::{DiagnosticEvent, Origin, RelatedEvent, Severity, Snapshot};
use dx_path::bazel_package::PACKAGE_FILES;
use dx_path_resolve::workspace::resolve_in_workspace;
use std::path::{Path, PathBuf};

use crate::quality_emit::equivalent;
use crate::quality_reconcile::{Conflict, Producer, reconcile};
use quality_result::{build_deps, decode_validated, proto};

use dx_exec_core::common::{FileChange, apply_to_bytes, partial_account};

#[derive(Default)]
struct Staged {
    build_deps: BTreeMap<BuildDepKey, Option<Insert>>,
    changes: Vec<FileChange>,
    checked: Checked,
    digests: Vec<(String, [u8; 32])>,
    formatted: Checked,
    initial: Vec<DiagnosticEvent>,
    originals: Vec<(String, [u8; 32])>,
    terminal: Vec<DiagnosticEvent>,
    tools: Vec<String>,
    unstable: Vec<Unstable>,
}

const NOT_UTF8: &str =
    "the BUILD file is not UTF-8; save it as UTF-8, then run `dx check --apply` again";

pub(crate) type RepoMapping<'input> = &'input dyn Fn() -> Option<BTreeMap<String, String>>;

type BuildDepKey = (String, u64, u64, String, Option<String>, String);

struct BuildFile {
    path: String,
    text: String,
    utf8: bool,
}

struct BuildFiles<'input> {
    files: BTreeMap<String, Option<BuildFile>>,
    problems: Vec<String>,
    dirs: BTreeMap<String, Option<String>>,
    workspace: &'input Path,
}

impl<'input> BuildFiles<'input> {
    const fn new(workspace: &'input Path) -> Self {
        Self {
            files: BTreeMap::new(),
            problems: Vec::new(),
            dirs: BTreeMap::new(),
            workspace,
        }
    }

    fn of_package(&mut self, package: &str) -> Option<&BuildFile> {
        if !self.files.contains_key(package) {
            let mut found = read_build_file(self.workspace, package).unwrap_or_else(|problem| {
                self.problems.push(problem);
                None
            });
            if let Some(file) = &mut found
                && let Some(real) = self.real_path(&file.path)
            {
                file.path = real;
            }
            let _absent = self.files.insert(package.to_owned(), found);
        }
        self.files.get(package)?.as_ref()
    }

    fn real_path(&mut self, path: &str) -> Option<String> {
        let (dir, name) = path.rsplit_once('/')?;
        let real = self
            .dirs
            .entry(dir.to_owned())
            .or_insert_with(|| real_dir(self.workspace, dir));
        Some(build_file(real.as_deref()?, name))
    }
}

fn real_dir(workspace: &Path, dir: &str) -> Option<String> {
    let root = fs::canonicalize(workspace).ok()?;
    let target = resolve_in_workspace(workspace, dir).ok()?;
    let names: Option<Vec<&str>> = target
        .strip_prefix(root)
        .ok()?
        .components()
        .map(|component| component.as_os_str().to_str())
        .collect();
    Some(names?.join("/"))
}

fn read_build_file(workspace: &Path, package: &str) -> Result<Option<BuildFile>, String> {
    for name in PACKAGE_FILES {
        let path = build_file(package, name);
        let full = workspace.join(&path);
        let read = read_file_if_exists(&full)
            .map_err(|error| format!("cannot read {path}: {}", read_reason(&full, &error)))?;
        if let Some(bytes) = read {
            let (text, utf8) = match String::from_utf8(bytes) {
                Ok(text) => (text, true),
                Err(error) => (
                    String::from_utf8_lossy(error.as_bytes()).into_owned(),
                    false,
                ),
            };
            return Ok(Some(BuildFile { path, text, utf8 }));
        }
    }
    Ok(None)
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

pub(crate) type SkipNotes = BTreeMap<String, BTreeSet<String>>;

pub(crate) type Checked = BTreeSet<(String, String)>;

pub(crate) struct Collected {
    pub changes: Vec<FileChange>,
    pub checked: Checked,
    pub complete: bool,
    pub conflicts: Vec<Conflict>,
    pub deferred: BTreeSet<String>,
    pub filtered: BTreeSet<String>,
    pub follow_on: BTreeSet<String>,
    pub initial: Vec<DiagnosticEvent>,
    pub mixed_originals: BTreeSet<String>,
    pub original_digests: BTreeMap<String, [u8; 32]>,
    pub problems: Vec<String>,
    pub quiet: BTreeSet<String>,
    pub skip_notes: SkipNotes,
    pub skipped: Vec<(Option<String>, dx_bep::EventGap)>,
    pub unfit: Vec<(Option<String>, dx_bep::EventGap)>,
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
        self.checked.extend(other.checked);
        self.complete = self.complete && other.complete;
        self.conflicts.extend(other.conflicts);
        self.deferred.extend(other.deferred);
        self.filtered.extend(other.filtered);
        self.follow_on.extend(other.follow_on);
        fold_diagnostics(&mut self.initial, other.initial);
        self.mixed_originals.extend(other.mixed_originals);
        self.hold_originals(other.original_digests);
        for problem in other.problems {
            if !self.problems.contains(&problem) {
                self.problems.push(problem);
            }
        }
        self.quiet.extend(other.quiet);
        for (label, notes) in other.skip_notes {
            self.skip_notes.entry(label).or_default().extend(notes);
        }
        self.skipped.extend(other.skipped);
        self.unfit.extend(other.unfit);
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

    pub(crate) fn absorb_host_result(&mut self, bytes: &[u8], label: &str, workspace: &Path) {
        let mut files = BuildFiles::new(workspace);
        let staged = stage_artifact(bytes, &mut files);
        self.complete &= files.problems.is_empty();
        self.problems.append(&mut files.problems);
        let Some(mut staged) = staged else {
            self.lose_result(format!("{label} reported an invalid quality result"));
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
        self.hold_originals(staged.originals);
    }

    pub(crate) fn lose_result(&mut self, problem: String) {
        self.complete = false;
        self.problems.push(problem);
    }

    fn hold_originals<Originals>(&mut self, originals: Originals)
    where
        Originals: IntoIterator<Item = (String, [u8; 32])>,
    {
        for (path, digest) in originals {
            let held = self.original_digests.entry(path.clone()).or_insert(digest);
            if *held != digest {
                let _new = self.mixed_originals.insert(path);
            }
        }
    }

    pub(crate) fn only_follow_on(&self) -> bool {
        self.problems
            .iter()
            .all(|problem| self.follow_on.contains(problem))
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
    let mut result = decode_validated(bytes).ok()?;
    let named: Vec<(String, String)> = result
        .stages
        .iter()
        .flat_map(|stage| {
            stage
                .source_paths
                .iter()
                .map(|path| (stage.tool_id.clone(), path.clone()))
        })
        .collect();
    follow_directory_links(&mut result, files);
    let mut staged = stage_result(&result, files)?;
    staged.checked.extend(named);
    Some(staged)
}

fn follow_directory_links(result: &mut proto::QualityResult, files: &mut BuildFiles<'_>) {
    let sources = result
        .stages
        .iter_mut()
        .flat_map(|stage| stage.source_paths.iter_mut());
    let snapshots = result
        .original_snapshot
        .iter_mut()
        .chain(&mut result.terminal_snapshot)
        .map(|snapshot| &mut snapshot.path);
    let found = result
        .initial_diagnostics
        .iter_mut()
        .chain(&mut result.terminal_diagnostics)
        .flat_map(|diagnostic| {
            let related = diagnostic.related.iter_mut().map(|item| &mut item.path);
            iter::once(&mut diagnostic.path).chain(related)
        });
    let replaced = result.replacements.iter_mut().map(|file| &mut file.path);
    for path in sources.chain(snapshots).chain(found).chain(replaced) {
        if let Some(real) = files.real_path(path) {
            *path = real;
        }
    }
}

fn stage_result(result: &proto::QualityResult, files: &mut BuildFiles<'_>) -> Option<Staged> {
    let mut staged = Staged::default();
    for stage in &result.stages {
        staged.tools.push(stage.tool_id.clone());
        staged.checked.extend(
            stage
                .source_paths
                .iter()
                .map(|path| (stage.tool_id.clone(), path.clone())),
        );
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
    } else if result.capability == i32::from(proto::Capability::Format) {
        staged.formatted.clone_from(&staged.checked);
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

struct Placed {
    path: String,
    range: Option<(u64, u64)>,
}

fn place_build_dep(dep: &proto::BuildDep, files: &mut BuildFiles<'_>) -> Option<Placed> {
    let file = files.of_package(&dep.package)?;
    let (start, end) = if dep.missing {
        build_deps::locate_deps_list(&file.text, &dep.target)?
    } else {
        build_deps::locate(&file.text, &dep.package, &dep.target, &dep.label)?
    };
    Some(Placed {
        path: file.path.clone(),
        range: file.utf8.then_some((start as u64, end as u64)),
    })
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
    files
        .of_package(&dep.package)
        .is_some_and(|file| build_deps::has_keep_tag(&file.text, &dep.target))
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
    let mut unfixable_reason = diagnostic.unfixable_reason.clone();
    if let (None, Some(dep)) = (&path, &diagnostic.build_dep)
        && let Some(placed) = place_build_dep(dep, files)
    {
        if placed.range.is_none() {
            NOT_UTF8.clone_into(&mut unfixable_reason);
        }
        path = Some(placed.path);
        range = placed.range;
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
        unfixable_reason: (!unfixable_reason.is_empty()).then_some(unfixable_reason),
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
    files: &mut BuildFiles<'_>,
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
        formatted: BTreeSet::new(),
        found: Vec::new(),
        originals: Vec::new(),
        terminal: Vec::new(),
    };
    producer.tools.dedup();
    let mut fixed = BTreeSet::new();
    for (path, items) in by_path {
        let package = path.rsplit_once('/').map_or("", |(package, _)| package);
        let Some(file) = files.of_package(package) else {
            continue;
        };
        let text = file.text.as_str();
        let bytes = text.as_bytes();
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
        let Some(removed) = apply_to_bytes(bytes, &edits) else {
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
        let Some(edit) = whole_edit(bytes, after.as_bytes()) else {
            continue;
        };
        let file_edits = vec![edit];
        let original = dx_digest::blake3(bytes);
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

fn account_problems(account: &dx_bep::OutputAccount) -> Vec<String> {
    let mut problems = Vec::new();
    if let Some(problem) = &account.problem {
        problems.push(format!("build events cut off at {problem}"));
    }
    for gap in account.missing_events() {
        problems.push(gap.describe());
    }
    if !account.ended {
        problems.push("build events ended before Bazel's last event".to_owned());
    }
    problems
}

fn skipped_checks(
    unfit: &[(Option<String>, dx_bep::EventGap)],
    foreign: &dx_bep::Foreign,
) -> Vec<(Option<String>, dx_bep::EventGap)> {
    let owners: BTreeSet<&String> = foreign.owners.values().collect();
    unfit
        .iter()
        .filter(|(_, gap)| {
            gap.label
                .as_ref()
                .is_some_and(|label| owners.contains(label))
        })
        .cloned()
        .collect()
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

pub(crate) fn collect_results(
    events: &dx_bep::OutputEvents,
    foreign: &dx_bep::Foreign,
    group: &str,
    workspace: &Path,
    repo_mapping: RepoMapping<'_>,
) -> Result<Collected, dx_error::DxError> {
    let account = partial_account(events, group, workspace, foreign)?;
    let mut tools = BTreeSet::new();
    let mut checked = Checked::new();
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
    let follow_on = account
        .missing_events()
        .filter(|gap| gap.is_follow_on())
        .map(dx_bep::EventGap::describe)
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
        complete &= target.success;
        let Some(parts) = stage_target(target, &mut build_files, &mut seen) else {
            problems.push(format!(
                "{} reported an invalid quality result",
                target.label
            ));
            continue;
        };
        if !target.artifacts.is_empty() {
            let _unused11 = reported.insert(target.label.clone());
        } else if target.success {
            let _quiet = quiet.insert(target.label.clone());
        }
        let mut target_initial = Vec::new();
        for mut staged in parts {
            label_origins(&mut staged, target);
            tools.extend(staged.tools.iter().cloned());
            checked.extend(staged.checked);
            for mut item in staged.unstable {
                item.label.clone_from(&target.label);
                item.configuration.clone_from(&target.configuration);
                unstable.push(item);
            }
            merge_originals(&mut originals, &staged.originals);
            build_dep_keys.extend(staged.build_deps);
            let found = staged.initial.clone();
            fold_diagnostics(&mut target_initial, staged.initial);
            producers.push(Producer {
                label: target.label.clone(),
                tools: staged.tools,
                changes: staged.changes,
                digests: staged.digests,
                formatted: staged.formatted,
                found,
                originals: staged.originals.clone(),
                terminal: staged.terminal,
            });
        }
        initial.extend(target_initial);
    }
    unstable
        .sort_by(|left_value: &Unstable, second: &Unstable| left_value.label.cmp(&second.label));
    name_external_repos(&mut build_dep_keys, repo_mapping);
    let (removal, fixed) = build_dep_producer(&mut build_files, &build_dep_keys);
    problems.append(&mut build_files.problems);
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
    let unfit: Vec<_> = account
        .gaps
        .into_iter()
        .filter(|gap| gap.is_skipped() && gap.aspect.is_none())
        .map(|gap| (None, gap))
        .collect();
    Ok(Collected {
        checked,
        tools: tools.into_iter().collect(),
        targets: reported,
        initial,
        terminal: reconciled.terminal,
        changes: reconciled.changes,
        terminal_digests,
        mixed_originals: originals
            .iter()
            .filter(|(_, digest)| digest.is_none())
            .map(|(path, _)| path.clone())
            .collect(),
        original_digests: originals
            .into_iter()
            .filter_map(|(path, digest)| Some((path, digest?)))
            .collect(),
        conflicts: reconciled.conflicts,
        deferred: reconciled.deferred,
        filtered: foreign
            .owners
            .iter()
            .filter(|(check, _)| events.filtered_out(check))
            .map(|(_, owner)| owner.clone())
            .collect(),
        follow_on,
        unstable,
        complete: complete && problems.is_empty(),
        problems,
        quiet,
        skip_notes: BTreeMap::new(),
        skipped: skipped_checks(&unfit, foreign),
        unfit,
    })
}
