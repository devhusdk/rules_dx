mod archive;
mod error;
mod git;
mod module_file;
mod registry;
#[cfg(test)]
mod tests;
mod tree;

pub use archive::{
    build_source_archive, release_source_name, source_archive_error, write_release_source,
};
pub use error::{CandidateError, GitError};
pub use git::{ls_remote_output, read_git_state, remote_tag_commit};
pub use module_file::{call_end, candidate_module_file, string_fields};
pub use registry::stage_local_registry;

use crate::{
    BCR_WANT_MODULE, RELEASE_REMOTE, bcr_candidate_version_error, bcr_source_url, bcr_strip_prefix,
};

pub const PINS_PATH: &str = "cli/prebuilt/pins.bzl";

pub const RUNTIMES_PATH: &str = "cc/llvm/runtimes_prebuilt.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    commit: String,
    version: String,
}

impl Candidate {
    #[must_use]
    #[inline]
    pub fn commit(&self) -> &str {
        &self.commit
    }

    #[must_use]
    fn ls_remote_patterns(&self) -> [String; 2] {
        let reference = self.reference();
        let peeled = format!("{reference}^{{}}");
        [reference, peeled]
    }

    #[inline]
    pub fn new(version: &str, commit: &str) -> Result<Self, CandidateError> {
        bcr_candidate_version_error(version)?;
        if !dx_digest::is_lower_hex(commit, 20) {
            return Err(CandidateError::InvalidCommit {
                commit: commit.to_owned(),
            });
        }
        Ok(Self {
            version: version.to_owned(),
            commit: commit.to_owned(),
        })
    }

    #[must_use]
    #[inline]
    pub fn reference(&self) -> String {
        format!("refs/tags/{}", self.tag())
    }

    #[must_use]
    #[inline]
    pub const fn remote(&self) -> &'static str {
        RELEASE_REMOTE
    }

    #[must_use]
    #[inline]
    pub fn strip_prefix(&self) -> String {
        bcr_strip_prefix(BCR_WANT_MODULE, &self.version)
    }

    #[must_use]
    #[inline]
    pub fn tag(&self) -> String {
        format!("v{}", self.version)
    }

    #[must_use]
    #[inline]
    pub fn url(&self) -> String {
        bcr_source_url(BCR_WANT_MODULE, &self.version)
    }

    #[must_use]
    #[inline]
    pub fn version(&self) -> &str {
        &self.version
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourceArchive {
    pub digest: String,
    pub integrity: String,
}

pub type Overrides<'overrides> = &'overrides [(&'overrides str, &'overrides [u8])];

type StagedOutputs = (SourceArchive, Vec<(String, Vec<u8>)>);
