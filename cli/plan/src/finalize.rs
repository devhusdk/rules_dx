use dx_error::stdio::counted;
use dx_process_core::capture::git_ignores_none;
use generation_result::proto::{
    AncestorOwned, BuildNotice, Edit, FileResult, Fix, GenerationError, GenerationManifest,
    IgnoredImport, Mode, Modification, NameTaken, Scope, UncheckedFile, UncheckedReason,
    UnresolvedImport, UnusedDirective, WriteOutcome, file_result,
};
use serde::Deserialize;
use serde::de::Error;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

pub(crate) const FAILURE_MISSING_FILE: &str = "missing_file";

pub(crate) const FAILURE_UNREADABLE_FILE: &str = "unreadable_file";

pub(crate) const FAILURE_WRITE_MISMATCH: &str = "write_mismatch";

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FinalizeError {
    #[error("check run cannot be finalized: gazelle did not complete successfully")]
    IncompleteCheck,
    #[error("invalid generation manifest: {0}")]
    Invalid(#[from] generation_result::Error),
    #[error("malformed intended manifest: {0}")]
    Malformed(String),
}

#[derive(Debug)]
pub struct FinalizeInput<'a> {
    pub bazel_code: i32,
    pub check: bool,
    pub intended_json: &'a [u8],
    pub patch_written: bool,
    pub workspace: &'a Path,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct Finalized {
    pub gazelle: GazelleStatus,
    pub manifest: GenerationManifest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GazelleStatus {
    Completed,
    Failed(i32),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedAncestorOwned {
    package: String,
    rule: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedEdit {
    end_byte: u64,
    #[serde(deserialize_with = "de_b64")]
    replacement: Vec<u8>,
    start_byte: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedError {
    #[serde(default)]
    fix: Option<IntendedFix>,
    #[serde(default)]
    import: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    language: String,
    message: String,
    #[serde(default)]
    modules: Vec<String>,
    #[serde(default)]
    package: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedFile {
    #[serde(default, deserialize_with = "de_opt_b64")]
    create_content: Option<Vec<u8>>,
    #[serde(default)]
    edits: Vec<IntendedEdit>,
    #[serde(default, deserialize_with = "de_opt_b64")]
    original_content: Option<Vec<u8>>,
    path: String,
    #[serde(default)]
    scope_index: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedFix {
    directive: String,
    file: String,
}

impl From<IntendedFix> for Fix {
    #[inline]
    fn from(fix: IntendedFix) -> Self {
        Self {
            file: fix.file,
            directive: fix.directive,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedIgnored {
    #[serde(rename = "import")]
    import: String,
    language: String,
    path: String,
    #[serde(default)]
    scope_index: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedPayload {
    #[serde(default)]
    ancestor_owned: Vec<IntendedAncestorOwned>,
    #[serde(default)]
    errors: Vec<IntendedError>,
    #[serde(default)]
    files: Vec<IntendedFile>,
    #[serde(default)]
    ignored_imports: Vec<IntendedIgnored>,
    #[serde(default)]
    lost_deps: Vec<IntendedBuildNotice>,
    #[serde(default)]
    dep_notices: Vec<IntendedBuildNotice>,
    #[serde(default)]
    skipped_files: Vec<IntendedBuildNotice>,
    #[serde(default)]
    missing_mains: Vec<IntendedBuildNotice>,
    mode: String,
    #[serde(default)]
    names_taken: Vec<IntendedNameTaken>,
    result: IntendedResult,
    #[serde(default)]
    scopes: Vec<IntendedScope>,
    #[serde(default)]
    unchecked_files: Vec<IntendedUncheckedFile>,
    #[serde(default)]
    unused_directives: Vec<IntendedUnusedDirective>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedBuildNotice {
    #[serde(default)]
    fix: Option<IntendedFix>,
    message: String,
    path: String,
    #[serde(default)]
    unresolved: Option<IntendedUnresolved>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedUnresolved {
    #[serde(rename = "import")]
    import: String,
    language: String,
    #[serde(default)]
    modules: Vec<String>,
    package: String,
}

impl From<IntendedUnresolved> for UnresolvedImport {
    #[inline]
    fn from(item: IntendedUnresolved) -> Self {
        Self {
            language: item.language,
            package: item.package,
            import: item.import,
            modules: item.modules,
        }
    }
}

impl From<IntendedBuildNotice> for BuildNotice {
    #[inline]
    fn from(item: IntendedBuildNotice) -> Self {
        Self {
            path: item.path,
            message: item.message,
            fix: item.fix.map(Into::into),
            unresolved: item.unresolved.map(Into::into),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedNameTaken {
    language: String,
    message: String,
    path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum IntendedResult {
    Clean,
    DiffFound,
    Failed,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedScope {
    #[serde(default)]
    results_complete: bool,
    value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedUncheckedFile {
    path: String,
    reason: IntendedUncheckedReason,
    rule: String,
}

impl From<IntendedUncheckedFile> for UncheckedFile {
    #[inline]
    fn from(item: IntendedUncheckedFile) -> Self {
        Self {
            path: item.path,
            reason: match item.reason {
                IntendedUncheckedReason::ForeignSchema => UncheckedReason::ForeignSchema,
                IntendedUncheckedReason::ThirdParty => UncheckedReason::ThirdParty,
                IntendedUncheckedReason::Unreadable => UncheckedReason::Unreadable,
                IntendedUncheckedReason::UnreadableTarget => UncheckedReason::UnreadableTarget,
            }
            .into(),
            rule: item.rule,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum IntendedUncheckedReason {
    ForeignSchema,
    ThirdParty,
    Unreadable,
    UnreadableTarget,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntendedUnusedDirective {
    #[serde(default)]
    affects_targets: bool,
    #[serde(default)]
    depends_on_path: Option<String>,
    directive: String,
    line: u32,
    path: String,
}

impl IntendedUnusedDirective {
    fn git_ignores_its_files(&self, workspace: &Path) -> bool {
        self.depends_on_path.as_deref().is_some_and(|path| {
            let path = Path::new(path);
            !git_ignores_none(workspace, &[path, &path.join("dx_any_file")])
        })
    }
}

fn check_joinable(path: &str) -> Result<(), FinalizeError> {
    match dx_path::reject_reason(path) {
        Some(reason) => Err(FinalizeError::Malformed(format!(
            "unsafe path {path:?}: {reason}"
        ))),
        None => Ok(()),
    }
}

fn de_b64<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let text = String::deserialize(deserializer)?;
    decode_b64(&text).map_err(|()| Error::custom("invalid base64"))
}

fn de_opt_b64<'de, D>(deserializer: D) -> Result<Option<Vec<u8>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt = Option::<String>::deserialize(deserializer)?;
    opt.map(|text| decode_b64(&text).map_err(|()| Error::custom("invalid base64")))
        .transpose()
}

fn decode_b64(value: &str) -> Result<Vec<u8>, ()> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    if value.is_empty() {
        return Ok(Vec::new());
    }
    STANDARD.decode(value).map_err(drop)
}

fn default_outcome(workspace: &Path, path: &str, intended: &[u8]) -> (i32, String) {
    match fs::read(workspace.join(path)) {
        Ok(actual) if actual == intended => (i32::from(WriteOutcome::Applied), String::new()),
        Ok(_) => (
            i32::from(WriteOutcome::NotApplied),
            FAILURE_WRITE_MISMATCH.to_owned(),
        ),
        Err(err) if err.kind() == ErrorKind::NotFound => (
            i32::from(WriteOutcome::NotApplied),
            FAILURE_MISSING_FILE.to_owned(),
        ),
        Err(_) => (
            i32::from(WriteOutcome::NotApplied),
            FAILURE_UNREADABLE_FILE.to_owned(),
        ),
    }
}

#[inline]
pub fn finalize(input: &FinalizeInput<'_>) -> Result<Finalized, FinalizeError> {
    let payload: IntendedPayload = serde_json::from_slice(input.intended_json)
        .map_err(|err| FinalizeError::Malformed(format!("invalid intended JSON: {err}")))?;
    let want_mode = if input.check { "check" } else { "default" };
    if payload.mode != want_mode {
        return Err(FinalizeError::Malformed(format!(
            "mode mismatch: payload says {:?}, wrapper ran {want_mode:?}",
            payload.mode,
        )));
    }
    match (payload.result, payload.files.is_empty()) {
        (IntendedResult::Failed, _) if payload.errors.is_empty() => {
            return Err(FinalizeError::Malformed(
                "result failed lists no errors".to_owned(),
            ));
        }
        (IntendedResult::Failed, false) => {
            return Err(FinalizeError::Malformed(format!(
                "result failed lists {}",
                counted(payload.files.len(), "file", "files"),
            )));
        }
        (IntendedResult::Clean | IntendedResult::DiffFound, _) if !payload.errors.is_empty() => {
            return Err(FinalizeError::Malformed(format!(
                "result {:?} lists {}",
                payload.result,
                counted(payload.errors.len(), "error", "errors"),
            )));
        }
        (IntendedResult::DiffFound, true) => {
            return Err(FinalizeError::Malformed(
                "result diff_found lists no files".to_owned(),
            ));
        }
        (IntendedResult::Clean, false) => {
            return Err(FinalizeError::Malformed(format!(
                "result clean lists {}",
                counted(payload.files.len(), "file", "files"),
            )));
        }
        _ => {}
    }
    if !payload.errors.is_empty() && input.bazel_code == 0i32 {
        return Err(FinalizeError::Malformed(
            "generation errors reported but gazelle exited successfully".to_owned(),
        ));
    }
    let witnessed_complete = payload.scopes.iter().all(|scope| scope.results_complete);
    let gazelle = gazelle_status(input, payload.result, witnessed_complete);
    if input.check
        && payload.errors.is_empty()
        && !witnessed_complete
        && gazelle != GazelleStatus::Completed
    {
        return Err(FinalizeError::IncompleteCheck);
    }
    for file in &payload.files {
        check_joinable(&file.path)?;
    }
    for ignored in &payload.ignored_imports {
        check_joinable(&ignored.path)?;
    }

    let scopes = payload
        .scopes
        .into_iter()
        .map(|scope| Scope {
            value: scope.value,
            results_complete: Some(if input.check {
                scope.results_complete
            } else {
                gazelle == GazelleStatus::Completed && scope.results_complete
            }),
        })
        .collect();

    let mut files = Vec::with_capacity(payload.files.len());
    for file in &payload.files {
        let change = match (file.create_content.as_ref(), file.original_content.as_ref()) {
            (Some(_), Some(_)) => {
                return Err(FinalizeError::Malformed(format!(
                    "contradictory file {:?}: both create and modify content",
                    file.path,
                )));
            }
            (Some(content), None) => file_result::Change::CreateContent(content.clone()),
            (None, original) => {
                let content = original.cloned().unwrap_or_default();
                let edits = file
                    .edits
                    .iter()
                    .map(|edit| Edit {
                        start_byte: edit.start_byte,
                        end_byte: edit.end_byte,
                        replacement: edit.replacement.clone(),
                    })
                    .collect();
                file_result::Change::Modification(Modification {
                    original_digest: dx_digest::blake3(&content).to_vec(),
                    original_content: content,
                    edits,
                })
            }
        };
        let probe = FileResult {
            path: file.path.clone(),
            scope_index: file.scope_index,
            change: Some(change),
            outcome: i32::from(WriteOutcome::Unspecified),
            failure_code: String::new(),
        };
        let intended = generation_result::candidate(&probe).map_err(|err| {
            FinalizeError::Malformed(format!("file {:?} change does not apply: {err}", file.path))
        })?;
        let (outcome, failure_code) = if input.check {
            (i32::from(WriteOutcome::Unspecified), String::new())
        } else {
            default_outcome(input.workspace, &file.path, &intended)
        };
        files.push(FileResult {
            outcome,
            failure_code,
            ..probe
        });
    }

    let ignored_imports = payload
        .ignored_imports
        .into_iter()
        .map(|ignored| IgnoredImport {
            path: ignored.path,
            language: ignored.language,
            import: ignored.import,
            scope_index: ignored.scope_index,
        })
        .collect();

    let ancestor_owned = payload
        .ancestor_owned
        .into_iter()
        .map(|item| AncestorOwned {
            package: item.package,
            rule: item.rule,
        })
        .collect();

    let names_taken = payload
        .names_taken
        .into_iter()
        .map(|item| NameTaken {
            path: item.path,
            language: item.language,
            message: item.message,
        })
        .collect();

    let missing_mains = payload.missing_mains.into_iter().map(Into::into).collect();
    let lost_deps = payload.lost_deps.into_iter().map(Into::into).collect();
    let dep_notices = payload.dep_notices.into_iter().map(Into::into).collect();
    let skipped_files = payload.skipped_files.into_iter().map(Into::into).collect();
    let unchecked_files = payload
        .unchecked_files
        .into_iter()
        .map(Into::into)
        .collect();

    let unused_directives = payload
        .unused_directives
        .into_iter()
        .filter(|item| !item.git_ignores_its_files(input.workspace))
        .map(|item| UnusedDirective {
            path: item.path,
            line: item.line,
            directive: item.directive,
            depends_on_files: item.depends_on_path.is_some(),
            affects_targets: item.affects_targets,
        })
        .collect();

    let mut errors: Vec<GenerationError> = payload
        .errors
        .into_iter()
        .map(|error| GenerationError {
            language: error.language,
            package: error.package,
            message: error.message,
            kind: error.kind,
            import: error.import,
            fix: error.fix.map(Into::into),
            modules: error.modules,
        })
        .collect();
    errors.sort_by(|left, right| {
        (&left.language, &left.package, &left.message).cmp(&(
            &right.language,
            &right.package,
            &right.message,
        ))
    });
    errors.dedup_by(|later, earlier| {
        (&earlier.language, &earlier.package, &earlier.message)
            == (&later.language, &later.package, &later.message)
    });

    let manifest = GenerationManifest {
        mode: if input.check {
            i32::from(Mode::Check)
        } else {
            i32::from(Mode::Default)
        },
        scopes,
        files,
        ignored_imports,
        errors,
        ancestor_owned,
        names_taken,
        missing_mains,
        lost_deps,
        dep_notices,
        skipped_files,
        unused_directives,
        unchecked_files,
    };
    generation_result::validate(&manifest).map_err(FinalizeError::Invalid)?;
    Ok(Finalized { gazelle, manifest })
}

fn gazelle_status(
    input: &FinalizeInput<'_>,
    result: IntendedResult,
    witnessed_complete: bool,
) -> GazelleStatus {
    let explained_diff = input.check
        && input.bazel_code == 1i32
        && input.patch_written
        && result == IntendedResult::DiffFound
        && witnessed_complete;
    if input.bazel_code == 0i32 || explained_diff {
        GazelleStatus::Completed
    } else {
        GazelleStatus::Failed(input.bazel_code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::error::Error;

    #[test]
    fn base64_vectors() {
        assert_eq!(decode_b64("").unwrap(), b"");
        assert_eq!(decode_b64("Zg==").unwrap(), b"f");
        assert_eq!(decode_b64("Z28=").unwrap(), b"go");
        assert_eq!(decode_b64("Zm9v").unwrap(), b"foo");
        assert_eq!(decode_b64("Zm9vYmFy").unwrap(), b"foobar");
        assert_eq!(decode_b64("+/8=").unwrap(), vec![0xFB, 0xFF]);
        assert_eq!(decode_b64("YWJjCg==").unwrap(), b"abc\n");
        for bad in [
            "Zg=", "Z", "Zm9!", "Zm9v\n", " Zm9v", "====", "Zm9v====", "Zg==Ym8=", "Zm==Ym8=",
            "Zm=8", "=m9v", "Z=9v",
        ] {
            assert_eq!(decode_b64(bad), Err(()), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn a_check_run_reports_files_without_reading_or_writing_them() {
        let dir = dx_test_scratch::tempdir("dx-finalize-test-");
        let run = |results_complete, bazel_code| {
            finalize(&FinalizeInput {
                intended_json: &payload("check", results_complete),
                workspace: dir.path(),
                check: true,
                bazel_code,
                patch_written: false,
            })
        };
        for bazel_code in [0i32, 2i32] {
            let manifest = run(true, bazel_code).unwrap().manifest;
            assert_eq!(manifest.mode, i32::from(Mode::Check), "{bazel_code}");
            assert_eq!(manifest.scopes[0].results_complete, Some(true));
            let file = manifest.files.first().expect("witness file");
            assert_eq!(file.outcome, i32::from(WriteOutcome::Unspecified));
            assert_eq!(file.failure_code, "");
            assert_eq!(manifest.ignored_imports.len(), 1);
        }
        let incomplete = run(false, 0).unwrap_err();
        assert!(
            matches!(incomplete, FinalizeError::Invalid(_)),
            "{incomplete}"
        );
    }

    #[test]
    fn a_writing_run_keeps_an_incomplete_scope_incomplete() {
        let dir = workspace_with(b"xyz\n");
        let manifest = finalize(&FinalizeInput {
            intended_json: &payload("default", false),
            workspace: dir.path(),
            check: false,
            bazel_code: 0,
            patch_written: false,
        })
        .unwrap()
        .manifest;
        assert_eq!(manifest.scopes[0].results_complete, Some(false));
    }

    #[test]
    fn crate_validation_still_guards_structural_rules() {
        let json = concat!(
            r#"{"mode":"default","result":"diff_found","#,
            r#""scopes":[{"value":"//...","results_complete":true}],"#,
            r#""files":[{"path":"a","scope_index":7,"create_content":"eA=="}],"#,
            r#""ignored_imports":[]}"#,
        );
        let dir = dx_test_scratch::tempdir("dx-finalize-test-");
        let err = finalize(&FinalizeInput {
            intended_json: json.as_bytes(),
            workspace: dir.path(),
            check: false,
            bazel_code: 0,
            patch_written: false,
        })
        .unwrap_err();
        assert!(matches!(err, FinalizeError::Invalid(_)), "{err}");
        assert!(format!("{err}").contains("invalid generation manifest"));
        assert!(Error::source(&err).is_some());
    }

    #[test]
    fn create_file_finalizes() {
        let json = concat!(
            r#"{"mode":"default","result":"diff_found","#,
            r#""scopes":[{"value":"//...","results_complete":true}],"#,
            r#""files":[{"path":"new/BUILD.bazel","scope_index":0,"#,
            r#""create_content":"eAo="}],"ignored_imports":[]}"#,
        );
        let dir = workspace_with(b"");
        fs::create_dir_all(dir.path().join("new")).unwrap();
        fs::write(dir.path().join("new/BUILD.bazel"), b"x\n").unwrap();
        let manifest = finalize(&FinalizeInput {
            intended_json: json.as_bytes(),
            workspace: dir.path(),
            check: false,
            bazel_code: 0,
            patch_written: false,
        })
        .unwrap()
        .manifest;
        let file = manifest.files.first().unwrap();
        assert!(matches!(
            file.change,
            Some(file_result::Change::CreateContent(_))
        ));
        assert_eq!(file.outcome, i32::from(WriteOutcome::Applied));
    }

    #[test]
    fn default_mode_applied_when_workspace_matches() {
        let dir = workspace_with(b"xyz\n");
        let manifest = finalize(&FinalizeInput {
            intended_json: &payload("default", true),
            workspace: dir.path(),
            check: false,
            bazel_code: 0,
            patch_written: false,
        })
        .unwrap()
        .manifest;
        assert_eq!(manifest.mode, i32::from(Mode::Default));
        let file = manifest.files.first().unwrap();
        assert_eq!(file.outcome, i32::from(WriteOutcome::Applied));
        assert_eq!(file.failure_code, "");
        assert_eq!(generation_result::candidate(file).unwrap(), b"xyz\n");
        assert!(matches!(
            file.change,
            Some(file_result::Change::Modification(_))
        ));
        let &Some(file_result::Change::Modification(ref modification)) = &file.change else {
            panic!("expected modification change"); // LCOV_EXCL_LINE - reason: unreachable arm, issue: 1055
        };
        assert_eq!(modification.original_content, b"abc\n");
        assert_eq!(
            modification.original_digest,
            dx_digest::blake3(b"abc\n").to_vec()
        );
        assert_eq!(manifest.scopes[0].results_complete, Some(true));
        assert_eq!(manifest.ignored_imports.len(), 1);
    }

    #[test]
    fn default_mode_mismatch_missing_and_unreadable_degrade() {
        let dir = workspace_with(b"stale\n");
        let run = |workspace: &Path| {
            finalize(&FinalizeInput {
                intended_json: &payload("default", true),
                workspace,
                check: false,
                bazel_code: 0,
                patch_written: false,
            })
            .unwrap()
            .manifest
            .files
            .pop()
            .unwrap()
        };
        let mismatched = run(dir.path());
        assert_eq!(mismatched.outcome, i32::from(WriteOutcome::NotApplied));
        assert_eq!(mismatched.failure_code, FAILURE_WRITE_MISMATCH);

        let missing_dir = dx_test_scratch::tempdir("dx-finalize-test-");
        let missing = run(missing_dir.path());
        assert_eq!(missing.outcome, i32::from(WriteOutcome::NotApplied));
        assert_eq!(missing.failure_code, FAILURE_MISSING_FILE);

        fs::create_dir_all(dir.path().join("rust/tests/fixtures/hello/BUILD.bazel.dir")).unwrap();
        fs::rename(
            dir.path().join("rust/tests/fixtures/hello/BUILD.bazel"),
            dir.path()
                .join("rust/tests/fixtures/hello/BUILD.bazel.dir/BUILD.bazel"),
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("rust/tests/fixtures/hello/BUILD.bazel")).unwrap();
        let unreadable = run(dir.path());
        assert_eq!(unreadable.outcome, i32::from(WriteOutcome::NotApplied));
        assert_eq!(unreadable.failure_code, FAILURE_UNREADABLE_FILE);
    }

    #[test]
    fn errors_sharing_a_key_keep_the_first() {
        let json = concat!(
            r#"{"mode":"default","result":"failed","scopes":[{"value":"//...","results_complete":false}],"files":[],"errors":["#,
            r#"{"language":"go","package":"p","message":"bad","import":"a"},"#,
            r#"{"language":"go","package":"p","message":"bad","import":"b"},"#,
            r#"{"language":"go","package":"p","message":"bad","import":"a"}]}"#
        );
        let manifest = run_failed(json.as_bytes(), false, 1).unwrap().manifest;
        assert_eq!(manifest.errors.len(), 1);
        assert_eq!(manifest.errors[0].import.as_deref(), Some("a"));
    }

    #[test]
    fn errors_with_exit_zero_rejected() {
        assert!(matches!(
            run_failed(&failed_payload("default", false, true), false, 0),
            Err(FinalizeError::Malformed(_))
        ));
    }

    fn failed_payload(mode: &str, files: bool, errors: bool) -> Vec<u8> {
        let files_json = if files {
            r#"[{"path":"a/BUILD.bazel","create_content":"YQ=="}]"#
        } else {
            "[]"
        };
        let errors_json = if errors {
            r#"[{"language":"go","package":"pkg","message":"bad"},{"language":"cc","message":"boom"},{"language":"cc","message":"boom"}]"#
        } else {
            "[]"
        };
        format!(
            r#"{{"mode":"{mode}","result":"failed","scopes":[{{"value":"//...","results_complete":false}}],"files":{files_json},"errors":{errors_json}}}"#
        )
        .into_bytes()
    }

    #[test]
    fn failed_payload_finalizes_with_errors() {
        for check in [true, false] {
            let mode = if check { "check" } else { "default" };
            let finalized = run_failed(&failed_payload(mode, false, true), check, 1).unwrap();
            assert_eq!(finalized.gazelle, GazelleStatus::Failed(1), "{mode}");
            let manifest = finalized.manifest;
            assert_eq!(manifest.files, Vec::<FileResult>::new(), "{mode}");
            assert_eq!(manifest.scopes[0].results_complete, Some(false), "{mode}");
            let got: Vec<_> = manifest
                .errors
                .iter()
                .map(|error| {
                    (
                        error.language.as_str(),
                        error.package.as_deref(),
                        error.message.as_str(),
                    )
                })
                .collect();
            assert_eq!(got, vec![("cc", None, "boom"), ("go", Some("pkg"), "bad")]);
        }
    }

    #[test]
    fn failed_requires_errors_and_no_files() {
        for json in [
            failed_payload("default", false, false),
            failed_payload("default", true, true),
        ] {
            assert!(matches!(
                run_failed(&json, false, 1),
                Err(FinalizeError::Malformed(_))
            ));
        }
        let clean_with_errors = String::from_utf8(failed_payload("default", false, true))
            .unwrap()
            .replace(r#""result":"failed""#, r#""result":"clean""#);
        assert!(matches!(
            run_failed(clean_with_errors.as_bytes(), false, 1),
            Err(FinalizeError::Malformed(_))
        ));
    }

    #[test]
    fn gazelle_status_explains_only_a_witnessed_check_diff() {
        use super::GazelleStatus::{Completed, Failed};
        let dir = workspace_with(b"");
        fs::create_dir_all(dir.path().join("a")).unwrap();
        fs::write(dir.path().join("a/BUILD.bazel"), b"x\n").unwrap();
        let status = |mode: &str, result: &str, code: i32, patch: bool| {
            let files = result == "diff_found";
            finalize(&FinalizeInput {
                intended_json: &witness(mode, result, files),
                workspace: dir.path(),
                check: mode == "check",
                bazel_code: code,
                patch_written: patch,
            })
            .unwrap()
            .gazelle
        };
        for (mode, result, code, patch, want) in [
            ("check", "diff_found", 1i32, true, Completed),
            ("check", "diff_found", 1i32, false, Failed(1)),
            ("check", "clean", 1i32, true, Failed(1)),
            ("check", "diff_found", 2i32, true, Failed(2)),
            ("check", "diff_found", 2i32, false, Failed(2)),
            ("default", "diff_found", 1i32, true, Failed(1)),
            ("default", "diff_found", 1i32, false, Failed(1)),
            ("check", "clean", 0i32, false, Completed),
            ("check", "diff_found", 0i32, true, Completed),
            ("default", "clean", 0i32, false, Completed),
            ("default", "diff_found", 0i32, false, Completed),
        ] {
            assert_eq!(
                status(mode, result, code, patch),
                want,
                "{mode} {result} exit {code} patch {patch}"
            );
        }
        let incomplete = finalize(&FinalizeInput {
            intended_json: &payload("check", false),
            workspace: dir.path(),
            check: true,
            bazel_code: 1,
            patch_written: true,
        })
        .unwrap_err();
        assert_eq!(incomplete, FinalizeError::IncompleteCheck);
    }

    #[test]
    fn go_emitted_failed_golden_finalizes() {
        let json = include_str!("../../../gazelle/common/testdata/intended_manifest_failed.json");
        for check in [true, false] {
            let mode = if check { "check" } else { "default" };
            let rewritten = json
                .replace(r#""mode": "check""#, &format!(r#""mode": "{mode}""#))
                .replace(r#""mode":"check""#, &format!(r#""mode":"{mode}""#));
            let finalized = run_failed(rewritten.as_bytes(), check, 1)
                .unwrap_or_else(|err| panic!("Go-emitted failure does not finalize: {err}"));
            assert_eq!(finalized.gazelle, GazelleStatus::Failed(1), "{mode}");
            assert_ne!(
                finalized.manifest.errors,
                Vec::<GenerationError>::new(),
                "{mode}"
            );
        }
    }

    #[test]
    fn go_emitted_golden_finalizes() {
        let json = include_str!("../../../gazelle/common/testdata/intended_manifest.json");
        let dir = dx_test_scratch::tempdir("dx-finalize-test-");
        dx_test_git::init_main(dir.path(), dir.path());
        let finalized = finalize(&FinalizeInput {
            intended_json: json.as_bytes(),
            workspace: dir.path(),
            check: true,
            bazel_code: 1,
            patch_written: true,
        })
        .unwrap_or_else(|err| panic!("Go-emitted manifest does not finalize: {err}"));
        assert_eq!(finalized.gazelle, GazelleStatus::Completed);
        let manifest = finalized.manifest;
        assert_eq!(manifest.mode, i32::from(Mode::Check));
        assert_eq!(manifest.scopes.len(), 2);
        assert!(
            manifest
                .scopes
                .iter()
                .all(|scope| scope.results_complete == Some(true))
        );
        let created = manifest
            .files
            .iter()
            .filter(|file| matches!(file.change, Some(file_result::Change::CreateContent(_))))
            .count();
        assert_eq!(created, 1);
        let modified: Vec<_> = manifest
            .files
            .iter()
            .filter_map(|file| match file.change {
                Some(file_result::Change::Modification(ref modification)) => {
                    Some((file, modification))
                }
                _ => None,
            })
            .collect();
        assert_eq!(modified.len(), 1);
        let (file, modification) = modified[0];
        assert!(
            modification
                .edits
                .iter()
                .any(|edit| edit.replacement.is_empty())
        );
        let applied = generation_result::candidate(file).unwrap();
        assert_ne!(applied, Vec::<u8>::new());
        assert_ne!(applied, modification.original_content);
        assert!(manifest.files.iter().any(|entry| entry.scope_index > 0u32));
        let first = manifest.ignored_imports.first().expect("ignored imports");
        assert_ne!(first.import, "");
        assert!(
            manifest
                .ignored_imports
                .iter()
                .any(|ignored| ignored.scope_index > 0u32)
        );
        let unplaced: Vec<_> = manifest
            .dep_notices
            .into_iter()
            .map(|notice| (notice.fix, notice.unresolved))
            .collect();
        assert_eq!(
            unplaced,
            [
                (
                    Some(Fix {
                        file: "a/pkg/BUILD.bazel".to_owned(),
                        directive: "# gazelle:dx_ignore_import dot gone".to_owned(),
                    }),
                    Some(UnresolvedImport {
                        language: "dot".to_owned(),
                        package: "a/pkg".to_owned(),
                        import: "gone".to_owned(),
                        modules: vec!["gone.a".to_owned(), "gone.b".to_owned()],
                    }),
                ),
                (None, None),
            ]
        );
        assert_eq!(
            manifest.unused_directives,
            [UnusedDirective {
                path: "a/pkg/BUILD.bazel".to_owned(),
                line: 3,
                directive: "# gazelle:exclude gone".to_owned(),
                depends_on_files: true,
                affects_targets: false,
            }]
        );
        assert_eq!(
            manifest.unchecked_files,
            [UncheckedFile {
                path: "a/pkg/main.dot".to_owned(),
                reason: UncheckedReason::ThirdParty.into(),
                rule: "dot_binary \"theirs\"".to_owned(),
            }]
        );
    }

    #[test]
    fn a_line_whose_files_git_ignores_is_not_named() {
        let dir = dx_test_scratch::tempdir("dx-finalize-ignored-");
        let root = dir.path().join("repo");
        fs::create_dir_all(&root).unwrap();
        dx_test_git::init_main(dir.path(), dir.path());
        dx_test_git::init_main(&root, dir.path());
        fs::write(
            root.join(".gitignore"),
            ".venv\n/deps/\nbuilt/*\n!built/BUILD.bazel\n",
        )
        .unwrap();
        let named = |path: Option<&str>| {
            let payload = serde_json::json!({
                "mode": "check",
                "result": "clean",
                "scopes": [{"value": "//...", "results_complete": true}],
                "files": [],
                "ignored_imports": [],
                "unused_directives": [{
                    "path": "BUILD.bazel",
                    "line": 1i32,
                    "directive": "# gazelle:any",
                    "depends_on_path": path,
                }],
            });
            finalize(&FinalizeInput {
                intended_json: payload.to_string().as_bytes(),
                workspace: &root,
                check: true,
                bazel_code: 0,
                patch_written: false,
            })
            .unwrap()
            .manifest
            .unused_directives
            .first()
            .map(|item| item.depends_on_files)
        };
        for ignored in [".venv", "app/.venv", "deps", "deps/lib", "built"] {
            assert_eq!(named(Some(ignored)), None, "{ignored}");
        }
        for kept in [".", "gone", "app/deps"] {
            assert_eq!(named(Some(kept)), Some(true), "{kept}");
        }
        assert_eq!(named(None), Some(false));
        fs::write(root.join(".git/HEAD"), "broken").unwrap();
        assert_eq!(named(Some("gone")), None, "Git gives no answer");
    }

    fn payload(mode: &str, results_complete: bool) -> Vec<u8> {
        format!(
            concat!(
                r#"{{"mode":"{mode}","result":"diff_found","#,
                r#""scopes":[{{"value":"//...","results_complete":{complete}}}],"#,
                r#""files":[{{"path":"rust/tests/fixtures/hello/BUILD.bazel","scope_index":0,"#,
                r#""original_content":"YWJjCg==","#,
                r#""edits":[{{"start_byte":0,"end_byte":4,"replacement":"eHl6Cg=="}}]}}],"#,
                r#""ignored_imports":[{{"path":"rust/tests/fixtures/hello/BUILD.bazel","language":"rust","#,
                r#""import":"serde","scope_index":0}}]}}"#
            ),
            mode = mode,
            complete = results_complete,
        )
        .into_bytes()
    }

    #[test]
    fn rejects_garbage_schema_mode_and_shape() {
        let dir = dx_test_scratch::tempdir("dx-finalize-test-");
        let run = |json: &[u8], check: bool, completed: bool| {
            finalize(&FinalizeInput {
                intended_json: json,
                workspace: dir.path(),
                check,
                bazel_code: i32::from(!completed),
                patch_written: false,
            })
            .unwrap_err()
        };
        assert!(matches!(
            run(b"not json", false, true),
            FinalizeError::Malformed(_)
        ));
        assert!(matches!(
            run(br#"{"mode":"default"}"#, false, true),
            FinalizeError::Malformed(_)
        ));
        let bad_schema = br#"{"schema_major":1,"mode":"default","result":"clean"}"#;
        assert!(matches!(
            run(bad_schema, false, true),
            FinalizeError::Malformed(_)
        ));
        assert!(matches!(
            run(&payload("check", true), false, true),
            FinalizeError::Malformed(_)
        ));
        assert!(matches!(
            run(&payload("default", true), true, true),
            FinalizeError::Malformed(_)
        ));
        assert!(matches!(
            run(b"not json", true, false),
            FinalizeError::Malformed(_)
        ));
        assert!(matches!(
            run(&payload("default", true), true, false),
            FinalizeError::Malformed(_)
        ));
        assert!(matches!(
            run(&payload("check", false), true, false),
            FinalizeError::IncompleteCheck
        ));
        assert!(matches!(
            run(
                br#"{"mode":"default","result":"clean","bogus":[]}"#,
                false,
                true
            ),
            FinalizeError::Malformed(_)
        ));
        let both = concat!(
            r#"{"mode":"default","result":"diff_found","scopes":[],"#,
            r#""files":[{"path":"a","create_content":"eA==","original_content":"eQ=="}],"#,
            r#""ignored_imports":[]}"#,
        );
        let both_err = run(both.as_bytes(), false, true);
        assert!(matches!(both_err, FinalizeError::Malformed(_)));
        assert!(
            format!("{both_err}").contains("contradictory file"),
            "unexpected message: {both_err}"
        );
        let bad_b64 = concat!(
            r#"{"mode":"default","result":"diff_found","scopes":[],"#,
            r#""files":[{"path":"a","create_content":"!!!"}],"ignored_imports":[]}"#,
        );
        assert!(matches!(
            run(bad_b64.as_bytes(), false, true),
            FinalizeError::Malformed(_)
        ));
        let bad_edits = concat!(
            r#"{"mode":"default","result":"diff_found","scopes":[],"#,
            r#""files":[{"path":"a","original_content":"YWJjCg==","#,
            r#""edits":[{"start_byte":9,"end_byte":2,"replacement":"eA=="}]}],"#,
            r#""ignored_imports":[]}"#,
        );
        let edits_err = run(bad_edits.as_bytes(), false, true);
        assert!(matches!(edits_err, FinalizeError::Malformed(_)));
        assert!(
            format!("{edits_err}").contains("does not apply"),
            "unexpected message: {edits_err}"
        );
    }

    #[test]
    fn rejects_unsafe_paths_before_filesystem_access() {
        let dir = dx_test_scratch::tempdir("dx-finalize-test-");
        fs::create_dir_all(dir.path().join("etc")).unwrap();
        fs::write(dir.path().join("etc/passwd"), b"xyz\n").unwrap();
        for path in [
            "../etc/passwd",
            "/etc/passwd",
            "",
            "a//b",
            "a/./b",
            "..\\etc\\passwd",
            "C:\\Windows\\passwd",
            "C:/Windows/passwd",
            "C:passwd",
            "c:/windows/passwd",
            "\\Windows\\passwd",
            "\\\\server\\share\\passwd",
            "back\\slash",
        ] {
            let json = format!(
                concat!(
                    r#"{{"mode":"default","result":"diff_found","#,
                    r#""scopes":[{{"value":"//...","results_complete":true}}],"#,
                    r#""files":[{{"path":{path:?},"scope_index":0,"#,
                    r#""create_content":"eHl6Cg=="}}],"#,
                    r#""ignored_imports":[]}}"#
                ),
                path = path,
            );
            let err = finalize(&FinalizeInput {
                intended_json: json.as_bytes(),
                workspace: dir.path(),
                check: false,
                bazel_code: 0,
                patch_written: false,
            })
            .unwrap_err();
            assert!(matches!(err, FinalizeError::Malformed(_)), "{path}: {err}");
            assert_eq!(
                format!("{err}"),
                format!(
                    "malformed intended manifest: unsafe path {path:?}: {}",
                    dx_path::reject_reason(path).expect("rung")
                ),
                "reason does not come from the dx_path ladder: {path}"
            );
        }
    }

    #[test]
    fn result_is_required_and_must_match_files() {
        let dir = dx_test_scratch::tempdir("dx-finalize-test-");
        let run = |json: &[u8]| {
            finalize(&FinalizeInput {
                intended_json: json,
                workspace: dir.path(),
                check: true,
                bazel_code: 0,
                patch_written: false,
            })
        };
        let missing = concat!(
            r#"{"mode":"check","#,
            r#""scopes":[],"files":[],"ignored_imports":[]}"#,
        );
        let missing_err = run(missing.as_bytes()).unwrap_err();
        assert!(
            format!("{missing_err}").contains("missing field `result`"),
            "{missing_err}"
        );
        let unknown_err = run(&witness("check", "unknown", false)).unwrap_err();
        assert!(
            matches!(unknown_err, FinalizeError::Malformed(_)),
            "{unknown_err}"
        );
        let no_files_err = run(&witness("check", "diff_found", false)).unwrap_err();
        assert_eq!(
            format!("{no_files_err}"),
            "malformed intended manifest: result diff_found lists no files"
        );
        let clean_err = run(&witness("check", "clean", true)).unwrap_err();
        assert_eq!(
            format!("{clean_err}"),
            "malformed intended manifest: result clean lists 1 file"
        );
        drop(run(&witness("check", "clean", false)).unwrap());
        drop(run(&witness("check", "diff_found", true)).unwrap());
    }

    fn run_failed(json: &[u8], check: bool, bazel_code: i32) -> Result<Finalized, FinalizeError> {
        let dir = dx_test_scratch::tempdir("dx-finalize-test-");
        finalize(&FinalizeInput {
            intended_json: json,
            workspace: dir.path(),
            check,
            bazel_code,
            patch_written: false,
        })
    }

    #[test]
    fn scope_shape_round_trip() {
        let json = concat!(
            r#"{"mode":"default","result":"clean","#,
            r#""scopes":[{"value":"//rust/...","results_complete":true}],"#,
            r#""files":[],"ignored_imports":[]}"#,
        );
        let dir = dx_test_scratch::tempdir("dx-finalize-test-");
        let manifest = finalize(&FinalizeInput {
            intended_json: json.as_bytes(),
            workspace: dir.path(),
            check: false,
            bazel_code: 0,
            patch_written: false,
        })
        .unwrap()
        .manifest;
        assert_eq!(
            manifest.scopes,
            vec![Scope {
                value: "//rust/...".to_owned(),
                results_complete: Some(true),
            }]
        );
    }

    fn witness(mode: &str, result: &str, files: bool) -> Vec<u8> {
        let listing = if files {
            r#"[{"path":"a/BUILD.bazel","scope_index":0,"create_content":"eAo="}]"#
        } else {
            "[]"
        };
        format!(
            concat!(
                r#"{{"mode":"{mode}","result":"{result}","#,
                r#""scopes":[{{"value":"//...","results_complete":true}}],"#,
                r#""files":{files},"ignored_imports":[]}}"#
            ),
            mode = mode,
            result = result,
            files = listing,
        )
        .into_bytes()
    }

    fn workspace_with(contents: &[u8]) -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::tempdir("dx-finalize-test-");
        let target = dir.path().join("rust/tests/fixtures/hello/BUILD.bazel");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, contents).unwrap();
        dir
    }
}
