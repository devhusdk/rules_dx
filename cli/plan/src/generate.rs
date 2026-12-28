use dx_diff::{DiffError, FilePatch, PatchKind, line_edits, render_patch};
use dx_error::notice::NoticeCode;
use dx_error::stdio::counted;
use dx_output::{ChangeEffect, ChangeEvent, ChangeKind, Edit, FinishedCounts, NoticeEvent};
use generation_result::{
    Error, FileText, file_text,
    proto::{
        Fix, GenerationManifest, Mode, UncheckedFile, UncheckedReason, UnresolvedImport,
        UnusedDirective, WriteOutcome,
    },
};

pub(crate) const IGNORED_IMPORT_MESSAGE: &str =
    "Static import intentionally contributes no Bazel dependency";

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ProjectedError {
    pub fix: Option<(String, String)>,
    pub import: Option<String>,
    pub kind: Option<String>,
    pub language: String,
    pub message: String,
    pub package: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ProjectedFile {
    pub candidate: String,
    pub change: ChangeEvent,
    pub failure_code: Option<String>,
    pub original: String,
    pub outcome: Option<ChangeEffect>,
}

impl ProjectedFile {
    fn followed_by(self, next: Self) -> Self {
        if self.outcome != Some(ChangeEffect::Applied) {
            return next;
        }
        let edits = line_edits(&self.original, &next.candidate)
            .into_iter()
            .map(|(start, end, replacement)| Edit {
                start,
                end,
                replacement,
            })
            .collect();
        Self {
            candidate: next.candidate,
            change: ChangeEvent {
                edits,
                ..self.change
            },
            failure_code: next.failure_code,
            original: self.original,
            outcome: next.outcome,
        }
    }

    fn changes_nothing(&self) -> bool {
        self.outcome == Some(ChangeEffect::Applied)
            && self.change.kind == ChangeKind::Modify
            && self.original == self.candidate
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ProjectedManifest {
    pub errors: Vec<ProjectedError>,
    pub files: Vec<ProjectedFile>,
    pub is_check: bool,
    pub notices: Vec<NoticeEvent>,
    pub results_complete: bool,
    pub needs_hand_edit: bool,
    pub unresolved: Vec<UnresolvedImport>,
}

impl ProjectedManifest {
    #[must_use]
    #[inline]
    pub fn applied(&self) -> u64 {
        count_u64(
            self.files
                .iter()
                .filter(|file| file.outcome == Some(ChangeEffect::Applied))
                .count(),
        )
    }

    #[must_use]
    #[inline]
    pub const fn clean() -> Self {
        Self {
            errors: Vec::new(),
            files: Vec::new(),
            is_check: true,
            notices: Vec::new(),
            results_complete: true,
            needs_hand_edit: false,
            unresolved: Vec::new(),
        }
    }

    #[must_use]
    #[inline]
    pub fn creates(&self) -> u64 {
        count_u64(
            self.files
                .iter()
                .filter(|file| file.change.kind == ChangeKind::Create)
                .count(),
        )
    }

    #[must_use]
    #[inline]
    pub fn effect_of(file: &ProjectedFile) -> (ChangeEffect, Option<&str>) {
        match file.outcome {
            None => (ChangeEffect::Proposed, None),
            Some(ChangeEffect::Refused) => (ChangeEffect::Refused, file.failure_code.as_deref()),
            Some(effect) => (effect, None),
        }
    }

    #[must_use]
    #[inline]
    pub fn exit_code(&self, bazel_code: i32) -> i32 {
        if bazel_code != 0i32 {
            return bazel_code;
        }
        if !self.results_complete {
            return 1;
        }
        if self.is_check {
            i32::from(self.needs_hand_edit || !self.files.is_empty())
        } else {
            i32::from(self.not_applied() > 0)
        }
    }

    #[must_use]
    #[inline]
    pub fn finished_counts(&self) -> FinishedCounts {
        FinishedCounts {
            results_complete: Some(self.results_complete),
            run_id: None,
            diagnostics: None,
            findings: None,
            changes: Some([self.creates(), self.modifies()]),
            effects: if self.is_check {
                None
            } else {
                Some([self.applied(), self.not_applied()])
            },
            tests: None,
            actions: None,
            bes_url: None,
            phases: Vec::new(),
        }
    }

    #[must_use]
    #[inline]
    pub fn followed_by(self, next: Self) -> Self {
        let mut files = self.files;
        for later in next.files {
            let at = files
                .iter()
                .position(|file| file.change.path == later.change.path);
            let merged = match at {
                Some(index) => files.remove(index).followed_by(later),
                None => later,
            };
            files.push(merged);
        }
        files.retain(|file| !file.changes_nothing());
        let mut notices = self.notices;
        if next.results_complete {
            notices.retain(|notice| !is_unresolved(notice));
        }
        for notice in next.notices {
            if !notices.contains(&notice) {
                notices.push(notice);
            }
        }
        Self {
            files,
            notices,
            ..next
        }
    }

    #[must_use]
    #[inline]
    pub const fn is_clean(&self) -> bool {
        self.results_complete
            && self.files.is_empty()
            && self.errors.is_empty()
            && !self.needs_hand_edit
    }

    #[must_use]
    pub(crate) fn modifies(&self) -> u64 {
        count_u64(
            self.files
                .iter()
                .filter(|file| file.change.kind == ChangeKind::Modify)
                .count(),
        )
    }

    #[must_use]
    #[inline]
    pub fn not_applied(&self) -> u64 {
        count_u64(
            self.files
                .iter()
                .filter(|file| file.outcome == Some(ChangeEffect::Refused))
                .count(),
        )
    }

    #[must_use]
    #[inline]
    pub fn sorted_files(&self) -> Vec<&ProjectedFile> {
        let mut ordered: Vec<&ProjectedFile> = self.files.iter().collect();
        ordered.sort_by(|left, right| {
            left.change
                .path
                .as_bytes()
                .cmp(right.change.path.as_bytes())
        });
        ordered
    }
}

fn count_u64(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

#[must_use]
pub(crate) fn manifest_is_check(manifest: &GenerationManifest) -> bool {
    manifest.mode == i32::from(Mode::Check)
}

fn map_outcome(
    path: &str,
    outcome: i32,
    failure_code: &str,
) -> Result<(Option<ChangeEffect>, Option<String>), Error> {
    match WriteOutcome::try_from(outcome) {
        Ok(WriteOutcome::Applied) => Ok((Some(ChangeEffect::Applied), None)),
        Ok(WriteOutcome::NotApplied) => {
            Ok((Some(ChangeEffect::Refused), Some(failure_code.to_owned())))
        }
        _ => Err(Error::InvalidOutcome {
            path: path.to_owned(),
            found: outcome,
        }),
    }
}

#[inline]
pub fn project(manifest: &GenerationManifest) -> Result<ProjectedManifest, Error> {
    let is_check = manifest_is_check(manifest);
    let results_complete = manifest
        .scopes
        .iter()
        .all(|scope| scope.results_complete == Some(true));
    let mut files = Vec::with_capacity(manifest.files.len());
    for file in &manifest.files {
        let (original, candidate, change) = match file_text(file)? {
            FileText::Created { content } => (
                String::new(),
                content.to_owned(),
                ChangeEvent {
                    path: file.path.clone(),
                    kind: ChangeKind::Create,
                    source_digest: None,
                    edits: vec![Edit {
                        start: 0,
                        end: 0,
                        replacement: content.to_owned(),
                    }],
                },
            ),
            FileText::Modified(text) => (
                text.original.to_owned(),
                text.candidate,
                ChangeEvent {
                    path: file.path.clone(),
                    kind: ChangeKind::Modify,
                    source_digest: Some(dx_digest::to_hex(text.original_digest)),
                    edits: text
                        .edits
                        .iter()
                        .map(|edit| Edit {
                            start: edit.start_byte,
                            end: edit.end_byte,
                            replacement: edit.text.to_owned(),
                        })
                        .collect(),
                },
            ),
        };
        let (outcome, failure_code) = if is_check {
            (None, None)
        } else {
            map_outcome(&file.path, file.outcome, &file.failure_code)?
        };
        files.push(ProjectedFile {
            candidate,
            change,
            failure_code,
            original,
            outcome,
        });
    }
    let mut notices = Vec::with_capacity(
        manifest
            .ignored_imports
            .len()
            .saturating_add(manifest.ancestor_owned.len())
            .saturating_add(manifest.names_taken.len())
            .saturating_add(manifest.missing_mains.len())
            .saturating_add(manifest.lost_deps.len())
            .saturating_add(manifest.dep_notices.len())
            .saturating_add(manifest.skipped_files.len())
            .saturating_add(manifest.unchecked_files.len())
            .saturating_add(manifest.unused_directives.len()),
    );
    for ignored in &manifest.ignored_imports {
        let mut notice = NoticeEvent::info(NoticeCode::IgnoredImport, IGNORED_IMPORT_MESSAGE);
        notice.path = Some(ignored.path.clone());
        notice.language = Some(ignored.language.clone());
        notice.import = Some(ignored.import.clone());
        notices.push(notice);
    }
    for owned in &manifest.ancestor_owned {
        let mut notice = NoticeEvent::info(
            NoticeCode::AncestorOwned,
            format!(
                "No BUILD file created in //{}: {} lists files under it",
                owned.package, owned.rule
            ),
        );
        notice.path = Some(owned.package.clone());
        notices.push(notice);
    }
    for taken in &manifest.names_taken {
        let mut notice = NoticeEvent::info(NoticeCode::NameTaken, taken.message.clone());
        notice.path = Some(taken.path.clone());
        notice.language = Some(taken.language.clone());
        notices.push(notice);
    }
    for (code, items) in [
        (NoticeCode::MissingMain, &manifest.missing_mains),
        (NoticeCode::LostDeps, &manifest.lost_deps),
        (NoticeCode::DepNotice, &manifest.dep_notices),
        (NoticeCode::SkippedFile, &manifest.skipped_files),
    ] {
        for item in items {
            let mut notice = NoticeEvent::info(code, item.message.clone());
            notice.path = Some(item.path.clone());
            notice.fix = item.fix.as_ref().map(fix_pair);
            if let Some(unresolved) = &item.unresolved {
                notice.language = Some(unresolved.language.clone());
                notice.import = Some(unresolved.import.clone());
            }
            notices.push(notice);
        }
    }
    for file in &manifest.unchecked_files {
        let (code, message) = if file.reason == i32::from(UncheckedReason::ThirdParty) {
            (
                NoticeCode::ThirdPartyFile,
                format!(
                    "{} is in {}, a rule of another project; dx does not check it. To check it, list it in a target loaded from rules_dx",
                    file.path, file.rule
                ),
            )
        } else if file.reason == i32::from(UncheckedReason::ForeignSchema) {
            (
                NoticeCode::ForeignSchema,
                format!(
                    "{} names the schema {}, but dx cannot list that schema in its package; dx does not check the file. Run dx generate on the package of the schema too. If Git, Bazel or dx ignores the schema, list the file in a target with that label in schemas",
                    file.path, file.rule
                ),
            )
        } else if is_unreadable_target(file) {
            (
                NoticeCode::UnreadableSources,
                format!(
                    "{}: dx cannot read which sources {} builds; write them as a list, constant, glob or select",
                    file.path, file.rule
                ),
            )
        } else {
            (
                NoticeCode::UnreadableSources,
                format!(
                    "{}: dx cannot read which sources {} builds. Write them as a list, constant, glob or select; if it is a macro, call its rule directly",
                    file.path, file.rule
                ),
            )
        };
        let mut notice = if is_unreadable_target(file) {
            NoticeEvent::warning(code, message)
        } else {
            NoticeEvent::info(code, message)
        };
        notice.path = Some(file.path.clone());
        notices.push(notice);
    }
    for unused in &manifest.unused_directives {
        let effect = if unused.depends_on_files {
            "does nothing in this checkout"
        } else {
            "does nothing; delete the line"
        };
        let message = format!(
            "{}:{}: `{}` {effect}",
            unused.path, unused.line, unused.directive
        );
        let mut notice = if is_stale(unused) {
            NoticeEvent::warning(NoticeCode::UnusedDirective, message)
        } else {
            NoticeEvent::info(NoticeCode::UnusedDirective, message)
        };
        notice.path = Some(unused.path.clone());
        notices.push(notice);
    }
    let errors = manifest
        .errors
        .iter()
        .map(|error| ProjectedError {
            language: error.language.clone(),
            package: error.package.clone(),
            message: error.message.clone(),
            kind: error.kind.clone(),
            import: error.import.clone(),
            fix: error.fix.as_ref().map(fix_pair),
        })
        .collect();
    let failed = manifest
        .errors
        .iter()
        .filter(|error| error.kind.as_deref() == Some("unresolved_import"))
        .filter_map(|error| {
            Some(UnresolvedImport {
                language: error.language.clone(),
                package: error.package.clone().unwrap_or_default(),
                import: error.import.clone()?,
                modules: error.modules.clone(),
            })
        });
    let of_named_targets = manifest
        .dep_notices
        .iter()
        .filter_map(|notice| notice.unresolved.clone());
    Ok(ProjectedManifest {
        errors,
        files,
        is_check,
        notices,
        results_complete,
        needs_hand_edit: manifest.unused_directives.iter().any(is_stale)
            || manifest.unchecked_files.iter().any(is_unreadable_target),
        unresolved: failed.chain(of_named_targets).collect(),
    })
}

fn is_unresolved(notice: &NoticeEvent) -> bool {
    notice.code == NoticeCode::DepNotice && notice.import.is_some()
}

fn fix_pair(fix: &Fix) -> (String, String) {
    (fix.file.clone(), fix.directive.clone())
}

fn is_unreadable_target(file: &UncheckedFile) -> bool {
    file.reason == i32::from(UncheckedReason::UnreadableTarget)
}

const fn is_stale(unused: &UnusedDirective) -> bool {
    unused.affects_targets && !unused.depends_on_files
}

#[must_use]
#[inline]
pub fn refused_lines(projected: &ProjectedManifest) -> Vec<String> {
    projected
        .sorted_files()
        .into_iter()
        .filter(|file| file.outcome == Some(ChangeEffect::Refused))
        .map(|file| {
            format!(
                "Not applied: {} ({})",
                file.change.path,
                file.failure_code.as_deref().unwrap_or("unknown")
            )
        })
        .collect()
}

#[inline]
pub fn render_diff(projected: &ProjectedManifest) -> Result<String, DiffError> {
    let sorted = projected.sorted_files();
    let patches: Vec<FilePatch<'_>> = sorted
        .iter()
        .map(|file| FilePatch {
            path: file.change.path.as_str(),
            kind: match file.change.kind {
                ChangeKind::Modify => PatchKind::Modify,
                ChangeKind::Create => PatchKind::Create,
            },
            original: file.original.as_str(),
            candidate: file.candidate.as_str(),
        })
        .collect();
    render_patch(&patches)
}

#[must_use]
#[inline]
pub fn text_lines(projected: &ProjectedManifest) -> Vec<String> {
    let mut lines = Vec::with_capacity(
        projected
            .files
            .len()
            .saturating_add(projected.notices.len()),
    );
    for file in projected.sorted_files() {
        if file.outcome == Some(ChangeEffect::Refused) {
            continue;
        }
        match file.change.kind {
            ChangeKind::Create => lines.push(format!("Created {}", file.change.path)),
            ChangeKind::Modify => lines.push(format!("Modified {}", file.change.path)),
        }
    }
    let mut ancestor_owned = 0_usize;
    let mut third_party = 0_usize;
    for notice in &projected.notices {
        if notice.code == NoticeCode::AncestorOwned {
            ancestor_owned = ancestor_owned.saturating_add(1);
            continue;
        }
        if notice.code == NoticeCode::ThirdPartyFile {
            third_party = third_party.saturating_add(1);
            continue;
        }
        if matches!(
            notice.code,
            NoticeCode::DepNotice
                | NoticeCode::ForeignSchema
                | NoticeCode::LostDeps
                | NoticeCode::MissingMain
                | NoticeCode::NameTaken
                | NoticeCode::SkippedFile
                | NoticeCode::UnreadableSources
                | NoticeCode::UnusedDirective
        ) {
            lines.push(notice.message.clone());
            continue;
        }
        let path = notice.path.as_deref().unwrap_or("");
        let language = notice.language.as_deref().unwrap_or("");
        let import = notice.import.as_deref().unwrap_or("");
        lines.push(format!(
            "Ignored import '{import}' in {path} [{language}]: {IGNORED_IMPORT_MESSAGE}"
        ));
    }
    if ancestor_owned > 0 {
        lines.push(format!(
            "No BUILD file created in {}: a target in a parent package lists the files",
            counted(ancestor_owned, "directory", "directories")
        ));
    }
    if third_party > 0 {
        lines.push(format!(
            "Not checked: {} in rules of other projects. To check a file, list it in a target loaded from rules_dx; --output json names the files",
            counted(third_party, "file", "files")
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_digest::blake3 as digest;
    use dx_output::{change_event, notice_event};
    use generation_result::proto;
    use generation_result::proto::{
        Edit as ProtoEdit, FileResult, IgnoredImport, Modification, Scope, file_result,
    };

    const PKG: &str = "pkg/BUILD.bazel";

    fn check_manifest() -> GenerationManifest {
        GenerationManifest {
            mode: i32::from(Mode::Check),
            scopes: vec![scope("//...", true)],
            files: vec![modify_file(
                "pkg/BUILD.bazel",
                b"a\n",
                b"b\n",
                WriteOutcome::Unspecified,
                "",
            )],
            ignored_imports: vec![ignored("pkg/a.rs", "rust", "optional")],
            errors: vec![],
            ancestor_owned: vec![],
            names_taken: vec![],
            missing_mains: vec![],
            lost_deps: vec![],
            dep_notices: vec![],
            skipped_files: vec![],
            unused_directives: vec![],
            unchecked_files: vec![],
        }
    }

    #[test]
    fn check_projection_has_no_outcomes_and_valid_events() {
        let projected = project(&check_manifest()).unwrap();
        assert!(projected.is_check);
        assert!(projected.results_complete);
        assert_eq!(projected.files.len(), 1);
        assert_eq!(projected.creates(), 0);
        assert_eq!(projected.modifies(), 1);
        assert_eq!(projected.applied(), 0);
        assert_eq!(projected.not_applied(), 0);
        assert_eq!(projected.files[0].outcome, None);
        assert_eq!(projected.files[0].failure_code, None);
        assert_eq!(projected.files[0].change.kind, ChangeKind::Modify);
        assert_eq!(projected.files[0].original, "a\n");
        assert_eq!(projected.files[0].candidate, "b\n");
        assert_eq!(projected.files[0].change.edits.len(), 1);
        assert_eq!(
            projected.files[0]
                .change
                .source_digest
                .as_ref()
                .unwrap()
                .len(),
            64
        );
        let (effect, reason) = ProjectedManifest::effect_of(&projected.files[0]);
        assert_eq!(effect, ChangeEffect::Proposed, "check runs write nothing");
        drop(change_event(&projected.files[0].change, effect, reason, false).unwrap());
        drop(notice_event(&projected.notices[0]).unwrap());
        assert_eq!(projected.notices[0].code, NoticeCode::IgnoredImport);
        assert_eq!(projected.notices[0].severity, "info");
        assert_eq!(projected.notices[0].message, IGNORED_IMPORT_MESSAGE);
        assert_eq!(projected.notices[0].scope, None);
        assert_eq!(projected.notices[0].related_command, None);
        let counts = projected.finished_counts();
        assert_eq!(counts.results_complete, Some(true));
        assert_eq!(counts.diagnostics, None);
        assert_eq!(counts.changes, Some([0, 1]));
        assert_eq!(counts.effects, None);
        assert_eq!(projected.exit_code(0), 1i32);
        assert_eq!(projected.exit_code(3), 3i32);
        assert_eq!(text_lines(&projected), vec![
            "Modified pkg/BUILD.bazel".to_owned(),
            "Ignored import 'optional' in pkg/a.rs [rust]: Static import intentionally contributes no Bazel dependency".to_owned(),
        ]);
        let diff = render_diff(&projected).unwrap();
        assert!(diff.contains("--- a/pkg/BUILD.bazel"));
        assert!(diff.contains("+++ b/pkg/BUILD.bazel"));
    }

    fn create_file(
        path: &str,
        content: &[u8],
        outcome: WriteOutcome,
        failure_code: &str,
    ) -> FileResult {
        FileResult {
            path: path.to_owned(),
            scope_index: 0,
            change: Some(file_result::Change::CreateContent(content.to_vec())),
            outcome: i32::from(outcome),
            failure_code: failure_code.to_owned(),
        }
    }

    fn default_manifest() -> GenerationManifest {
        GenerationManifest {
            mode: i32::from(Mode::Default),
            scopes: vec![scope("//...", true)],
            files: vec![
                create_file("z/BUILD.bazel", b"c\n", WriteOutcome::Applied, ""),
                modify_file(
                    "a/BUILD.bazel",
                    b"a\n",
                    b"b\n",
                    WriteOutcome::NotApplied,
                    "io_error",
                ),
            ],
            ignored_imports: vec![ignored("pkg/a.rs", "rust", "optional")],
            errors: vec![],
            ancestor_owned: vec![],
            names_taken: vec![],
            missing_mains: vec![],
            lost_deps: vec![],
            dep_notices: vec![],
            skipped_files: vec![],
            unused_directives: vec![],
            unchecked_files: vec![],
        }
    }

    #[test]
    fn default_projection_keeps_attempt_order_and_sorts_presentation() {
        let projected = project(&default_manifest()).unwrap();
        assert!(!projected.is_check);
        assert!(projected.results_complete);
        assert_eq!(projected.files.len(), 2);
        assert_eq!(projected.creates(), 1);
        assert_eq!(projected.modifies(), 1);
        assert_eq!(projected.applied(), 1);
        assert_eq!(projected.not_applied(), 1);
        assert_eq!(projected.files[0].change.path, "z/BUILD.bazel");
        assert_eq!(projected.files[1].change.path, "a/BUILD.bazel");
        assert_eq!(projected.files[0].outcome, Some(ChangeEffect::Applied));
        assert_eq!(projected.files[0].failure_code, None);
        assert_eq!(projected.files[1].outcome, Some(ChangeEffect::Refused));
        assert_eq!(projected.files[1].failure_code.as_deref(), Some("io_error"));
        assert_eq!(projected.files[0].change.kind, ChangeKind::Create);
        assert_eq!(projected.files[0].original, "");
        let sorted: Vec<&str> = projected
            .sorted_files()
            .iter()
            .map(|file| file.change.path.as_str())
            .collect();
        assert_eq!(sorted, vec!["a/BUILD.bazel", "z/BUILD.bazel"]);
        for file in &projected.files {
            let (effect, reason) = ProjectedManifest::effect_of(file);
            drop(change_event(&file.change, effect, reason, true).unwrap());
        }
        assert_eq!(
            ProjectedManifest::effect_of(&projected.files[0]),
            (ChangeEffect::Applied, None)
        );
        assert_eq!(
            ProjectedManifest::effect_of(&projected.files[1]),
            (ChangeEffect::Refused, Some("io_error"))
        );
        let counts = projected.finished_counts();
        assert_eq!(counts.changes, Some([1, 1]));
        assert_eq!(counts.effects, Some([1, 1]));
        assert_eq!(projected.exit_code(0), 1i32);
        assert_eq!(
            text_lines(&projected),
            vec![
                "Created z/BUILD.bazel".to_owned(),
                "Ignored import 'optional' in pkg/a.rs [rust]: Static import intentionally contributes no Bazel dependency".to_owned(),
            ]
        );
        assert_eq!(
            refused_lines(&projected),
            vec!["Not applied: a/BUILD.bazel (io_error)".to_owned()]
        );
        let diff = render_diff(&projected).unwrap();
        assert!(diff.find("a/BUILD.bazel").unwrap() < diff.find("z/BUILD.bazel").unwrap());
        assert!(diff.contains("--- /dev/null"));
    }

    fn run_that_leaves(files: Vec<FileResult>) -> ProjectedManifest {
        project(&GenerationManifest {
            files,
            ..default_manifest()
        })
        .unwrap()
    }

    #[test]
    fn runs_after_each_other_read_as_one_change_per_file() {
        let applied = |original: &[u8], candidate: &[u8]| {
            modify_file(PKG, original, candidate, WriteOutcome::Applied, "")
        };
        let refused = |original: &[u8], candidate: &[u8]| {
            modify_file(
                PKG,
                original,
                candidate,
                WriteOutcome::NotApplied,
                "io_error",
            )
        };
        let created = |content: &[u8]| create_file(PKG, content, WriteOutcome::Applied, "");
        for (name, first, second, want) in [
            (
                "two edits are one",
                applied(b"a\n", b"b\n"),
                Some(applied(b"b\n", b"c\n")),
                Some((ChangeKind::Modify, "a\n", "c\n", ChangeEffect::Applied)),
            ),
            (
                "an edited new file stays new",
                created(b"b\n"),
                Some(applied(b"b\n", b"c\n")),
                Some((ChangeKind::Create, "", "c\n", ChangeEffect::Applied)),
            ),
            (
                "an undone edit is no change",
                applied(b"a\n", b"b\n"),
                Some(applied(b"b\n", b"a\n")),
                None,
            ),
            (
                "a write that failed is replaced by the one that worked",
                refused(b"a\n", b"b\n"),
                Some(applied(b"a\n", b"c\n")),
                Some((ChangeKind::Modify, "a\n", "c\n", ChangeEffect::Applied)),
            ),
            (
                "a file the second run leaves alone keeps its change",
                applied(b"a\n", b"b\n"),
                None,
                Some((ChangeKind::Modify, "a\n", "b\n", ChangeEffect::Applied)),
            ),
        ] {
            let both = run_that_leaves(vec![first])
                .followed_by(run_that_leaves(second.into_iter().collect()));
            let got: Vec<_> = both
                .files
                .iter()
                .map(|file| {
                    (
                        file.change.kind,
                        file.original.as_str(),
                        file.candidate.as_str(),
                        file.outcome.unwrap(),
                    )
                })
                .collect();
            assert_eq!(got, Vec::from_iter(want), "{name}");
            for file in &both.files {
                let edits = line_edits(&file.original, &file.candidate);
                assert_eq!(file.change.edits.len(), edits.len(), "{name}");
            }
            assert_eq!(
                both.notices.len(),
                1,
                "{name}: a repeated notice shows once"
            );
        }
    }

    #[test]
    fn diff_errors_surface_unrepresentable_paths() {
        let projected = ProjectedManifest {
            files: vec![
                ProjectedFile {
                    change: ChangeEvent {
                        path: "bad\tpath/BUILD.bazel".to_owned(),
                        kind: ChangeKind::Modify,
                        source_digest: None,
                        edits: vec![],
                    },
                    original: "a\n".to_owned(),
                    candidate: "b\n".to_owned(),
                    outcome: None,
                    failure_code: None,
                },
                ProjectedFile {
                    change: ChangeEvent {
                        path: "bad\tpath/BUILD.bazel".to_owned(),
                        kind: ChangeKind::Modify,
                        source_digest: None,
                        edits: vec![],
                    },
                    original: "a\n".to_owned(),
                    candidate: "b\n".to_owned(),
                    outcome: None,
                    failure_code: None,
                },
            ],
            notices: vec![],
            errors: vec![],
            results_complete: true,
            needs_hand_edit: false,
            unresolved: vec![],
            is_check: true,
        };
        drop(render_diff(&projected).unwrap_err());
    }

    #[test]
    fn empty_create_fails_to_render_a_diff() {
        let manifest = GenerationManifest {
            mode: i32::from(Mode::Default),
            scopes: vec![scope("//...", true)],
            files: vec![create_file("e/BUILD.bazel", b"", WriteOutcome::Applied, "")],
            ignored_imports: vec![],
            errors: vec![],
            ancestor_owned: vec![],
            names_taken: vec![],
            missing_mains: vec![],
            lost_deps: vec![],
            dep_notices: vec![],
            skipped_files: vec![],
            unused_directives: vec![],
            unchecked_files: vec![],
        };
        let projected = project(&manifest).unwrap();
        assert_eq!(projected.files[0].candidate, "");
        assert_eq!(
            render_diff(&projected).expect_err("no hunk can express an empty file"),
            DiffError::EmptyCreate {
                path: "e/BUILD.bazel".to_owned()
            }
        );
        assert_eq!(projected.exit_code(0), 0i32);
    }

    #[test]
    fn empty_manifest_projects_to_zero_counts() {
        let manifest = GenerationManifest {
            mode: i32::from(Mode::Check),
            scopes: vec![scope("//...", true)],
            files: vec![],
            ignored_imports: vec![],
            errors: vec![],
            ancestor_owned: vec![],
            names_taken: vec![],
            missing_mains: vec![],
            lost_deps: vec![],
            dep_notices: vec![],
            skipped_files: vec![],
            unused_directives: vec![],
            unchecked_files: vec![],
        };
        let projected = project(&manifest).unwrap();
        assert_eq!(projected.files, Vec::<ProjectedFile>::new());
        assert_eq!(projected.notices, Vec::<NoticeEvent>::new());
        assert_eq!(projected.creates(), 0);
        assert_eq!(projected.modifies(), 0);
        assert_eq!(projected.applied(), 0);
        assert_eq!(projected.not_applied(), 0);
        assert_eq!(projected.sorted_files(), Vec::<&ProjectedFile>::new());
        assert_eq!(text_lines(&projected), Vec::<String>::new());
        assert_eq!(render_diff(&projected).unwrap(), "");
        assert_eq!(
            projected.finished_counts(),
            FinishedCounts {
                results_complete: Some(true),
                run_id: None,
                diagnostics: None,
                findings: None,
                changes: Some([0, 0]),
                effects: None,
                tests: None,
                actions: None,
                bes_url: None,
                phases: Vec::new(),
            }
        );
        assert_eq!(projected.exit_code(0), 0i32);
    }

    #[test]
    fn exit_code_covers_bazel_incomplete_and_success_shapes() {
        let mut incomplete = default_manifest();
        incomplete.scopes[0].results_complete = Some(false);
        let incomplete = project(&incomplete).unwrap();
        assert!(!incomplete.results_complete);
        assert_eq!(incomplete.exit_code(0), 1i32);
        assert_eq!(incomplete.exit_code(2), 2i32);

        let success_manifest = GenerationManifest {
            mode: i32::from(Mode::Default),
            scopes: vec![scope("//...", true)],
            files: vec![create_file(
                "s/BUILD.bazel",
                b"x\n",
                WriteOutcome::Applied,
                "",
            )],
            ignored_imports: vec![],
            errors: vec![],
            ancestor_owned: vec![],
            names_taken: vec![],
            missing_mains: vec![],
            lost_deps: vec![],
            dep_notices: vec![],
            skipped_files: vec![],
            unused_directives: vec![],
            unchecked_files: vec![],
        };
        let success = project(&success_manifest).unwrap();
        assert_eq!(success.exit_code(0), 0i32);
        assert_eq!(success.finished_counts().effects, Some([1, 0]));

        let check_empty_manifest = GenerationManifest {
            mode: i32::from(Mode::Check),
            scopes: vec![scope("//...", true)],
            files: vec![],
            ignored_imports: vec![],
            errors: vec![],
            ancestor_owned: vec![],
            names_taken: vec![],
            missing_mains: vec![],
            lost_deps: vec![],
            dep_notices: vec![],
            skipped_files: vec![],
            unused_directives: vec![],
            unchecked_files: vec![],
        };
        let check_empty = project(&check_empty_manifest).unwrap();
        assert_eq!(check_empty.exit_code(0), 0i32);
        assert_eq!(check_empty.finished_counts().effects, None);
    }

    fn ignored(path: &str, language: &str, import: &str) -> IgnoredImport {
        IgnoredImport {
            path: path.to_owned(),
            language: language.to_owned(),
            import: import.to_owned(),
            scope_index: 0,
        }
    }

    #[test]
    fn mode_helpers_match_invocation() {
        let check = check_manifest();
        let default = default_manifest();
        assert!(manifest_is_check(&check));
        assert!(!manifest_is_check(&default));
    }

    fn modify_file(
        path: &str,
        original: &[u8],
        replacement: &[u8],
        outcome: WriteOutcome,
        failure_code: &str,
    ) -> FileResult {
        let end = u64::try_from(original.len()).expect("fixture fits u64");
        FileResult {
            path: path.to_owned(),
            scope_index: 0,
            change: Some(file_result::Change::Modification(Modification {
                original_digest: digest(original).to_vec(),
                original_content: original.to_vec(),
                edits: vec![ProtoEdit {
                    start_byte: 0,
                    end_byte: end,
                    replacement: replacement.to_vec(),
                }],
            })),
            outcome: i32::from(outcome),
            failure_code: failure_code.to_owned(),
        }
    }

    #[test]
    fn outcome_mapping_covers_all_shapes() {
        assert_eq!(
            map_outcome("p/BUILD.bazel", i32::from(WriteOutcome::Applied), "").unwrap(),
            (Some(ChangeEffect::Applied), None)
        );
        assert_eq!(
            map_outcome(
                "p/BUILD.bazel",
                i32::from(WriteOutcome::NotApplied),
                "io_error"
            )
            .unwrap(),
            (Some(ChangeEffect::Refused), Some("io_error".to_owned()))
        );
        assert!(matches!(
            map_outcome("p/BUILD.bazel", 0, ""),
            Err(Error::InvalidOutcome {
                path: _path,
                found: _found
            })
        ));
        assert!(matches!(
            map_outcome("p/BUILD.bazel", 99, ""),
            Err(Error::InvalidOutcome {
                path: _path,
                found: _found
            })
        ));
    }

    #[test]
    fn project_carries_errors_and_is_incomplete() {
        let mut manifest = default_manifest();
        manifest.files.clear();
        manifest.ignored_imports.clear();
        manifest.scopes = vec![scope("//...", false)];
        manifest.errors = vec![proto::GenerationError {
            language: "go".to_owned(),
            package: Some("pkg".to_owned()),
            message: "bad".to_owned(),
            ..Default::default()
        }];
        generation_result::validate(&manifest).unwrap();
        let projected = project(&manifest).unwrap();
        assert!(!projected.results_complete);
        assert_eq!(
            projected.errors,
            vec![ProjectedError {
                language: "go".to_owned(),
                package: Some("pkg".to_owned()),
                message: "bad".to_owned(),
                kind: None,
                import: None,
                fix: None,
            }]
        );
    }

    #[test]
    fn a_later_run_drops_the_import_lines_it_no_longer_has() {
        let mut manifest = default_manifest();
        manifest.files.clear();
        manifest.ignored_imports.clear();
        let gone = |import: &str| proto::BuildNotice {
            path: "pkg/BUILD.bazel".into(),
            message: format!("unresolved import {import}"),
            unresolved: Some(UnresolvedImport {
                language: "python".into(),
                package: "pkg".into(),
                import: import.into(),
                modules: Vec::new(),
            }),
            ..proto::BuildNotice::default()
        };
        manifest.dep_notices = vec![gone("mapped"), gone("missing")];
        manifest.lost_deps = vec![proto::BuildNotice {
            path: "pkg/BUILD.bazel".into(),
            message: "lost".into(),
            ..proto::BuildNotice::default()
        }];
        let first = project(&manifest).unwrap();
        assert_eq!(
            first.unresolved,
            ["mapped", "missing"].map(|import| gone(import).unresolved.unwrap())
        );
        manifest.lost_deps.clear();
        manifest.dep_notices = vec![gone("missing")];
        let second = project(&manifest).unwrap();
        assert_eq!(
            text_lines(&first.clone().followed_by(second)),
            ["lost", "unresolved import missing"]
        );
        manifest.dep_notices.clear();
        manifest.scopes = vec![scope("//...", false)];
        let stopped = project(&manifest).unwrap();
        assert_eq!(
            text_lines(&first.clone().followed_by(stopped)),
            text_lines(&first)
        );
    }

    fn unused(
        line: u32,
        directive: &str,
        depends_on_files: bool,
        affects_targets: bool,
    ) -> UnusedDirective {
        UnusedDirective {
            path: "pkg/BUILD.bazel".into(),
            line,
            directive: directive.into(),
            depends_on_files,
            affects_targets,
        }
    }

    #[test]
    fn an_unused_resolve_line_over_dx_targets_fails_the_check() {
        let mut manifest = check_manifest();
        manifest.files.clear();
        manifest.ignored_imports.clear();
        manifest.unused_directives = vec![unused(4, "# gazelle:resolve go gone //x", false, true)];
        let checked = project(&manifest).unwrap();
        assert_eq!(checked.exit_code(0i32), 1i32);
        assert!(!checked.is_clean());
        assert_eq!(checked.notices[0].severity, "warning");
        assert_eq!(
            text_lines(&checked),
            ["pkg/BUILD.bazel:4: `# gazelle:resolve go gone //x` does nothing; delete the line"]
        );

        manifest.mode = i32::from(Mode::Default);
        let applied = project(&manifest).unwrap();
        assert_eq!(applied.exit_code(0i32), 0i32);
        assert!(!applied.is_clean());
    }

    #[test]
    fn a_dx_target_with_sources_dx_cannot_read_fails_the_check() {
        let mut manifest = check_manifest();
        manifest.files.clear();
        manifest.ignored_imports.clear();
        manifest.unchecked_files = vec![UncheckedFile {
            path: "pkg/BUILD.bazel".into(),
            reason: UncheckedReason::UnreadableTarget.into(),
            rule: "go_binary \"a\"".into(),
        }];
        let checked = project(&manifest).unwrap();
        assert_eq!(checked.exit_code(0i32), 1i32);
        assert!(!checked.is_clean());
        assert_eq!(checked.notices[0].code, NoticeCode::UnreadableSources);
        assert_eq!(checked.notices[0].severity, "warning");
        assert_eq!(
            text_lines(&checked),
            [
                "pkg/BUILD.bazel: dx cannot read which sources go_binary \"a\" builds; write them as a list, constant, glob or select"
            ]
        );

        manifest.mode = i32::from(Mode::Default);
        let applied = project(&manifest).unwrap();
        assert_eq!(applied.exit_code(0i32), 0i32);
        assert!(!applied.is_clean());
    }

    #[test]
    fn project_tells_to_delete_only_a_line_that_no_file_can_make_useful() {
        let mut manifest = check_manifest();
        manifest.files.clear();
        manifest.ignored_imports.clear();
        manifest.unused_directives = vec![
            unused(3, "# gazelle:exclude gone", true, true),
            unused(4, "# gazelle:resolve go gone //x", false, false),
        ];
        let projected = project(&manifest).unwrap();
        assert_eq!(projected.exit_code(0i32), 0i32);
        assert!(projected.is_clean());
        let messages = [
            "pkg/BUILD.bazel:3: `# gazelle:exclude gone` does nothing in this checkout",
            "pkg/BUILD.bazel:4: `# gazelle:resolve go gone //x` does nothing; delete the line",
        ];
        assert_eq!(text_lines(&projected), messages);
        assert_eq!(projected.notices.len(), messages.len());
        for (notice, message) in projected.notices.iter().zip(messages) {
            drop(notice_event(notice).unwrap());
            assert_eq!(notice.code, NoticeCode::UnusedDirective);
            assert_eq!(notice.severity, "info");
            assert_eq!(notice.path.as_deref(), Some("pkg/BUILD.bazel"));
            assert_eq!(notice.message, message);
        }
    }

    #[test]
    fn project_turns_ancestor_owned_into_notices() {
        let mut manifest = check_manifest();
        manifest.ignored_imports.clear();
        manifest.ancestor_owned = ["fixtures", "samples"]
            .map(|package| proto::AncestorOwned {
                package: package.into(),
                rule: "//:handwritten".into(),
            })
            .into();
        let projected = project(&manifest).unwrap();
        assert_eq!(projected.notices.len(), 2);
        let notice = &projected.notices[0];
        drop(notice_event(notice).unwrap());
        assert_eq!(notice.code, NoticeCode::AncestorOwned);
        assert_eq!(notice.severity, "info");
        assert_eq!(notice.path.as_deref(), Some("fixtures"));
        assert_eq!(
            notice.message,
            "No BUILD file created in //fixtures: //:handwritten lists files under it"
        );
        let lines = text_lines(&projected);
        let summaries: Vec<&String> = lines
            .iter()
            .filter(|line| line.starts_with("No BUILD file created"))
            .collect();
        assert_eq!(
            summaries,
            [
                "No BUILD file created in 2 directories: a target in a parent package lists the files"
            ]
        );
    }

    #[test]
    fn project_turns_taken_names_into_notices() {
        let mut manifest = check_manifest();
        manifest.files.clear();
        manifest.ignored_imports.clear();
        let message = "pkg/tool.cc gets no cc_binary \"tool\"";
        manifest.names_taken = vec![proto::NameTaken {
            path: "pkg/tool.cc".into(),
            language: "cc".into(),
            message: message.into(),
        }];
        let projected = project(&manifest).unwrap();
        assert_eq!(text_lines(&projected), [message]);
        let [ref notice] = projected.notices[..] else {
            panic!("want one notice: {:?}", projected.notices);
        };
        drop(notice_event(notice).unwrap());
        assert_eq!(notice.code, NoticeCode::NameTaken);
        assert_eq!(notice.severity, "info");
        assert_eq!(notice.path.as_deref(), Some("pkg/tool.cc"));
        assert_eq!(notice.language.as_deref(), Some("cc"));
        assert_eq!(notice.message, message);
    }

    #[test]
    fn project_turns_build_notices_into_notices() {
        let mut manifest = check_manifest();
        manifest.files.clear();
        manifest.ignored_imports.clear();
        let broken = "python_binary \"tool\" in pkg/BUILD.bazel is broken";
        let lost = "python_binary \"old\" is deleted from pkg/BUILD.bazel";
        let unneeded = "python_library \"lib\" in pkg/BUILD.bazel does not need \":old\"";
        let skipped = "pkg/helper.dart is in no target";
        let item = |message: &str| proto::BuildNotice {
            path: "pkg/BUILD.bazel".into(),
            message: message.into(),
            ..proto::BuildNotice::default()
        };
        let directive = "# gazelle:dx_ignore_import python gone";
        let unplaced = proto::BuildNotice {
            fix: Some(Fix {
                file: "pkg/BUILD.bazel".into(),
                directive: directive.into(),
            }),
            ..item("unresolved import \"gone\"")
        };
        manifest.missing_mains = vec![item(broken)];
        manifest.lost_deps = vec![item(lost)];
        manifest.dep_notices = vec![item(unneeded), unplaced.clone()];
        manifest.skipped_files = vec![item(skipped)];
        let projected = project(&manifest).unwrap();
        assert_eq!(
            text_lines(&projected),
            [broken, lost, unneeded, &*unplaced.message, skipped]
        );
        let found: Vec<_> = projected
            .notices
            .iter()
            .map(|notice| {
                let event = notice_event(notice).unwrap();
                let fix = event.get("fix").cloned();
                (notice.code, notice.path.as_deref(), &*notice.message, fix)
            })
            .collect();
        let path = Some("pkg/BUILD.bazel");
        let fix = serde_json::json!({"path": "pkg/BUILD.bazel", "directive": directive});
        assert_eq!(
            found,
            [
                (NoticeCode::MissingMain, path, broken, None),
                (NoticeCode::LostDeps, path, lost, None),
                (NoticeCode::DepNotice, path, unneeded, None),
                (NoticeCode::DepNotice, path, &*unplaced.message, Some(fix)),
                (NoticeCode::SkippedFile, path, skipped, None)
            ]
        );
    }

    #[test]
    fn project_turns_unchecked_files_into_notices() {
        let mut manifest = check_manifest();
        manifest.files.clear();
        manifest.ignored_imports.clear();
        manifest.unchecked_files = [
            ("pkg/a.go", UncheckedReason::Unreadable, "app \"a\""),
            ("pkg/b.go", UncheckedReason::ThirdParty, "go_library \"b\""),
            (
                "pkg/d.json",
                UncheckedReason::ForeignSchema,
                "//schemas:d.json",
            ),
            ("pkg/c.go", UncheckedReason::ThirdParty, "go_library \"b\""),
        ]
        .map(|(path, reason, rule)| UncheckedFile {
            path: path.into(),
            reason: reason.into(),
            rule: rule.into(),
        })
        .to_vec();
        let projected = project(&manifest).unwrap();
        assert_eq!(projected.exit_code(0i32), 0i32);
        assert!(projected.is_clean());
        let unreadable = "pkg/a.go: dx cannot read which sources app \"a\" builds. Write them as a list, constant, glob or select; if it is a macro, call its rule directly";
        let foreign = "pkg/d.json names the schema //schemas:d.json, but dx cannot list that schema in its package; dx does not check the file. Run dx generate on the package of the schema too. If Git, Bazel or dx ignores the schema, list the file in a target with that label in schemas";
        assert_eq!(
            text_lines(&projected),
            [
                unreadable,
                foreign,
                "Not checked: 2 files in rules of other projects. To check a file, list it in a target loaded from rules_dx; --output json names the files"
            ]
        );
        let found: Vec<_> = projected
            .notices
            .iter()
            .map(|notice| {
                drop(notice_event(notice).unwrap());
                (
                    notice.code,
                    notice.path.as_deref().unwrap(),
                    &*notice.message,
                )
            })
            .collect();
        let third = NoticeCode::ThirdPartyFile;
        assert_eq!(
            found,
            [
                (NoticeCode::UnreadableSources, "pkg/a.go", unreadable),
                (
                    third,
                    "pkg/b.go",
                    "pkg/b.go is in go_library \"b\", a rule of another project; dx does not check it. To check it, list it in a target loaded from rules_dx"
                ),
                (NoticeCode::ForeignSchema, "pkg/d.json", foreign),
                (
                    third,
                    "pkg/c.go",
                    "pkg/c.go is in go_library \"b\", a rule of another project; dx does not check it. To check it, list it in a target loaded from rules_dx"
                ),
            ]
        );
    }

    #[test]
    fn projection_assumes_a_validated_manifest() {
        let mut empty_scopes = check_manifest();
        empty_scopes.scopes.clear();
        drop(project(&empty_scopes).unwrap());

        let mut duplicate = default_manifest();
        duplicate.files.push(duplicate.files[0].clone());
        assert_eq!(project(&duplicate).expect("projected").files.len(), 3);

        let mut check_outcome = check_manifest();
        check_outcome.files[0].outcome = i32::from(WriteOutcome::Applied);
        drop(project(&check_outcome).unwrap());

        for manifest in [empty_scopes, duplicate, check_outcome] {
            drop(
                generation_result::validate(&manifest)
                    .expect_err("the boundary rejects what projection trusts"),
            );
        }
    }

    #[test]
    fn projection_rejects_what_it_reads() {
        let mut bad_digest = check_manifest();
        if let Some(file_result::Change::Modification(ref mut modification)) =
            bad_digest.files[0].change
        {
            modification.original_digest = vec![0u8; 3];
        }
        assert!(matches!(
            project(&bad_digest),
            Err(Error::BadDigestLen {
                path: _path,
                found: _found
            })
        ));

        let mut inverted = check_manifest();
        if let Some(file_result::Change::Modification(ref mut modification)) =
            inverted.files[0].change
        {
            modification.edits[0].start_byte = 2;
            modification.edits[0].end_byte = 1;
        }
        assert!(matches!(
            project(&inverted),
            Err(Error::InvertedEdit {
                path: _path,
                index: _index
            })
        ));

        let mut no_change = check_manifest();
        no_change.files[0].change = None;
        assert!(matches!(
            project(&no_change),
            Err(Error::MissingChange { path: _path })
        ));

        let mut bad_outcome = default_manifest();
        bad_outcome.files[1].outcome = 99i32;
        assert!(matches!(
            project(&bad_outcome),
            Err(Error::InvalidOutcome {
                path: _path,
                found: _found
            })
        ));
    }

    fn scope(value: &str, complete: bool) -> Scope {
        Scope {
            value: value.to_owned(),
            results_complete: Some(complete),
        }
    }
}
