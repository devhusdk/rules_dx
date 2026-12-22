use super::archive::hash_file;
use super::module_file::candidate_named_module_file;
use super::{Candidate, CandidateError};
use crate::{
    BCR_WANT_MODULE, RELEASE_REPOSITORY, bcr_candidate_error, pretty_json,
    render_bcr_source_for_digest,
};
use dx_atomic_fs::path_io::{self, PathIoError};
use std::fs;
use std::path::{Path, PathBuf};

#[must_use]
#[inline]
pub fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    }
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), CandidateError> {
    if let Some(parent) = path.parent() {
        path_io::create_dir_all(parent)?;
    }
    fs::write(path, bytes).map_err(|source| {
        PathIoError::Write {
            path: path.to_path_buf(),
            source,
        }
        .into()
    })
}

#[inline]
pub fn stage_local_registry(
    dir: &Path,
    candidate: &Candidate,
    archive: &Path,
) -> Result<PathBuf, CandidateError> {
    if !dir.is_absolute() {
        return Err(CandidateError::RegistryDirRelative {
            path: dir.to_path_buf(),
        });
    }
    let digest = hash_file(archive)?;
    let version = candidate.version();
    let mirror = dir.join("mirror");
    write_file(
        &dir.join("bazel_registry.json"),
        pretty_json(&serde_json::json!({
            "mirrors": [format!("{}/", file_url(&mirror))],
        }))
        .map_err(CandidateError::Render)?
        .as_bytes(),
    )?;
    let prefix = candidate.strip_prefix();
    let listing =
        dx_deploy_tools::archive_listing(archive).map_err(|source| PathIoError::List {
            path: archive.to_path_buf(),
            source,
        })?;
    let module_path = format!("{prefix}/MODULE.bazel");
    if !listing.iter().any(|(path, _, _)| path == &module_path) {
        return Err(CandidateError::MemberMissing {
            member: module_path,
        });
    }
    let bytes = dx_deploy_tools::archive_read_member(archive, &module_path).map_err(|source| {
        CandidateError::MemberRead {
            member: module_path.clone(),
            source,
        }
    })?;
    let text = String::from_utf8(bytes).map_err(|source| CandidateError::MemberNotUtf8 {
        member: module_path.clone(),
        source,
    })?;
    let module_file = candidate_named_module_file(&text, version, BCR_WANT_MODULE)?;
    let module_dir = dir.join("modules").join(BCR_WANT_MODULE);
    write_file(
        &module_dir.join("metadata.json"),
        pretty_json(&serde_json::json!({
            "homepage": RELEASE_REPOSITORY,
            "maintainers": [],
            "repository": [RELEASE_REPOSITORY.replace("https://github.com/", "github:")],
            "versions": [version],
            "yanked_versions": {},
        }))
        .map_err(CandidateError::Render)?
        .as_bytes(),
    )?;
    write_file(
        &module_dir.join(version).join("MODULE.bazel"),
        module_file.as_bytes(),
    )?;
    let source = render_bcr_source_for_digest(BCR_WANT_MODULE, version, &digest)?;
    let source_path = module_dir.join(version).join("source.json");
    write_file(&source_path, source.as_bytes())?;
    let staged = path_io::read_to_string(&source_path)?;
    bcr_candidate_error(&staged, BCR_WANT_MODULE, version, &digest)?;
    let url = candidate.url();
    let Some(relative) = url.strip_prefix("https://") else {
        return Err(CandidateError::NotHttps { url });
    };
    let mirrored = mirror.join(relative);
    let archive_bytes = path_io::read(archive)?;
    write_file(&mirrored, &archive_bytes)?;
    let mirrored_digest = hash_file(&mirrored)?;
    if mirrored_digest != digest {
        return Err(CandidateError::MirrorDigest {
            path: mirrored,
            have: mirrored_digest,
            want: digest,
        });
    }
    Ok(dir.to_path_buf())
}
