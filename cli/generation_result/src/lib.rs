//! Validates and decodes dx generation results into checked, borrowed file text.

extern crate alloc;

use proto::{
    AncestorOwned, FileResult, GenerationManifest, IgnoredImport, Mode, Modification, Scope,
    file_result,
};
pub use result_proto::dx::generation::v1 as proto;

pub use dx_digest::DIGEST_LEN;

/// Reasons a generation result fails validation or decoding.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("unordered ancestor_owned at index {index}")]
    /// Rejects the result: unordered `ancestor_owned` at index.
    AncestorOrder {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("unexpected failure code for applied {path:?}: applied files carry no failure code")]
    /// Rejects the result: unexpected failure code for applied: applied files carry no failure code.
    AppliedFailureCode {
        /// Repository-relative path of the file the failure concerns.
        path: String,
    },
    #[error("invalid build basename for {path:?}: want a BUILD.bazel path")]
    /// Rejects the result: invalid build basename for: want a BUILD.bazel path.
    BadBuildBasename {
        /// Repository-relative path of the file the failure concerns.
        path: String,
    },
    #[error("invalid digest length for {path:?}: found {found} bytes, want {len}", len = DIGEST_LEN)]
    /// Rejects the result: invalid digest length for: found bytes, want.
    BadDigestLen {
        /// Repository-relative path of the file the failure concerns.
        path: String,
        /// The offending value that was found.
        found: usize,
    },
    #[error("invalid path at {at} {path:?}: {reason}")]
    /// Rejects the result: invalid path at.
    BadPath {
        /// Location in the result where the failure was found.
        at: String,
        /// Repository-relative path of the file the failure concerns.
        path: String,
        /// Why the value was rejected.
        reason: &'static str,
    },
    #[error("unexpected check outcome for {path:?}: check runs carry no write outcome")]
    /// Rejects the result: unexpected check outcome for: check runs carry no write outcome.
    CheckOutcome {
        /// Repository-relative path of the file the failure concerns.
        path: String,
    },
    #[error("complete scope at scope[{index}] with errors: failed runs have incomplete scopes")]
    /// Rejects the result: complete scope at scope with errors: failed runs have incomplete scopes.
    CompleteScopeWithErrors {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("cannot decode generation result: {0}")]
    /// Rejects the result: cannot decode generation result.
    Decode(String),
    #[error("digest mismatch for {path:?}: original digest does not match content")]
    /// Rejects the result: digest mismatch for: original digest does not match content.
    DigestMismatch {
        /// Repository-relative path of the file the failure concerns.
        path: String,
    },
    #[error("duplicate ancestor_owned at index {index}")]
    /// Rejects the result: duplicate `ancestor_owned` at index.
    DuplicateAncestor {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("duplicate error at index {index}")]
    /// Rejects the result: duplicate error at index.
    DuplicateError {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("duplicate file {path:?}")]
    /// Rejects the result: duplicate file.
    DuplicateFile {
        /// Repository-relative path of the file the failure concerns.
        path: String,
    },
    #[error("duplicate ignored import at index {index}")]
    /// Rejects the result: duplicate ignored import at index.
    DuplicateIgnoredImport {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("duplicate scope {value:?}")]
    /// Rejects the result: duplicate scope.
    DuplicateScope {
        /// The offending value.
        value: String,
    },
    #[error("edit not on UTF-8 boundary at {path:?}[{index}]")]
    /// Rejects the result: edit not on UTF-8 boundary at.
    EditNotUtf8Boundary {
        /// Repository-relative path of the file the failure concerns.
        path: String,
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("unordered edit at {path:?}[{index}]: edits must be ordered and non-overlapping")]
    /// Rejects the result: unordered edit at: edits must be ordered and non-overlapping.
    EditOrder {
        /// Repository-relative path of the file the failure concerns.
        path: String,
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("edit out of bounds at {path:?}[{index}]")]
    /// Rejects the result: edit out of bounds at.
    EditOutOfBounds {
        /// Repository-relative path of the file the failure concerns.
        path: String,
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("empty package at ancestor_owned[{index}]: want a non-empty package")]
    /// Rejects the result: empty package at `ancestor_owned`: want a non-empty package.
    EmptyAncestorPackage {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("empty rule at ancestor_owned[{index}]: want a non-empty rule")]
    /// Rejects the result: empty rule at `ancestor_owned`: want a non-empty rule.
    EmptyAncestorRule {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("empty edits for {path:?}: want at least one edit")]
    /// Rejects the result: empty edits for: want at least one edit.
    EmptyEdits {
        /// Repository-relative path of the file the failure concerns.
        path: String,
    },
    #[error("empty language at error[{index}]: want a non-empty language")]
    /// Rejects the result: empty language at error: want a non-empty language.
    EmptyErrorLanguage {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("empty message at error[{index}]: want a non-empty message")]
    /// Rejects the result: empty message at error: want a non-empty message.
    EmptyErrorMessage {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("empty import at ignored_import[{index}]: want a non-empty import")]
    /// Rejects the result: empty import at `ignored_import`: want a non-empty import.
    EmptyIgnoredImport {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("empty language at ignored_import[{index}]: want a non-empty language")]
    /// Rejects the result: empty language at `ignored_import`: want a non-empty language.
    EmptyIgnoredLanguage {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("empty scope at scope[{index}]: want a non-empty scope")]
    /// Rejects the result: empty scope at scope: want a non-empty scope.
    EmptyScope {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("empty scopes: want at least one scope")]
    /// Rejects the result: empty scopes: want at least one scope.
    EmptyScopes,
    #[error("unordered error at index {index}")]
    /// Rejects the result: unordered error at index.
    ErrorOrder {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("files with errors: failed runs carry no files")]
    /// Rejects the result: files with errors: failed runs carry no files.
    ErrorsWithFiles,
    #[error("unordered ignored import at index {index}")]
    /// Rejects the result: unordered ignored import at index.
    IgnoredOrder {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("invalid mode {found}: want default or check")]
    /// Rejects the result: invalid mode: want default or check.
    InvalidMode {
        /// The offending value that was found.
        found: i32,
    },
    #[error("invalid write outcome {found} for {path:?}")]
    /// Rejects the result: invalid write outcome for.
    InvalidOutcome {
        /// Repository-relative path of the file the failure concerns.
        path: String,
        /// The offending value that was found.
        found: i32,
    },
    #[error("invalid UTF-8 at {at}: {reason}")]
    /// Rejects the result: invalid UTF-8 at.
    InvalidUtf8 {
        /// Location in the result where the failure was found.
        at: String,
        /// Why the value was rejected.
        reason: String,
    },
    #[error("invalid UTF-8 replacement at {path:?}[{index}]: {reason}")]
    /// Rejects the result: invalid UTF-8 replacement at.
    InvalidUtf8Replacement {
        /// Repository-relative path of the file the failure concerns.
        path: String,
        /// Zero-based position of the offending entry.
        index: usize,
        /// Why the value was rejected.
        reason: String,
    },
    #[error("inverted edit at {path:?}[{index}]: start must not exceed end")]
    /// Rejects the result: inverted edit at: start must not exceed end.
    InvertedEdit {
        /// Repository-relative path of the file the failure concerns.
        path: String,
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("missing change for {path:?}")]
    /// Rejects the result: missing change for.
    MissingChange {
        /// Repository-relative path of the file the failure concerns.
        path: String,
    },
    #[error("missing failure code for not-applied {path:?}")]
    /// Rejects the result: missing failure code for not-applied.
    MissingFailureCode {
        /// Repository-relative path of the file the failure concerns.
        path: String,
    },
    #[error("missing write outcome for {path:?}")]
    /// Rejects the result: missing write outcome for.
    MissingOutcome {
        /// Repository-relative path of the file the failure concerns.
        path: String,
    },
    #[error("no-op edit at {path:?}[{index}]: replacement is identical")]
    /// Rejects the result: no-op edit at: replacement is identical.
    NoopEdit {
        /// Repository-relative path of the file the failure concerns.
        path: String,
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("incomplete scope at scope[{index}]: check runs require completed scopes")]
    /// Rejects the result: incomplete scope at scope: check runs require completed scopes.
    ScopeCompletion {
        /// Zero-based position of the offending entry.
        index: usize,
    },
    #[error("invalid scope index at {at}: found {found}")]
    /// Rejects the result: invalid scope index at: found.
    ScopeIndex {
        /// Location in the result where the failure was found.
        at: String,
        /// The offending value that was found.
        found: u32,
    },
    #[error("unchanged candidate for {path:?}: candidate is identical to original")]
    /// Rejects the result: unchanged candidate for: candidate is identical to original.
    UnchangedCandidate {
        /// Repository-relative path of the file the failure concerns.
        path: String,
    },
}

/// A byte-range edit replacing part of the original file with new text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Replacement<'a> {
    /// Exclusive end offset of the replaced range, in bytes.
    pub end_byte: u64,
    /// Inclusive start offset of the replaced range, in bytes.
    pub start_byte: u64,
    /// Text written in place of the range.
    pub text: &'a str,
}

/// A modified file: the original text, its edits and the resulting candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModificationText<'a> {
    /// File content after the edits.
    pub candidate: String,
    /// Ordered, non-overlapping edits applied to the original.
    pub edits: Vec<Replacement<'a>>,
    /// File content before the edits.
    pub original: &'a str,
    /// Digest the result recorded for the original content.
    pub original_digest: &'a [u8],
}

/// The text a result carries for one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileText<'a> {
    /// A newly created file.
    Created {
        /// Full content of the new file.
        content: &'a str,
    },
    /// An existing file changed by edits.
    Modified(ModificationText<'a>),
}

/// Computes the content digest that results use to bind edits to their original file.
#[must_use]
#[inline]
pub fn digest(bytes: &[u8]) -> [u8; DIGEST_LEN] {
    dx_digest::blake3(bytes)
}

fn check_path(at: &str, path: &str) -> Result<(), Error> {
    match dx_path::reject_reason(path) {
        Some(reason) => Err(Error::BadPath {
            at: at.to_owned(),
            path: path.to_owned(),
            reason,
        }),
        None => Ok(()),
    }
}

fn check_scope_index(at: &str, scope_index: u32, count: usize) -> Result<(), Error> {
    if usize::try_from(scope_index).map_or(true, |index| index >= count) {
        return Err(Error::ScopeIndex {
            at: at.to_owned(),
            found: scope_index,
        });
    }
    Ok(())
}

fn validate_scopes(scopes: &[Scope]) -> Result<(), Error> {
    use alloc::collections;
    use dx_path::proto_validate;
    if scopes.is_empty() {
        return Err(Error::EmptyScopes);
    }
    let mut seen = collections::BTreeSet::new();
    for (index, scope) in scopes.iter().enumerate() {
        if scope.value.is_empty() {
            return Err(Error::EmptyScope { index });
        }
        proto_validate::check_unique_insert(&mut seen, &scope.value, |existing| {
            Error::DuplicateScope {
                value: (*existing).clone(),
            }
        })?;
    }
    Ok(())
}

fn modification_text<'a>(
    path: &str,
    modification: &'a Modification,
) -> Result<ModificationText<'a>, Error> {
    let original =
        str::from_utf8(&modification.original_content).map_err(|error| Error::InvalidUtf8 {
            at: path.to_owned(),
            reason: error.to_string(),
        })?;
    if modification.original_digest.len() != DIGEST_LEN {
        return Err(Error::BadDigestLen {
            path: path.to_owned(),
            found: modification.original_digest.len(),
        });
    }
    if modification.original_digest.as_slice() != digest(original.as_bytes()) {
        return Err(Error::DigestMismatch {
            path: path.to_owned(),
        });
    }
    if modification.edits.is_empty() {
        return Err(Error::EmptyEdits {
            path: path.to_owned(),
        });
    }

    let mut previous_end = 0u64;
    let mut previous_start = None;
    let mut edits = Vec::with_capacity(modification.edits.len());
    let mut ranges = Vec::with_capacity(modification.edits.len());
    for (index, edit) in modification.edits.iter().enumerate() {
        if edit.start_byte > edit.end_byte {
            return Err(Error::InvertedEdit {
                path: path.to_owned(),
                index,
            });
        }
        let bounds = usize::try_from(edit.start_byte)
            .ok()
            .zip(usize::try_from(edit.end_byte).ok())
            .filter(|&(_, end)| end <= original.len());
        let Some((start, end)) = bounds else {
            return Err(Error::EditOutOfBounds {
                path: path.to_owned(),
                index,
            });
        };
        if !original.is_char_boundary(start) || !original.is_char_boundary(end) {
            return Err(Error::EditNotUtf8Boundary {
                path: path.to_owned(),
                index,
            });
        }
        let text =
            str::from_utf8(&edit.replacement).map_err(|error| Error::InvalidUtf8Replacement {
                path: path.to_owned(),
                index,
                reason: error.to_string(),
            })?;
        if original.as_bytes().get(start..end) == Some(edit.replacement.as_slice()) {
            return Err(Error::NoopEdit {
                path: path.to_owned(),
                index,
            });
        }
        if previous_start.is_some_and(|previous| previous >= edit.start_byte)
            || (index > 0 && previous_end > edit.start_byte)
        {
            return Err(Error::EditOrder {
                path: path.to_owned(),
                index,
            });
        }
        previous_start = Some(edit.start_byte);
        previous_end = edit.end_byte;
        ranges.push((start, end));
        edits.push(Replacement {
            start_byte: edit.start_byte,
            end_byte: edit.end_byte,
            text,
        });
    }

    let capacity = original.len()
        + modification
            .edits
            .iter()
            .map(|edit| edit.replacement.len())
            .sum::<usize>();
    let mut candidate = String::with_capacity(capacity);
    let mut cursor = 0;
    for ((start, end), replacement) in ranges.into_iter().zip(&edits) {
        candidate.push_str(original.get(cursor..start).unwrap_or_default());
        candidate.push_str(replacement.text);
        cursor = end;
    }
    candidate.push_str(original.get(cursor..).unwrap_or_default());
    if candidate == original {
        return Err(Error::UnchangedCandidate {
            path: path.to_owned(),
        });
    }
    Ok(ModificationText {
        original,
        original_digest: &modification.original_digest,
        edits,
        candidate,
    })
}

/// Returns the UTF-8 text of a file result.
#[inline]
pub fn file_text(file: &FileResult) -> Result<FileText<'_>, Error> {
    let change = file.change.as_ref().ok_or_else(|| Error::MissingChange {
        path: file.path.clone(),
    })?;
    match change {
        file_result::Change::CreateContent(content) => Ok(FileText::Created {
            content: str::from_utf8(content).map_err(|error| Error::InvalidUtf8 {
                at: file.path.clone(),
                reason: error.to_string(),
            })?,
        }),
        file_result::Change::Modification(modification) => Ok(FileText::Modified(
            modification_text(&file.path, modification)?,
        )),
    }
}

/// Returns the candidate bytes of a file result.
#[inline]
pub fn candidate(file: &FileResult) -> Result<Vec<u8>, Error> {
    Ok(match file_text(file)? {
        FileText::Created { content } => content.as_bytes().to_vec(),
        FileText::Modified(text) => text.candidate.into_bytes(),
    })
}

fn validate_file(file: &FileResult, mode: Mode, scope_count: usize) -> Result<(), Error> {
    check_path("file", &file.path)?;
    if !matches!(file.path.rsplit('/').next(), Some("BUILD" | "BUILD.bazel")) {
        return Err(Error::BadBuildBasename {
            path: file.path.clone(),
        });
    }
    check_scope_index("file", file.scope_index, scope_count)?;
    let _unused = candidate(file)?;

    if mode == Mode::Check {
        if file.outcome != 0i32 || !file.failure_code.is_empty() {
            return Err(Error::CheckOutcome {
                path: file.path.clone(),
            });
        }
        return Ok(());
    }
    match proto::WriteOutcome::try_from(file.outcome) {
        Ok(proto::WriteOutcome::Applied) if file.failure_code.is_empty() => Ok(()),
        Ok(proto::WriteOutcome::Applied) => Err(Error::AppliedFailureCode {
            path: file.path.clone(),
        }),
        Ok(proto::WriteOutcome::NotApplied) if !file.failure_code.is_empty() => Ok(()),
        Ok(proto::WriteOutcome::NotApplied) => Err(Error::MissingFailureCode {
            path: file.path.clone(),
        }),
        Ok(proto::WriteOutcome::Unspecified) => Err(Error::MissingOutcome {
            path: file.path.clone(),
        }),
        Err(_) => Err(Error::InvalidOutcome {
            path: file.path.clone(),
            found: file.outcome,
        }),
    }
}

fn validate_ignored(ignored: &[IgnoredImport], scope_count: usize) -> Result<(), Error> {
    use dx_path::proto_validate;
    use dx_path::proto_validate::OrderViolation;
    let mut previous: Option<(&str, &str, &str)> = None;
    for (index, item) in ignored.iter().enumerate() {
        check_path(&format!("ignored_imports[{index}]"), &item.path)?;
        check_scope_index("ignored_import", item.scope_index, scope_count)?;
        if item.language.is_empty() {
            return Err(Error::EmptyIgnoredLanguage { index });
        }
        if item.import.is_empty() {
            return Err(Error::EmptyIgnoredImport { index });
        }
        let key = (
            item.path.as_str(),
            item.language.as_str(),
            item.import.as_str(),
        );
        match proto_validate::check_sorted_next(previous.as_ref(), &key) {
            Ok(()) => {}
            Err(OrderViolation::Duplicate) => {
                return Err(Error::DuplicateIgnoredImport { index });
            }
            Err(OrderViolation::Unsorted) => {
                return Err(Error::IgnoredOrder { index });
            }
        }
        previous = Some(key);
    }
    Ok(())
}

fn validate_errors(manifest: &GenerationManifest) -> Result<(), Error> {
    use dx_path::proto_validate;
    use dx_path::proto_validate::OrderViolation;
    if manifest.errors.is_empty() {
        return Ok(());
    }
    if !manifest.files.is_empty() {
        return Err(Error::ErrorsWithFiles);
    }
    for (index, scope) in manifest.scopes.iter().enumerate() {
        if scope.results_complete == Some(true) {
            return Err(Error::CompleteScopeWithErrors { index });
        }
    }
    let mut previous: Option<(&str, Option<&str>, &str)> = None;
    for (index, item) in manifest.errors.iter().enumerate() {
        if item.language.is_empty() {
            return Err(Error::EmptyErrorLanguage { index });
        }
        if item.message.is_empty() {
            return Err(Error::EmptyErrorMessage { index });
        }
        if let Some(package) = item.package.as_deref().filter(|path| !path.is_empty()) {
            check_path(&format!("errors[{index}]"), package)?;
        }
        let key = (
            item.language.as_str(),
            item.package.as_deref(),
            item.message.as_str(),
        );
        match proto_validate::check_sorted_next(previous.as_ref(), &key) {
            Ok(()) => {}
            Err(OrderViolation::Duplicate) => {
                return Err(Error::DuplicateError { index });
            }
            Err(OrderViolation::Unsorted) => {
                return Err(Error::ErrorOrder { index });
            }
        }
        previous = Some(key);
    }
    Ok(())
}

fn validate_ancestor_owned(items: &[AncestorOwned]) -> Result<(), Error> {
    use dx_path::proto_validate;
    use dx_path::proto_validate::OrderViolation;
    let mut previous: Option<(&str, &str)> = None;
    for (index, item) in items.iter().enumerate() {
        if item.package.is_empty() {
            return Err(Error::EmptyAncestorPackage { index });
        }
        check_path(&format!("ancestor_owned[{index}]"), &item.package)?;
        if item.rule.is_empty() {
            return Err(Error::EmptyAncestorRule { index });
        }
        let key = (item.package.as_str(), item.rule.as_str());
        match proto_validate::check_sorted_next(previous.as_ref(), &key) {
            Ok(()) => {}
            Err(OrderViolation::Duplicate) => {
                return Err(Error::DuplicateAncestor { index });
            }
            Err(OrderViolation::Unsorted) => {
                return Err(Error::AncestorOrder { index });
            }
        }
        previous = Some(key);
    }
    Ok(())
}

/// Checks a generation manifest for internal consistency.
#[inline]
pub fn validate(manifest: &GenerationManifest) -> Result<(), Error> {
    use alloc::collections;
    use dx_path::proto_validate;
    let mode = Mode::try_from(manifest.mode)
        .ok()
        .ok_or(Error::InvalidMode {
            found: manifest.mode,
        })?;
    if mode == Mode::Unspecified {
        return Err(Error::InvalidMode {
            found: manifest.mode,
        });
    }
    validate_scopes(&manifest.scopes)?;
    validate_errors(manifest)?;
    if mode == Mode::Check && manifest.errors.is_empty() {
        for (index, scope) in manifest.scopes.iter().enumerate() {
            if scope.results_complete != Some(true) {
                return Err(Error::ScopeCompletion { index });
            }
        }
    }
    let mut files = collections::BTreeSet::new();
    for file in &manifest.files {
        validate_file(file, mode, manifest.scopes.len())?;
        proto_validate::check_unique_insert(&mut files, &file.path, |existing| {
            Error::DuplicateFile {
                path: (*existing).clone(),
            }
        })?;
    }
    validate_ignored(&manifest.ignored_imports, manifest.scopes.len())?;
    validate_ancestor_owned(&manifest.ancestor_owned)
}

/// Validates a generation manifest and encodes it.
#[inline]
pub fn encode_validated(manifest: &GenerationManifest) -> Result<Vec<u8>, Error> {
    use dx_path::proto_validate;
    proto_validate::encode_with_validation(manifest, validate)
}

/// Decodes a generation manifest and validates it.
#[inline]
pub fn decode_validated(bytes: &[u8]) -> Result<GenerationManifest, Error> {
    use dx_path::proto_validate;
    proto_validate::decode_with_validation(bytes, validate, Error::Decode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::{Edit, GenerationError, WriteOutcome};

    fn modification(content: &[u8]) -> Modification {
        Modification {
            original_digest: digest(content).to_vec(),
            original_content: content.to_vec(),
            edits: vec![Edit {
                start_byte: 0,
                end_byte: 1,
                replacement: b"z".to_vec(),
            }],
        }
    }

    fn sample(mode: Mode) -> GenerationManifest {
        GenerationManifest {
            mode: mode as i32,
            scopes: vec![Scope {
                value: "//...".into(),
                results_complete: Some(true),
            }],
            files: vec![FileResult {
                path: "pkg/BUILD.bazel".into(),
                scope_index: 0,
                change: Some(file_result::Change::Modification(modification(b"abc\n"))),
                outcome: if mode == Mode::Default {
                    WriteOutcome::Applied as i32
                } else {
                    0
                },
                failure_code: String::new(),
            }],
            ignored_imports: vec![IgnoredImport {
                path: "pkg/a.rs".into(),
                language: "rust".into(),
                import: "optional".into(),
                scope_index: 0,
            }],
            errors: Vec::new(),
            ancestor_owned: Vec::new(),
        }
    }

    fn failed(mode: Mode) -> GenerationManifest {
        let mut manifest = sample(mode);
        manifest.files.clear();
        manifest.ignored_imports.clear();
        manifest.scopes[0].results_complete = Some(false);
        manifest.errors = vec![
            GenerationError {
                language: "cc".into(),
                package: None,
                message: "boom".into(),
                ..Default::default()
            },
            GenerationError {
                language: "go".into(),
                package: Some("pkg".into()),
                message: "bad".into(),
                ..Default::default()
            },
        ];
        manifest
    }

    fn sample_with(mode: Mode, modification: Modification) -> GenerationManifest {
        let mut manifest = sample(mode);
        manifest.files[0].change = Some(file_result::Change::Modification(modification));
        manifest
    }

    fn assert_error(
        mut manifest: GenerationManifest,
        mutate: impl FnOnce(&mut GenerationManifest),
        expected: Error,
    ) {
        mutate(&mut manifest);
        assert_eq!(validate(&manifest), Err(expected));
    }

    #[test]
    fn failed_manifest_validates_in_both_modes() {
        assert_eq!(validate(&failed(Mode::Default)), Ok(()));
        assert_eq!(validate(&failed(Mode::Check)), Ok(()));
    }

    #[test]
    fn errors_require_incomplete_scopes() {
        assert_error(
            failed(Mode::Default),
            |item| item.scopes[0].results_complete = Some(true),
            Error::CompleteScopeWithErrors { index: 0 },
        );
    }

    #[test]
    fn errors_forbid_files() {
        let files = sample(Mode::Default).files;
        assert_error(
            failed(Mode::Default),
            |item| item.files = files,
            Error::ErrorsWithFiles,
        );
    }

    #[test]
    fn ancestor_owned_validated() {
        let item = |package: &str, rule: &str| AncestorOwned {
            package: package.into(),
            rule: rule.into(),
        };
        assert_error(
            sample(Mode::Check),
            |result| result.ancestor_owned = vec![item("", "//:r")],
            Error::EmptyAncestorPackage { index: 0 },
        );
        assert_error(
            sample(Mode::Check),
            |result| result.ancestor_owned = vec![item("a", "")],
            Error::EmptyAncestorRule { index: 0 },
        );
        assert_error(
            sample(Mode::Check),
            |result| result.ancestor_owned = vec![item("b", "//:r"), item("a", "//:r")],
            Error::AncestorOrder { index: 1 },
        );
        assert_error(
            sample(Mode::Check),
            |result| result.ancestor_owned = vec![item("a", "//:r"), item("a", "//:r")],
            Error::DuplicateAncestor { index: 1 },
        );
        let mut ok = sample(Mode::Check);
        ok.ancestor_owned = vec![item("a", "//:r"), item("b", "//:r")];
        assert_eq!(validate(&ok), Ok(()));
    }

    #[test]
    fn errors_sorted_unique() {
        assert_error(
            failed(Mode::Default),
            |item| item.errors.reverse(),
            Error::ErrorOrder { index: 1 },
        );
        assert_error(
            failed(Mode::Default),
            |item| item.errors[1] = item.errors[0].clone(),
            Error::DuplicateError { index: 1 },
        );
    }

    #[test]
    fn empty_error_fields_rejected() {
        assert_error(
            failed(Mode::Default),
            |item| item.errors[0].language.clear(),
            Error::EmptyErrorLanguage { index: 0 },
        );
        assert_error(
            failed(Mode::Default),
            |item| item.errors[0].message.clear(),
            Error::EmptyErrorMessage { index: 0 },
        );
    }

    #[test]
    fn error_package_path_checked() {
        let result = validate(&{
            let mut broken = failed(Mode::Default);
            broken.errors[1].package = Some("/abs".into());
            broken
        });
        assert!(matches!(result, Err(Error::BadPath { .. })), "{result:?}");
        let mut emptied = failed(Mode::Default);
        emptied.errors[1].package = Some(String::new());
        assert_eq!(validate(&emptied), Ok(()));
    }

    #[test]
    fn digest_and_roundtrip() {
        let expected = [
            0xaf, 0x13, 0x49, 0xb9, 0xf5, 0xf9, 0xa1, 0xa6, 0xa0, 0x40, 0x4d, 0xea, 0x36, 0xdc,
            0xc9, 0x49, 0x9b, 0xcb, 0x25, 0xc9, 0xad, 0xc1, 0x12, 0xb7, 0xcc, 0x9a, 0x93, 0xca,
            0xe4, 0x1f, 0x32, 0x62,
        ];
        assert_eq!(digest(b""), expected);
        let manifest = sample(Mode::Default);
        let bytes = encode_validated(&manifest).unwrap();
        assert_eq!(decode_validated(&bytes).unwrap(), manifest);
        let mut unknown = bytes;
        unknown.extend_from_slice(&[0xa0, 0x06, 0x07]);
        assert_eq!(decode_validated(&unknown).unwrap(), manifest);
        assert!(matches!(
            decode_validated(&[0xff; 5]),
            Err(Error::Decode(_))
        ));
    }

    #[test]
    fn header_and_scope_rules() {
        assert_error(
            sample(Mode::Check),
            |item| item.mode = 99i32,
            Error::InvalidMode { found: 99i32 },
        );
        assert_error(
            sample(Mode::Check),
            |item| item.mode = 0i32,
            Error::InvalidMode { found: 0i32 },
        );
        assert_error(
            sample(Mode::Check),
            |item| item.scopes.clear(),
            Error::EmptyScopes,
        );
        assert_error(
            sample(Mode::Check),
            |item| item.scopes[0].value.clear(),
            Error::EmptyScope { index: 0 },
        );
        assert_error(
            sample(Mode::Check),
            |item| item.scopes.push(item.scopes[0].clone()),
            Error::DuplicateScope {
                value: "//...".into(),
            },
        );
        assert_error(
            sample(Mode::Check),
            |item| item.scopes[0].results_complete = None,
            Error::ScopeCompletion { index: 0 },
        );
        let mut partial = sample(Mode::Default);
        partial.scopes[0].results_complete = Some(false);
        validate(&partial).unwrap();
    }

    #[test]
    fn paths_scope_and_unique_files() {
        for path in [
            "",
            "/BUILD",
            "a//BUILD",
            "a/./BUILD",
            "a/../BUILD",
            "a\\BUILD",
        ] {
            let mut manifest = sample(Mode::Check);
            manifest.files[0].path = path.into();
            assert!(matches!(
                validate(&manifest),
                Err(Error::BadPath {
                    at: _at,
                    path: _path,
                    reason: _reason
                })
            ));
        }
        assert_error(
            sample(Mode::Check),
            |item| item.files[0].path = "pkg/file.rs".into(),
            Error::BadBuildBasename {
                path: "pkg/file.rs".into(),
            },
        );
        assert_error(
            sample(Mode::Check),
            |item| item.files[0].scope_index = 1,
            Error::ScopeIndex {
                at: "file".into(),
                found: 1,
            },
        );
        assert_error(
            sample(Mode::Check),
            |item| item.files.push(item.files[0].clone()),
            Error::DuplicateFile {
                path: "pkg/BUILD.bazel".into(),
            },
        );
    }

    #[test]
    fn path_messages_are_pinned_to_dx_path_ladder() {
        for (path, reason) in [
            ("", "path must be non-empty"),
            ("/BUILD", "path must be workspace-relative, not absolute"),
            ("C:/BUILD", "path must be workspace-relative, not absolute"),
            ("a\\BUILD", "path must use forward slashes"),
            ("a//BUILD", "path must have no empty component"),
            ("trailing/", "path must have no empty component"),
            ("a/./BUILD", "path must have no '.' component"),
            (".", "path must have no '.' component"),
            ("a/../BUILD", "path must have no '..' component"),
            ("..", "path must have no '..' component"),
        ] {
            let mut manifest = sample(Mode::Check);
            manifest.files[0].path = path.into();
            assert_eq!(
                validate(&manifest),
                Err(Error::BadPath {
                    at: "file".into(),
                    path: path.to_owned(),
                    reason,
                }),
                "path: {path:?}"
            );
        }
        let mut manifest = sample(Mode::Check);
        manifest.files[0].path = "/a//BUILD".into();
        assert_eq!(
            validate(&manifest),
            Err(Error::BadPath {
                at: "file".into(),
                path: "/a//BUILD".into(),
                reason: "path must be workspace-relative, not absolute",
            })
        );
        let mut backslash_manifest = sample(Mode::Check);
        backslash_manifest.files[0].path = "a\\//BUILD".into();
        assert_eq!(
            validate(&backslash_manifest),
            Err(Error::BadPath {
                at: "file".into(),
                path: "a\\//BUILD".into(),
                reason: "path must use forward slashes",
            })
        );
    }

    #[test]
    fn create_and_change_presence_rules() {
        let mut manifest = sample(Mode::Check);
        manifest.files[0].change = Some(file_result::Change::CreateContent(b"x\n".to_vec()));
        assert_eq!(candidate(&manifest.files[0]).unwrap(), b"x\n");
        manifest.files[0].change = Some(file_result::Change::CreateContent(vec![]));
        assert_eq!(candidate(&manifest.files[0]).unwrap(), b"");
        manifest.files[0].change = Some(file_result::Change::CreateContent(vec![0xff]));
        assert!(matches!(
            validate(&manifest),
            Err(Error::InvalidUtf8 {
                at: _at,
                reason: _reason
            })
        ));
        manifest.files[0].change = None;
        assert!(matches!(
            validate(&manifest),
            Err(Error::MissingChange { path: _path })
        ));
    }

    #[test]
    fn file_text_hands_out_only_utf8() {
        let mut manifest = sample(Mode::Check);
        manifest.files[0].change = Some(file_result::Change::CreateContent(b"x\n".to_vec()));
        assert_eq!(
            file_text(&manifest.files[0]).unwrap(),
            FileText::Created { content: "x\n" }
        );
        manifest.files[0].change = Some(file_result::Change::CreateContent(vec![0xff]));
        assert!(matches!(
            file_text(&manifest.files[0]),
            Err(Error::InvalidUtf8 {
                at: _at,
                reason: _reason
            })
        ));
        manifest.files[0].change = None;
        assert!(matches!(
            file_text(&manifest.files[0]),
            Err(Error::MissingChange { path: _path })
        ));

        let mut inner = modification(b"abc\n");
        inner.edits.push(Edit {
            start_byte: 4,
            end_byte: 4,
            replacement: b"q".to_vec(),
        });
        let modified = sample_with(Mode::Check, inner);
        assert_eq!(
            file_text(&modified.files[0]).unwrap(),
            FileText::Modified(ModificationText {
                original: "abc\n",
                original_digest: digest(b"abc\n").as_slice(),
                edits: vec![
                    Replacement {
                        start_byte: 0,
                        end_byte: 1,
                        text: "z",
                    },
                    Replacement {
                        start_byte: 4,
                        end_byte: 4,
                        text: "q",
                    },
                ],
                candidate: "zbc\nq".to_owned(),
            })
        );
        assert_eq!(candidate(&modified.files[0]).unwrap(), b"zbc\nq");

        let mut invalid = modification(b"abc\n");
        invalid.original_content = vec![0xff];
        assert!(matches!(
            file_text(&sample_with(Mode::Check, invalid).files[0]),
            Err(Error::InvalidUtf8 {
                at: _at,
                reason: _reason
            })
        ));
        let mut invalid_replacement = modification(b"abc\n");
        invalid_replacement.edits[0].replacement = vec![0xff];
        assert!(matches!(
            file_text(&sample_with(Mode::Check, invalid_replacement).files[0]),
            Err(Error::InvalidUtf8Replacement {
                path: _path,
                index: _index,
                reason: _reason
            })
        ));
    }

    #[test]
    fn modification_content_digest_and_edits() {
        let manifest = sample(Mode::Check);
        assert_eq!(candidate(&manifest.files[0]).unwrap(), b"zbc\n");
        let mut invalid = modification(b"abc\n");
        invalid.original_content = vec![0xff];
        assert!(matches!(
            validate(&sample_with(Mode::Check, invalid)),
            Err(Error::InvalidUtf8 {
                at: _at,
                reason: _reason
            })
        ));

        let cases: Vec<(Box<dyn Fn(&mut Modification)>, Error)> = vec![
            (
                Box::new(|item| item.original_digest.pop().map_or((), drop)),
                Error::BadDigestLen {
                    path: "pkg/BUILD.bazel".into(),
                    found: 31,
                },
            ),
            (
                Box::new(|item| item.original_digest[0] ^= 1),
                Error::DigestMismatch {
                    path: "pkg/BUILD.bazel".into(),
                },
            ),
            (
                Box::new(|item| item.edits.clear()),
                Error::EmptyEdits {
                    path: "pkg/BUILD.bazel".into(),
                },
            ),
            (
                Box::new(|item| item.edits[0].start_byte = 2),
                Error::InvertedEdit {
                    path: "pkg/BUILD.bazel".into(),
                    index: 0,
                },
            ),
            (
                Box::new(|item| item.edits[0].end_byte = 99),
                Error::EditOutOfBounds {
                    path: "pkg/BUILD.bazel".into(),
                    index: 0,
                },
            ),
            (
                Box::new(|item| {
                    item.edits[0].start_byte = u64::MAX - 1;
                    item.edits[0].end_byte = u64::MAX;
                }),
                Error::EditOutOfBounds {
                    path: "pkg/BUILD.bazel".into(),
                    index: 0,
                },
            ),
            (
                Box::new(|item| item.edits[0].replacement = vec![0xff]),
                Error::InvalidUtf8Replacement {
                    path: "pkg/BUILD.bazel".into(),
                    index: 0,
                    reason: String::from_utf8(vec![0xff])
                        .expect_err("0xff is not UTF-8")
                        .utf8_error()
                        .to_string(),
                },
            ),
            (
                Box::new(|item| item.edits[0].replacement = b"a".to_vec()),
                Error::NoopEdit {
                    path: "pkg/BUILD.bazel".into(),
                    index: 0,
                },
            ),
        ];
        for (mutate, expected) in cases {
            let mut inner = modification(b"abc\n");
            mutate(&mut inner);
            assert_eq!(validate(&sample_with(Mode::Check, inner)), Err(expected));
        }
    }

    #[test]
    fn utf8_order_overlap_and_candidate_rules() {
        let mut split = modification("\u{e9}x".as_bytes());
        split.edits[0].end_byte = 1;
        assert!(matches!(
            validate(&sample_with(Mode::Check, split)),
            Err(Error::EditNotUtf8Boundary {
                path: _path,
                index: _index
            })
        ));

        let mut overlapping = modification(b"abc\n");
        overlapping.edits = vec![
            Edit {
                start_byte: 0,
                end_byte: 2,
                replacement: b"x".to_vec(),
            },
            Edit {
                start_byte: 1,
                end_byte: 1,
                replacement: b"y".to_vec(),
            },
        ];
        assert!(matches!(
            validate(&sample_with(Mode::Check, overlapping)),
            Err(Error::EditOrder {
                index: 1,
                path: _path
            })
        ));

        let mut same_start = modification(b"abc\n");
        same_start.edits = vec![
            Edit {
                start_byte: 0,
                end_byte: 1,
                replacement: b"x".to_vec(),
            },
            Edit {
                start_byte: 0,
                end_byte: 0,
                replacement: b"y".to_vec(),
            },
        ];
        assert!(matches!(
            validate(&sample_with(Mode::Check, same_start)),
            Err(Error::EditOrder {
                index: 1,
                path: _path
            })
        ));

        let mut compensated = modification(b"abc\n");
        compensated.edits = vec![
            Edit {
                start_byte: 0,
                end_byte: 1,
                replacement: Vec::new(),
            },
            Edit {
                start_byte: 1,
                end_byte: 1,
                replacement: b"a".to_vec(),
            },
        ];
        assert_eq!(
            validate(&sample_with(Mode::Check, compensated)),
            Err(Error::UnchangedCandidate {
                path: "pkg/BUILD.bazel".into()
            })
        );
    }

    #[test]
    fn mode_outcome_consistency() {
        assert_error(
            sample(Mode::Check),
            |item| item.files[0].outcome = WriteOutcome::Applied as i32,
            Error::CheckOutcome {
                path: "pkg/BUILD.bazel".into(),
            },
        );
        assert_error(
            sample(Mode::Default),
            |item| item.files[0].outcome = 0i32,
            Error::MissingOutcome {
                path: "pkg/BUILD.bazel".into(),
            },
        );
        assert_error(
            sample(Mode::Default),
            |item| item.files[0].outcome = 99i32,
            Error::InvalidOutcome {
                path: "pkg/BUILD.bazel".into(),
                found: 99i32,
            },
        );
        assert_error(
            sample(Mode::Default),
            |item| item.files[0].failure_code = "write".into(),
            Error::AppliedFailureCode {
                path: "pkg/BUILD.bazel".into(),
            },
        );
        let mut failed = sample(Mode::Default);
        failed.files[0].outcome = WriteOutcome::NotApplied as i32;
        assert_eq!(
            validate(&failed),
            Err(Error::MissingFailureCode {
                path: "pkg/BUILD.bazel".into()
            })
        );
        failed.files[0].failure_code = "write".into();
        validate(&failed).unwrap();
    }

    #[test]
    fn ignored_import_shape_order_and_uniqueness() {
        assert_error(
            sample(Mode::Check),
            |item| item.ignored_imports[0].path = "../x".into(),
            Error::BadPath {
                at: "ignored_imports[0]".into(),
                path: "../x".into(),
                reason: "path must have no '..' component",
            },
        );
        assert_error(
            sample(Mode::Check),
            |item| item.ignored_imports[0].scope_index = 1,
            Error::ScopeIndex {
                at: "ignored_import".into(),
                found: 1,
            },
        );
        assert_error(
            sample(Mode::Check),
            |item| item.ignored_imports[0].language.clear(),
            Error::EmptyIgnoredLanguage { index: 0 },
        );
        assert_error(
            sample(Mode::Check),
            |item| item.ignored_imports[0].import.clear(),
            Error::EmptyIgnoredImport { index: 0 },
        );
        assert_error(
            sample(Mode::Check),
            |item| item.ignored_imports.push(item.ignored_imports[0].clone()),
            Error::DuplicateIgnoredImport { index: 1 },
        );
        let mut unordered = sample(Mode::Check);
        let mut first = unordered.ignored_imports[0].clone();
        first.path = "a.rs".into();
        unordered.ignored_imports.push(first);
        assert_eq!(validate(&unordered), Err(Error::IgnoredOrder { index: 1 }));
        let mut ordered = sample(Mode::Check);
        ordered.ignored_imports.push(IgnoredImport {
            path: "pkg/b.rs".into(),
            language: "rust".into(),
            import: "optional".into(),
            scope_index: 0,
        });
        validate(&ordered).unwrap();
    }

    #[test]
    fn display_names_the_error() {
        assert!(Error::EmptyScopes.to_string().contains("empty scopes"));
    }
}
