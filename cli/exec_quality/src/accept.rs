use crate::WriteAtomic;
use crate::check_build::QualityFindings;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use core::{fmt, mem};
use dx_adopt::SourceTree;
use dx_digest::blake3;
use dx_error::DxError;
use dx_exec_core::common::{FileChange, apply_to_bytes, git_output};
use dx_generate::made_by_dx;
use dx_ignore_insert::{Edit, Finding, Form, LeftReason as InsertReason, Span, Syntax, insert};
use dx_output::{DiagnosticEvent, Severity};
use dx_path::state::in_dx_dirs;
use dx_path_resolve::workspace::resolve_target_in_workspace;
use dx_plan::args::Command;
use dx_plan::resolve::QueryRunner;
use dx_shipped_configs::SHIPPED_CONFIGS;
use std::path::Path;
use std::{fs, io};

type Digest = [u8; 32];
type PhaseDigests = BTreeMap<&'static str, Option<Digest>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeftReason {
    DxGenerated,
    FileChanged,
    Insert(InsertReason),
    LinguistMarked,
    Missing,
    NoDigest,
    NotRestored,
    NotSilenced,
    NotWritten,
    Notebook,
    OtherFindings,
    SharedIgnore,
    SymbolicLink,
    Unformatted,
    Unproven,
    Unreadable,
    UnsupportedFile,
    Untracked,
}

impl LeftReason {
    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::DxGenerated => "dx_generated",
            Self::FileChanged => "file_changed",
            Self::Insert(reason) => reason.name(),
            Self::LinguistMarked => "linguist_marked",
            Self::Missing => "missing",
            Self::NoDigest => "no_digest",
            Self::NotRestored => "not_restored",
            Self::NotSilenced => "not_silenced",
            Self::NotWritten => "not_written",
            Self::Notebook => "notebook",
            Self::OtherFindings => "other_findings",
            Self::SharedIgnore => "shared_ignore",
            Self::SymbolicLink => "symbolic_link",
            Self::Unformatted => "unformatted",
            Self::Unproven => "unproven",
            Self::Unreadable => "unreadable",
            Self::UnsupportedFile => "unsupported_file",
            Self::Untracked => "untracked",
        }
    }

    #[inline]
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::DxGenerated => "dx writes the file itself",
            Self::FileChanged => "the file changed during the run",
            Self::Insert(reason) => reason.text(),
            Self::LinguistMarked => "the file is marked linguist-generated or linguist-vendored",
            Self::Missing => "the file is gone",
            Self::NoDigest => "no phase recorded what it read of the file",
            Self::NotRestored => "dx could not put the file back",
            Self::NotSilenced => "the ignore did not hide the finding",
            Self::NotWritten => "dx could not write the file",
            Self::Notebook => "dx writes no ignores in notebooks",
            Self::OtherFindings => "the ignores changed other findings",
            Self::SharedIgnore => "another finding on the same ignore could not be accepted",
            Self::SymbolicLink => {
                "the path is a symbolic link, dx writes ignores only in the file it points to"
            }
            Self::Unformatted => "the file is not formatted, run dx format --apply first",
            Self::Unproven => "the check did not finish",
            Self::Unreadable => "dx cannot read the file",
            Self::UnsupportedFile => "dx writes no ignores in this kind of file yet",
            Self::Untracked => "Git does not track the file, run git add first",
        }
    }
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Cause {
    Appeared(DiagnosticEvent),
    Disappeared(DiagnosticEvent),
    Generation,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AcceptOutcome {
    pub causes: Vec<Cause>,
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
struct Found {
    event: DiagnosticEvent,
    phase: &'static str,
}

#[derive(Debug)]
pub struct RunFindings {
    conflicted: BTreeSet<String>,
    digests: BTreeMap<String, PhaseDigests>,
    findings: Vec<Found>,
    generates: bool,
    unformatted: Vec<FileChange>,
}

impl RunFindings {
    #[inline]
    pub fn collect<'found, Phases>(phases: Phases, generates: bool) -> Self
    where
        Phases: IntoIterator<Item = (Command, &'found QualityFindings)>,
    {
        let mut run = Self {
            conflicted: BTreeSet::new(),
            digests: BTreeMap::new(),
            findings: Vec::new(),
            generates,
            unformatted: Vec::new(),
        };
        let mut seen = BTreeSet::new();
        for (command, found) in phases {
            let phase = command.name();
            let mixed = found.mixed_originals.iter().map(|path| (path, None));
            let originals = found.original_digests.iter();
            for (path, digest) in originals
                .map(|(path, digest)| (path, Some(*digest)))
                .chain(mixed)
            {
                let checked = run.digests.entry(path.clone()).or_default();
                let _held = checked.insert(phase, digest);
            }
            for event in &found.status {
                if seen.insert((
                    event.path.as_deref(),
                    event.range,
                    event.tool.as_str(),
                    event.rule.as_deref(),
                    event.message.as_str(),
                )) {
                    run.findings.push(Found {
                        event: event.clone(),
                        phase,
                    });
                }
            }
            if command == Command::Format {
                run.conflicted.extend(found.conflicts.iter().cloned());
                run.unformatted.extend(found.changes.iter().cloned());
            }
        }
        run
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
    ) -> Result<Vec<u8>, LeftReason> {
        let phases = self.digests.get(path).ok_or(LeftReason::NoDigest)?;
        let digests: BTreeSet<Option<Digest>> = phases.values().copied().collect();
        let checked = digests.first().copied().flatten();
        let checked = checked
            .filter(|_| digests.len() == 1)
            .ok_or(LeftReason::FileChanged)?;
        if let Some(reason) = guarded.refusal(path) {
            return Err(reason);
        }
        if workspace.join(path).is_symlink() {
            return Err(LeftReason::SymbolicLink);
        }
        if has_extension(path, &["ipynb"]) {
            return Err(LeftReason::Notebook);
        }
        if self.conflicted.contains(path)
            || self.unformatted.iter().any(|change| change.path == path)
        {
            return Err(LeftReason::Unformatted);
        }
        match read_source(workspace, path) {
            Ok(bytes) if blake3(&bytes) == checked => Ok(bytes),
            Ok(_) => Err(LeftReason::FileChanged),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Err(LeftReason::Missing),
            Err(_) => Err(LeftReason::Unreadable),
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

struct Tally<'found> {
    event: &'found DiagnosticEvent,
    expected: usize,
    found: usize,
}

#[derive(Default)]
struct Undo {
    edits: BTreeMap<usize, LeftReason>,
    rest: Option<LeftReason>,
    unsilenced: BTreeSet<usize>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum OnDisk {
    Changed,
    Missing,
    Original,
    Unreadable,
    Written,
}

impl OnDisk {
    const fn refusal(self) -> LeftReason {
        match self {
            Self::Changed => LeftReason::FileChanged,
            Self::Missing => LeftReason::Missing,
            Self::Original | Self::Written => LeftReason::NotRestored,
            Self::Unreadable => LeftReason::Unreadable,
        }
    }
}

struct Planned {
    edits: Vec<Edit>,
    original: Vec<u8>,
    written: Vec<u8>,
}

impl Planned {
    fn new(original: Vec<u8>, edits: Vec<Edit>) -> Option<Self> {
        let replacements: Vec<(u64, u64, String)> = edits
            .iter()
            .map(|Edit { range, text, .. }| (range.start as u64, range.end as u64, text.clone()))
            .collect();
        let written = apply_to_bytes(&original, &replacements)?;
        Some(Self {
            edits,
            original,
            written,
        })
    }

    fn on_disk(&self, workspace: &Path, path: &str) -> OnDisk {
        match read_source(workspace, path) {
            Ok(bytes) if bytes == self.written => OnDisk::Written,
            Ok(bytes) if bytes == self.original => OnDisk::Original,
            Ok(_) => OnDisk::Changed,
            Err(error) if error.kind() == io::ErrorKind::NotFound => OnDisk::Missing,
            Err(_) => OnDisk::Unreadable,
        }
    }

    fn replace(
        &self,
        (fs, workspace): (&WriteAtomic, &Path),
        path: &str,
        (from, bytes): (OnDisk, &[u8]),
    ) -> Result<OnDisk, OnDisk> {
        let found = self.on_disk(workspace, path);
        if found != from {
            return Err(found);
        }
        if let Ok(file) = resolve_target_in_workspace(workspace, path) {
            let _judged_by_the_file = fs(&file, bytes);
        }
        Ok(self.on_disk(workspace, path))
    }

    fn put_back(&self, target: (&WriteAtomic, &Path), path: &str) -> OnDisk {
        let (Ok(found) | Err(found)) =
            self.replace(target, path, (OnDisk::Written, &self.original));
        found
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
    causes: Vec<Cause>,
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
            .field("causes", &self.causes)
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
        for (index, Found { event, .. }) in before.findings.iter().enumerate() {
            if !forms.iter().any(|form| form.tool() == event.tool) {
                leave(
                    &mut fates,
                    [index],
                    LeftReason::Insert(InsertReason::NoForm),
                );
                continue;
            }
            let held = by_path.entry(event.path.as_deref()).or_default();
            held.push((index, event));
        }
        let mut files = BTreeMap::new();
        for (reported, found) in by_path {
            let source = reported
                .ok_or(LeftReason::NoDigest)
                .and_then(|named| Ok((named, before.source(named, guarded, workspace)?)));
            let (path, original) = match source {
                Ok(source) => source,
                Err(refusal) => {
                    leave(&mut fates, found.iter().map(|&(index, _)| index), refusal);
                    continue;
                }
            };
            let Some(syntax) = syntax_of(path) else {
                let unsupported = found.iter().map(|&(index, _)| index);
                leave(&mut fates, unsupported, LeftReason::UnsupportedFile);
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
            if insertion.edits.is_empty() {
                continue;
            }
            if let Some(planned) = Planned::new(original, insertion.edits) {
                drop(files.insert(path.to_owned(), planned));
            } else {
                let unplanned = found.iter().map(|&(index, _)| index);
                leave(&mut fates, unplanned, LeftReason::NotWritten);
            }
        }
        Self {
            before,
            causes: Vec::new(),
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
    #[must_use]
    pub fn restored_every_file(&self) -> bool {
        self.not_restored.is_empty()
    }

    #[inline]
    pub fn write(&mut self) {
        for (path, file) in mem::take(&mut self.files) {
            self.write_file(path, file);
        }
    }

    #[inline]
    pub fn put_all_back(&mut self) {
        for (path, file) in mem::take(&mut self.files) {
            self.put_back(path, &file, LeftReason::Unproven);
        }
    }

    #[inline]
    pub fn undo_unproven(&mut self, after: &RunFindings, last: bool) -> bool {
        let released = self.release_changed_files();
        let (undos, causes) = self.undos(after);
        let undone = !undos.is_empty();
        self.causes.extend(causes);
        for (path, undo) in undos {
            if let Some(file) = self.files.remove(&path) {
                self.undo(path, file, &undo, last);
            }
        }
        released || undone
    }

    #[inline]
    #[must_use]
    pub fn finish(self) -> AcceptOutcome {
        let changed = self.files.into_iter().map(|(path, file)| ChangedFile {
            original: file.original,
            path,
            written: file.written,
        });
        AcceptOutcome {
            causes: self.causes,
            changed: changed.collect(),
            not_restored: self.not_restored,
            tools: by_tool(self.before.findings, self.fates),
        }
    }

    fn leave_file(&mut self, file: &Planned, refusal: LeftReason) {
        let findings = file.edits.iter().flat_map(|edit| &edit.findings);
        leave(&mut self.fates, findings.copied(), refusal);
    }

    fn keep_as_found(&mut self, path: String, file: &Planned, found: OnDisk) {
        self.leave_file(file, found.refusal());
        if found != OnDisk::Missing {
            let _new = self.not_restored.insert(path);
        }
    }

    fn write_file(&mut self, path: String, file: Planned) {
        let target = (self.fs, self.workspace);
        match file.replace(target, &path, (OnDisk::Original, &file.written)) {
            Ok(OnDisk::Written) => drop(self.files.insert(path, file)),
            Ok(OnDisk::Original) => self.leave_file(&file, LeftReason::NotWritten),
            Ok(found) => self.keep_as_found(path, &file, found),
            Err(found) => self.leave_file(&file, found.refusal()),
        }
    }

    fn put_back(&mut self, path: String, file: &Planned, refusal: LeftReason) {
        match file.put_back((self.fs, self.workspace), &path) {
            OnDisk::Original => self.leave_file(file, refusal),
            found => self.keep_as_found(path, file, found),
        }
    }

    fn release_changed_files(&mut self) -> bool {
        let mut released = false;
        for (path, file) in mem::take(&mut self.files) {
            match file.on_disk(self.workspace, &path) {
                OnDisk::Written => {
                    drop(self.files.insert(path, file));
                    continue;
                }
                OnDisk::Original => self.leave_file(&file, LeftReason::FileChanged),
                OnDisk::Unreadable => self.put_back(path, &file, LeftReason::Unreadable),
                found @ (OnDisk::Changed | OnDisk::Missing) => {
                    self.keep_as_found(path, &file, found);
                }
            }
            released = true;
        }
        released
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
        let found = file.put_back((self.fs, self.workspace), &path);
        if found != OnDisk::Original {
            self.keep_as_found(path, &file, found);
            return;
        }
        file.edits.clone_from(&kept);
        if kept.is_empty() {
            return;
        }
        match Planned::new(file.original.clone(), kept) {
            Some(again) => self.write_file(path, again),
            None => self.leave_file(&file, LeftReason::NotWritten),
        }
    }

    fn undos(&self, after: &RunFindings) -> (BTreeMap<String, Undo>, Vec<Cause>) {
        let mut undos: BTreeMap<String, Undo> = BTreeMap::new();
        if self.files.is_empty() {
            return (undos, Vec::new());
        }
        for (path, file) in &self.files {
            let written = blake3(&file.written);
            let checked = self.before.digests.get(path).map(|phases| {
                let phases = phases.keys().map(|phase| (*phase, Some(written)));
                phases.collect::<PhaseDigests>()
            });
            if after.digests.get(path) != checked.as_ref() {
                undos.entry(path.clone()).or_default().rest = Some(LeftReason::Unproven);
            } else if after.conflicted.contains(path) {
                undos.entry(path.clone()).or_default().rest = Some(LeftReason::OtherFindings);
            }
        }
        let mut causes = Vec::new();
        if self.before.generates != after.generates {
            causes.push(Cause::Generation);
        }
        for (
            key,
            Tally {
                event,
                expected,
                found,
            },
        ) in self.compare(after)
        {
            if expected == found {
                continue;
            }
            let Some((path, file)) = key.path.and_then(|path| self.files.get_key_value(path))
            else {
                causes.push(if found > expected {
                    Cause::Appeared(event.clone())
                } else {
                    Cause::Disappeared(event.clone())
                });
                continue;
            };
            let undo = undos.entry(path.clone()).or_default();
            if found > expected {
                let is_same = |finding: &DiagnosticEvent| self.before_key(finding) == key;
                let accepted = file.edits.iter().flat_map(|edit| &edit.findings).copied();
                undo.unsilenced.extend(
                    accepted.filter(|&index| self.before_event(index).is_some_and(is_same)),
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
        if !causes.is_empty() {
            for path in self.files.keys() {
                let rest = &mut undos.entry(path.clone()).or_default().rest;
                *rest = rest.or(Some(LeftReason::OtherFindings));
            }
        }
        (undos, causes)
    }

    fn before_event(&self, index: usize) -> Option<&DiagnosticEvent> {
        self.before.findings.get(index).map(|found| &found.event)
    }

    fn compare<'found>(
        &'found self,
        after: &'found RunFindings,
    ) -> BTreeMap<Key<'found>, Tally<'found>> {
        let comparable = |Found { event, phase }: &Found| {
            event.path.as_ref().is_none_or(|path| {
                let digest = |run: &RunFindings| run.digests.get(path)?.get(phase).copied();
                self.files.contains_key(path) || digest(&self.before) == digest(after)
            })
        };
        let tally = |event| Tally {
            event,
            expected: 0,
            found: 0,
        };
        let mut counts: BTreeMap<Key<'found>, Tally<'found>> = BTreeMap::new();
        for (held, fate) in self.before.findings.iter().zip(&self.fates) {
            if fate.is_some() && comparable(held) {
                let key = self.before_key(&held.event);
                let count = counts.entry(key).or_insert_with(|| tally(&held.event));
                count.expected = count.expected.saturating_add(1);
            }
        }
        for held in after.findings.iter().filter(|held| comparable(held)) {
            let key = self.key(&held.event, Planned::original_line);
            let count = counts.entry(key).or_insert_with(|| tally(&held.event));
            count.found = count.found.saturating_add(1);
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
            findings.any(|&index| self.before_event(index).is_some_and(&matches))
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

fn read_source(workspace: &Path, path: &str) -> io::Result<Vec<u8>> {
    fs::read(resolve_target_in_workspace(workspace, path)?)
}

fn by_tool(findings: Vec<Found>, fates: Vec<Option<LeftReason>>) -> BTreeMap<String, ToolOutcome> {
    let mut tools: BTreeMap<String, ToolOutcome> = BTreeMap::new();
    for (Found { event: finding, .. }, fate) in findings.into_iter().zip(fates) {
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
        is_error: finding.severity == Severity::Error,
        rule: finding
            .rule
            .as_deref()
            .map(|rule| name_in_tool(rule, &finding.tool)),
        span: finding
            .range
            .map(|(start, end)| Span::Bytes(offset_of(start)..offset_of(end))),
        tool: &finding.tool,
    }
}

fn name_in_tool<'rule>(rule: &'rule str, tool: &str) -> &'rule str {
    rule.strip_prefix(tool)
        .and_then(|name| name.strip_prefix('/'))
        .unwrap_or(rule)
}

fn offset_of(offset: u64) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}

fn has_extension(path: &str, wanted: &[&str]) -> bool {
    let extension = Path::new(path).extension();
    extension.is_some_and(|found| wanted.iter().any(|name| found.eq_ignore_ascii_case(name)))
}

fn syntax_of(path: &str) -> Option<Syntax> {
    let syntaxes: [(&[&str], Syntax); 4] = [
        (&["dart"], Syntax::Dart),
        (&["go"], Syntax::Go),
        (&["php"], Syntax::Php),
        (&["py", "pyi", "pyw"], Syntax::Python),
    ];
    let mut known = syntaxes.into_iter();
    known.find_map(|(extensions, syntax)| has_extension(path, extensions).then_some(syntax))
}
