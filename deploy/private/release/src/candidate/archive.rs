use super::git::git_read;
use super::tree::commit_tree;
use super::{Candidate, CandidateError, Overrides, SourceArchive, StagedOutputs};
use crate::{
    BCR_WANT_MODULE, bcr_candidate_error, bcr_integrity_of_digest,
    modules::{module_version_error, root_only_override_error},
    write_bcr_source_for_archive,
};
use alloc::collections::BTreeMap;
use dx_atomic_fs::path_io::{self, PathIoError};
use std::fs;
use std::io;
use std::path::Path;

pub(super) fn hash_file(path: &Path) -> Result<String, CandidateError> {
    dx_digest::sha256_file_hex(path).map_err(|source| CandidateError::Hash {
        path: path.to_path_buf(),
        source,
    })
}

fn no_override(path: &str) -> CandidateError {
    CandidateError::NoOverride {
        path: path.to_owned(),
    }
}

#[inline]
pub fn build_source_archive(
    repo: &Path,
    candidate: &Candidate,
    dst: &Path,
    overrides: Overrides<'_>,
) -> Result<SourceArchive, CandidateError> {
    let mut files = commit_tree(repo, candidate)?;
    for &(path, data) in overrides {
        let file = files
            .iter_mut()
            .find(|file| file.path == *path)
            .ok_or_else(|| no_override(path))?;
        file.data = data.to_vec();
    }
    let prefix = candidate.strip_prefix();
    let names: Vec<String> = files
        .iter()
        .map(|file| format!("{prefix}/{}", file.path))
        .collect();
    let members: Vec<(&str, &[u8], u32)> = files
        .iter()
        .zip(&names)
        .map(|(file, name)| (name.as_str(), file.data.as_slice(), file.mode))
        .collect();
    dx_deploy_tools::archive_tree(&members, dst).map_err(|source| PathIoError::Write {
        path: dst.to_path_buf(),
        source,
    })?;
    let digest = hash_file(dst)?;
    let integrity = bcr_integrity_of_digest(&digest)?;
    Ok(SourceArchive { digest, integrity })
}

#[inline]
pub fn source_archive_error(
    archive: &Path,
    repo: &Path,
    candidate: &Candidate,
    overrides: Overrides<'_>,
) -> Result<(), CandidateError> {
    let prefix = format!("{}/", candidate.strip_prefix());
    let swapped: BTreeMap<&str, &[u8]> = overrides.iter().copied().collect();
    let mut want: BTreeMap<String, (u32, String)> = commit_tree(repo, candidate)?
        .into_iter()
        .map(|file| {
            let data = swapped
                .get(file.path.as_str())
                .copied()
                .unwrap_or(file.data.as_slice());
            (
                format!("{prefix}{}", file.path),
                (file.mode, dx_digest::sha256_hex(data)),
            )
        })
        .collect();
    if let Some(path) = swapped
        .keys()
        .find(|path| !want.contains_key(&format!("{prefix}{path}")))
    {
        return Err(no_override(path));
    }
    let listing =
        dx_deploy_tools::archive_listing(archive).map_err(|source| PathIoError::Read {
            path: archive.to_path_buf(),
            source,
        })?;
    for (name, mode, digest) in listing {
        if !name.starts_with(&prefix) {
            return Err(CandidateError::OutsidePrefix { name, prefix });
        }
        let Some((want_mode, want_digest)) = want.remove(&name) else {
            return Err(CandidateError::ExtraMember { name });
        };
        if mode != want_mode {
            return Err(CandidateError::MemberMode {
                name,
                mode,
                want: want_mode,
            });
        }
        if digest != want_digest {
            return Err(CandidateError::MemberDiffers {
                name,
                commit: candidate.commit().to_owned(),
            });
        }
    }
    want.into_keys()
        .next()
        .map_or(Ok(()), |name| Err(CandidateError::DroppedMember { name }))
}

#[must_use]
#[inline]
pub fn release_source_name(candidate: &Candidate) -> String {
    format!("{BCR_WANT_MODULE}-{}.tar.gz", candidate.version())
}

fn conflicting_output_error(path: &Path, bytes: &[u8]) -> Result<(), CandidateError> {
    match fs::read(path) {
        Ok(existing) if existing == bytes => Ok(()),
        Ok(_) => Err(CandidateError::Immutable {
            path: path.to_path_buf(),
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(PathIoError::Read {
            path: path.to_path_buf(),
            source,
        }
        .into()),
    }
}

#[inline]
pub fn write_release_source(
    repo: &Path,
    candidate: &Candidate,
    out_dir: &Path,
    overrides: Overrides<'_>,
) -> Result<SourceArchive, CandidateError> {
    if !out_dir.is_absolute() {
        return Err(CandidateError::OutputDirRelative {
            path: out_dir.to_path_buf(),
        });
    }
    path_io::create_dir_all(out_dir)?;
    let name = release_source_name(candidate);
    let staged = out_dir.join(format!(".{name}.staging"));
    let staged_json = out_dir.join(".source.json.staging");
    let result = stage_release_source(repo, candidate, &name, &staged, &staged_json, overrides);
    dx_atomic_fs::discard_file(&staged);
    dx_atomic_fs::discard_file(&staged_json);
    let (built, outputs) = result?;
    for (file, bytes) in &outputs {
        conflicting_output_error(&out_dir.join(file), bytes)?;
    }
    for (file, bytes) in &outputs {
        let path = out_dir.join(file);
        fs::write(&path, bytes).map_err(|source| PathIoError::Write { path, source })?;
    }
    Ok(built)
}

fn stage_release_source(
    repo: &Path,
    candidate: &Candidate,
    name: &str,
    staged: &Path,
    staged_json: &Path,
    overrides: Overrides<'_>,
) -> Result<StagedOutputs, CandidateError> {
    let built = build_source_archive(repo, candidate, staged, overrides)?;
    source_archive_error(staged, repo, candidate, overrides)?;
    let module_text = commit_module_file(repo, candidate)?;
    module_version_error(&module_text, candidate.version())?;
    root_only_override_error(&module_text)?;
    let archive = path_io::read(staged)?;
    let sidecar = format!("{}  {name}\n", built.digest).into_bytes();
    let integrity = write_bcr_source_for_archive(staged_json, candidate.version(), staged)
        .map_err(CandidateError::SourceJsonWrite)?;
    if integrity != built.integrity {
        return Err(CandidateError::IntegrityDiffers);
    }
    let json = path_io::read(staged_json)?;
    let json_text = String::from_utf8(json.clone()).map_err(CandidateError::SourceJsonNotUtf8)?;
    bcr_candidate_error(
        &json_text,
        BCR_WANT_MODULE,
        candidate.version(),
        &built.digest,
    )?;
    let outputs = vec![
        (name.to_owned(), archive),
        (format!("{name}.sha256"), sidecar),
        ("source.json".to_owned(), json),
    ];
    Ok((built, outputs))
}

fn commit_module_file(repo: &Path, candidate: &Candidate) -> Result<String, CandidateError> {
    git_read(
        repo,
        &["show", &format!("{}:MODULE.bazel", candidate.commit())],
    )
    .map_err(CandidateError::Git)
}
