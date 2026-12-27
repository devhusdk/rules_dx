use crate::WriteAtomic;
use crate::check_build::QualityFindings;
use crate::quality_apply::{ApplyOutcome, apply_collected_changes, resolve_source};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use core::{fmt, iter, mem, slice};
use dx_adopt::SourceTree;
use dx_digest::blake3;
use dx_error::DxError;
use dx_exec_core::common::{
    FileChange, REASON_INCOMPLETE_COLLECTION, REASON_STALE_SOURCE, SourceRead, apply_to_bytes,
    git_output, read_verified,
};
use dx_generate::made_by_dx;
use dx_ignore_insert::{Edit, Finding, Form, LeftReason as InsertReason, Span, Syntax, insert};
use dx_output::DiagnosticEvent;
use dx_path::state::in_dx_dirs;
use dx_plan::args::Command;
use dx_plan::resolve::QueryRunner;
use dx_shipped_configs::SHIPPED_CONFIGS;
use std::path::Path;

type Digest = [u8; 32];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeftReason {
    DxGenerated,
    FileChanged,
    Insert(InsertReason),
    LinguistMarked,
    NoDigest,
    NotSilenced,
    NotWritten,
    Notebook,
    OtherFindings,
    SharedIgnore,
    Unformatted,
    Unproven,
    Unreadable,
    UnsupportedFile,
    Untracked,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeftFinding {
    pub finding: DiagnosticEvent,
    pub reason: LeftReason,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ToolOutcome {
    pub accepted: Vec<DiagnosticEvent>,
    pub left: Vec<LeftFinding>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangedFile {
    pub original: Vec<u8>,
    pub path: String,
    pub written: Vec<u8>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AcceptOutcome {
    pub changed: Vec<ChangedFile>,
    pub not_restored: BTreeSet<String>,
    pub tools: BTreeMap<String, ToolOutcome>,
}

#[derive(Debug)]
pub struct GuardedFiles {
    made: Arc<BTreeMap<String, Vec<u8>>>,
    marked: BTreeSet<String>,
    roots: BTreeSet<&'static str>,
    tracked: BTreeSet<String>,
}

impl GuardedFiles {
    #[inline]
    pub fn read(tree: &SourceTree, runner: &dyn QueryRunner) -> Result<Self, DxError> {
        let listed = |attributes: &[&str]| {
            let mut args = vec!["ls-files", "-z", "--cached", "--"];
            args.extend(attributes);
            git_output(runner, tree.root(), "ls-files", &args).map(|listed| {
                listed
                    .split(|byte| *byte == 0)
                    .filter(|path| !path.is_empty())
                    .map(|path| String::from_utf8_lossy(path).into_owned())
                    .collect()
            })
        };
        Ok(Self {
            made: tree
                .generated(SHIPPED_CONFIGS)
                .map_err(|error| DxError::failure(error.to_string()))?,
            marked: listed(&[
                ":(attr:linguist-generated)",
                ":(attr:linguist-generated=true)",
                ":(attr:linguist-vendored)",
                ":(attr:linguist-vendored=true)",
            ])?,
            roots: made_by_dx(tree.root()).map_err(|error| DxError::failure(error.to_string()))?,
            tracked: listed(&[])?,
        })
    }

    fn refusal(&self, path: &str) -> Option<LeftReason> {
        if self.made.contains_key(path) || self.roots.contains(path) || in_dx_dirs(Path::new(path))
        {
            Some(LeftReason::DxGenerated)
        } else if !self.tracked.contains(path) {
            Some(LeftReason::Untracked)
        } else if self.marked.contains(path) {
            Some(LeftReason::LinguistMarked)
        } else {
            None
        }
    }
}

#[derive(Debug)]
pub struct RunFindings {
    digests: BTreeMap<String, Option<Digest>>,
    findings: Vec<DiagnosticEvent>,
    generates: bool,
    unformatted: Vec<FileChange>,
}

impl RunFindings {
    #[inline]
    pub fn collect<'found, Phases>(phases: Phases, generates: bool) -> Self
    where
        Phases: IntoIterator<Item = (Command, &'found QualityFindings)>,
    {
        let mut digests = BTreeMap::new();
        let mut findings = Vec::new();
        let mut unformatted = Vec::new();
        let mut seen = BTreeSet::new();
        for (phase, found) in phases {
            for (path, digest) in &found.original_digests {
                let held = digests.entry(path.clone()).or_insert(Some(*digest));
                if *held != Some(*digest) {
                    *held = None;
                }
            }
            findings.extend(
                found
                    .status
                    .iter()
                    .filter(|finding| {
                        seen.insert((
                            finding.path.as_deref(),
                            finding.range,
                            finding.tool.as_str(),
                            finding.rule.as_deref(),
                            finding.message.as_str(),
                        ))
                    })
                    .cloned(),
            );
            if phase == Command::Format {
                unformatted.extend(found.changes.iter().cloned());
            }
        }
        Self {
            digests,
            findings,
            generates,
            unformatted,
        }
    }

    #[inline]
    #[must_use]
    pub fn leave(self, reason: LeftReason) -> AcceptOutcome {
        let fates = vec![Some(reason); self.findings.len()];
        AcceptOutcome {
            tools: by_tool(self.findings, fates),
            ..AcceptOutcome::default()
        }
    }

    fn source(
        &self,
        path: &str,
        guarded: &GuardedFiles,
        workspace: &Path,
    ) -> Result<(Digest, Vec<u8>), LeftReason> {
        let digest = self.digests.get(path).ok_or(LeftReason::NoDigest)?;
        let digest = digest.ok_or(LeftReason::FileChanged)?;
        if let Some(reason) = guarded.refusal(path) {
            return Err(reason);
        }
        if has_extension(path, &["ipynb"]) {
            return Err(LeftReason::Notebook);
        }
        if self.unformatted.iter().any(|change| change.path == path) {
            return Err(LeftReason::Unformatted);
        }
        let Ok(file) = resolve_source(workspace, path) else {
            return Err(LeftReason::Unreadable);
        };
        match read_verified(&file, &digest) {
            SourceRead::Bytes(bytes) => Ok((digest, bytes)),
            SourceRead::Stale => Err(LeftReason::FileChanged),
            SourceRead::Unreadable => Err(LeftReason::Unreadable),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Key<'found> {
    at: Option<usize>,
    path: Option<&'found str>,
    rule: Option<&'found str>,
    tool: &'found str,
}

#[derive(Default)]
struct Undo {
    edits: BTreeMap<usize, LeftReason>,
    rest: Option<LeftReason>,
    unsilenced: BTreeSet<usize>,
}

struct Planned {
    digest: Digest,
    edits: Vec<Edit>,
    original: Vec<u8>,
    outcome: Option<ApplyOutcome>,
}

impl Planned {
    fn change(&self, path: &str) -> FileChange {
        FileChange {
            edits: self
                .edits
                .iter()
                .map(|edit| {
                    let Edit { range, text, .. } = edit;
                    (range.start as u64, range.end as u64, text.clone())
                })
                .collect(),
            original_digest: self.digest,
            path: path.to_owned(),
        }
    }

    fn written(&self, path: &str) -> Option<Vec<u8>> {
        apply_to_bytes(&self.original, &self.change(path).edits)
    }

    fn write(&mut self, fs: &WriteAtomic, workspace: &Path, path: &str) -> Result<(), LeftReason> {
        let change = self.change(path);
        let outcome = apply_collected_changes(fs, workspace, true, true, slice::from_ref(&change));
        if outcome.wrote() {
            self.outcome = Some(outcome);
            return Ok(());
        }
        Err(match outcome.not_applied.first() {
            Some(&(_, REASON_STALE_SOURCE)) => LeftReason::FileChanged,
            _ => LeftReason::NotWritten,
        })
    }

    fn put_back(&mut self, fs: &WriteAtomic, workspace: &Path, path: &str) -> bool {
        let change = self.change(path);
        self.outcome.take().is_none_or(|mut outcome| {
            outcome.put_back(
                fs,
                workspace,
                iter::once(&change),
                REASON_INCOMPLETE_COLLECTION,
            )
        })
    }

    fn is_on_disk(&self, workspace: &Path, path: &str) -> bool {
        self.written(path).is_some_and(|written| {
            resolve_source(workspace, path).is_ok_and(|file| {
                matches!(
                    read_verified(&file, &blake3(&written)),
                    SourceRead::Bytes(_)
                )
            })
        })
    }

    fn line(&self, offset: usize) -> usize {
        let before = self.original.iter().take(offset);
        before.filter(|byte| **byte == b'\n').count()
    }

    fn original_line(&self, offset: usize) -> usize {
        let (mut added, mut removed) = (0_usize, 0_usize);
        for Edit { range, text, .. } in &self.edits {
            let start = range.start.saturating_add(added).saturating_sub(removed);
            let end = start.saturating_add(text.len());
            if offset < start {
                break;
            }
            if offset < end {
                return self.line(range.start);
            }
            added = added.saturating_add(text.len());
            removed = removed.saturating_add(range.len());
        }
        self.line(offset.saturating_add(removed).saturating_sub(added))
    }
}

pub struct Acceptance<'input> {
    before: RunFindings,
    fates: Vec<Option<LeftReason>>,
    files: BTreeMap<String, Planned>,
    fs: &'input WriteAtomic,
    not_restored: BTreeSet<String>,
    workspace: &'input Path,
}

impl fmt::Debug for Acceptance<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Acceptance")
            .field("before", &self.before)
            .field("fates", &self.fates)
            .field("not_restored", &self.not_restored)
            .field("workspace", &self.workspace)
            .finish_non_exhaustive()
    }
}

impl<'input> Acceptance<'input> {
    #[inline]
    #[must_use]
    pub fn plan(
        before: RunFindings,
        guarded: &GuardedFiles,
        (forms, reason): (&[Form], &str),
        (fs, workspace): (&'input WriteAtomic, &'input Path),
    ) -> Self {
        let mut fates = vec![None; before.findings.len()];
        let mut by_path: BTreeMap<Option<&str>, Vec<(usize, &DiagnosticEvent)>> = BTreeMap::new();
        for (index, finding) in before.findings.iter().enumerate() {
            let held = by_path.entry(finding.path.as_deref()).or_default();
            held.push((index, finding));
        }
        let mut files = BTreeMap::new();
        for (reported, found) in by_path {
            let source = reported
                .ok_or(LeftReason::NoDigest)
                .and_then(|named| Ok((named, before.source(named, guarded, workspace)?)));
            let (path, (digest, original)) = match source {
                Ok(source) => source,
                Err(refusal) => {
                    leave(&mut fates, found.iter().map(|&(index, _)| index), refusal);
                    continue;
                }
            };
            let Some(syntax) = syntax_of(path) else {
                for &(index, finding) in &found {
                    let known = forms.iter().any(|form| form.tool() == finding.tool);
                    let refusal = if known {
                        LeftReason::UnsupportedFile
                    } else {
                        LeftReason::Insert(InsertReason::NoForm)
                    };
                    leave(&mut fates, [index], refusal);
                }
                continue;
            };
            let wanted: Vec<Finding<'_>> = found.iter().map(|entry| wanted(entry.1)).collect();
            let mut insertion = insert(syntax, &original, &wanted, forms, reason);
            let index_of = |local: usize| found.get(local).map(|&(index, _)| index);
            for left in insertion.left {
                let refusal = LeftReason::Insert(left.reason);
                leave(&mut fates, index_of(left.finding), refusal);
            }
            for edit in &mut insertion.edits {
                edit.findings = edit.findings.iter().copied().filter_map(index_of).collect();
            }
            if !insertion.edits.is_empty() {
                let planned = Planned {
                    digest,
                    edits: insertion.edits,
                    original,
                    outcome: None,
                };
                drop(files.insert(path.to_owned(), planned));
            }
        }
        Self {
            before,
            fates,
            files,
            fs,
            not_restored: BTreeSet::new(),
            workspace,
        }
    }

    #[inline]
    #[must_use]
    pub fn has_edits(&self) -> bool {
        !self.files.is_empty()
    }

    #[inline]
    pub fn write(&mut self) {
        for (path, mut file) in mem::take(&mut self.files) {
            match file.write(self.fs, self.workspace, &path) {
                Ok(()) => drop(self.files.insert(path, file)),
                Err(refusal) => self.leave_file(&file, refusal),
            }
        }
    }

    #[inline]
    pub fn put_all_back(&mut self) {
        for (path, mut file) in mem::take(&mut self.files) {
            if file.put_back(self.fs, self.workspace, &path) {
                self.leave_file(&file, LeftReason::Unproven);
            } else {
                self.keep_as_found(path, &file);
            }
        }
    }

    #[inline]
    pub fn undo_unproven(&mut self, after: &RunFindings, last: bool) -> bool {
        self.release_changed_files();
        let undos = self.undos(after);
        let undone = !undos.is_empty();
        for (path, undo) in undos {
            if let Some(file) = self.files.remove(&path) {
                self.undo(path, file, &undo, last);
            }
        }
        undone
    }

    #[inline]
    #[must_use]
    pub fn finish(self) -> AcceptOutcome {
        AcceptOutcome {
            changed: self
                .files
                .into_iter()
                .filter_map(|(path, file)| {
                    let written = file.written(&path)?;
                    Some(ChangedFile {
                        original: file.original,
                        path,
                        written,
                    })
                })
                .collect(),
            not_restored: self.not_restored,
            tools: by_tool(self.before.findings, self.fates),
        }
    }

    fn leave_file(&mut self, file: &Planned, refusal: LeftReason) {
        let findings = file.edits.iter().flat_map(|edit| &edit.findings);
        leave(&mut self.fates, findings.copied(), refusal);
    }

    fn keep_as_found(&mut self, path: String, file: &Planned) {
        let refusal = if file.is_on_disk(self.workspace, &path) {
            LeftReason::NotWritten
        } else {
            LeftReason::FileChanged
        };
        self.leave_file(file, refusal);
        let _new = self.not_restored.insert(path);
    }

    fn release_changed_files(&mut self) {
        for (path, file) in mem::take(&mut self.files) {
            if file.is_on_disk(self.workspace, &path) {
                drop(self.files.insert(path, file));
            } else {
                self.keep_as_found(path, &file);
            }
        }
    }

    fn undo(&mut self, path: String, mut file: Planned, undo: &Undo, last: bool) {
        let rest = undo
            .rest
            .or_else(|| last.then_some(LeftReason::OtherFindings));
        let mut kept = Vec::new();
        for (index, edit) in file.edits.iter().enumerate() {
            match undo.edits.get(&index).copied().or(rest) {
                Some(LeftReason::NotSilenced) => {
                    for &finding in &edit.findings {
                        let refusal = if undo.unsilenced.contains(&finding) {
                            LeftReason::NotSilenced
                        } else {
                            LeftReason::SharedIgnore
                        };
                        leave(&mut self.fates, [finding], refusal);
                    }
                }
                Some(refusal) => leave(&mut self.fates, edit.findings.iter().copied(), refusal),
                None => kept.push(edit.clone()),
            }
        }
        if !file.put_back(self.fs, self.workspace, &path) {
            self.keep_as_found(path, &file);
            return;
        }
        file.edits = kept;
        if file.edits.is_empty() {
            return;
        }
        match file.write(self.fs, self.workspace, &path) {
            Ok(()) => drop(self.files.insert(path, file)),
            Err(refusal) => self.leave_file(&file, refusal),
        }
    }

    fn undos(&self, after: &RunFindings) -> BTreeMap<String, Undo> {
        let mut undos: BTreeMap<String, Undo> = BTreeMap::new();
        for (path, file) in &self.files {
            let written = file.written(path).map(|bytes| blake3(&bytes));
            if after.digests.get(path) != Some(&written) {
                undos.entry(path.clone()).or_default().rest = Some(LeftReason::Unproven);
            }
        }
        let mut everywhere = self.before.generates != after.generates;
        for (key, (expected, found)) in self.compare(after) {
            if expected == found {
                continue;
            }
            let Some((path, file)) = key.path.and_then(|path| self.files.get_key_value(path))
            else {
                everywhere = true;
                continue;
            };
            let undo = undos.entry(path.clone()).or_default();
            if found > expected {
                let is_same = |finding: &DiagnosticEvent| self.before_key(finding) == key;
                let accepted = file.edits.iter().flat_map(|edit| &edit.findings).copied();
                undo.unsilenced.extend(
                    accepted.filter(|&index| self.before.findings.get(index).is_some_and(is_same)),
                );
                let remains = self.edits_of(file, is_same);
                if undo.add(remains, LeftReason::NotSilenced) {
                    continue;
                }
            }
            let beside = key.at.map_or_else(Vec::new, |line| {
                self.edits_on(file, |covered| covered == line)
            });
            if !undo.add(beside, LeftReason::OtherFindings) {
                undo.rest = undo.rest.or(Some(LeftReason::OtherFindings));
            }
        }
        for change in &after.unformatted {
            let Some(file) = self.files.get(&change.path) else {
                continue;
            };
            let undo = undos.entry(change.path.clone()).or_default();
            for &(start, end, _) in &change.edits {
                let lines =
                    file.original_line(offset_of(start))..=file.original_line(offset_of(end));
                let beside = self.edits_on(file, |line| lines.contains(&line));
                if !undo.add(beside, LeftReason::OtherFindings) {
                    undo.rest = undo.rest.or(Some(LeftReason::OtherFindings));
                }
            }
        }
        if everywhere {
            for path in self.files.keys() {
                let rest = &mut undos.entry(path.clone()).or_default().rest;
                *rest = rest.or(Some(LeftReason::OtherFindings));
            }
        }
        undos
    }

    fn compare<'found>(
        &'found self,
        after: &'found RunFindings,
    ) -> BTreeMap<Key<'found>, (usize, usize)> {
        let comparable = |finding: &DiagnosticEvent| {
            finding.path.as_ref().is_none_or(|path| {
                self.files.contains_key(path)
                    || self.before.digests.get(path) == after.digests.get(path)
            })
        };
        let mut counts: BTreeMap<Key<'found>, (usize, usize)> = BTreeMap::new();
        for (finding, fate) in self.before.findings.iter().zip(&self.fates) {
            if fate.is_some() && comparable(finding) {
                let (expected, _) = counts.entry(self.before_key(finding)).or_default();
                *expected = expected.saturating_add(1);
            }
        }
        for finding in after.findings.iter().filter(|finding| comparable(finding)) {
            let key = self.key(finding, Planned::original_line);
            let (_, found) = counts.entry(key).or_default();
            *found = found.saturating_add(1);
        }
        counts
    }

    fn before_key<'found>(&self, finding: &'found DiagnosticEvent) -> Key<'found> {
        self.key(finding, Planned::line)
    }

    fn key<'found>(
        &self,
        finding: &'found DiagnosticEvent,
        line: fn(&Planned, usize) -> usize,
    ) -> Key<'found> {
        let path = finding.path.as_deref();
        let file = path.and_then(|path| self.files.get(path));
        Key {
            at: finding.range.map(|(start, _)| {
                let start = offset_of(start);
                file.map_or(start, |file| line(file, start))
            }),
            path,
            rule: finding.rule.as_deref(),
            tool: &finding.tool,
        }
    }

    fn edits_of<Matches>(&self, file: &Planned, matches: Matches) -> Vec<usize>
    where
        Matches: Fn(&DiagnosticEvent) -> bool,
    {
        let accepts = |edit: &Edit| {
            let mut findings = edit.findings.iter();
            findings.any(|&index| self.before.findings.get(index).is_some_and(&matches))
        };
        let edits = file.edits.iter().enumerate();
        edits
            .filter(|(_, edit)| accepts(edit))
            .map(|(index, _)| index)
            .collect()
    }

    fn edits_on<Covers>(&self, file: &Planned, covers: Covers) -> Vec<usize>
    where
        Covers: Fn(usize) -> bool,
    {
        let mut on = self.edits_of(file, |finding| {
            self.before_key(finding).at.is_some_and(&covers)
        });
        for (index, edit) in file.edits.iter().enumerate() {
            if covers(file.line(edit.range.start)) {
                on.push(index);
            }
        }
        on
    }
}

impl Undo {
    fn add(&mut self, edits: Vec<usize>, reason: LeftReason) -> bool {
        let found = !edits.is_empty();
        for edit in edits {
            let held = self.edits.entry(edit).or_insert(reason);
            if reason == LeftReason::NotSilenced {
                *held = reason;
            }
        }
        found
    }
}

fn by_tool(
    findings: Vec<DiagnosticEvent>,
    fates: Vec<Option<LeftReason>>,
) -> BTreeMap<String, ToolOutcome> {
    let mut tools: BTreeMap<String, ToolOutcome> = BTreeMap::new();
    for (finding, fate) in findings.into_iter().zip(fates) {
        let tool = tools.entry(finding.tool.clone()).or_default();
        match fate {
            None => tool.accepted.push(finding),
            Some(reason) => tool.left.push(LeftFinding { finding, reason }),
        }
    }
    tools
}

fn leave<Findings>(fates: &mut [Option<LeftReason>], findings: Findings, reason: LeftReason)
where
    Findings: IntoIterator<Item = usize>,
{
    for index in findings {
        if let Some(fate) = fates.get_mut(index) {
            let _held = fate.get_or_insert(reason);
        }
    }
}

fn wanted(finding: &DiagnosticEvent) -> Finding<'_> {
    Finding {
        rule: finding.rule.as_deref(),
        span: finding
            .range
            .map(|(start, end)| Span::Bytes(offset_of(start)..offset_of(end))),
        tool: &finding.tool,
    }
}

fn offset_of(offset: u64) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}

fn has_extension(path: &str, wanted: &[&str]) -> bool {
    let extension = Path::new(path).extension();
    extension.is_some_and(|found| wanted.iter().any(|name| found.eq_ignore_ascii_case(name)))
}

fn syntax_of(path: &str) -> Option<Syntax> {
    has_extension(path, &["py", "pyi", "pyw"]).then_some(Syntax::Python)
}
