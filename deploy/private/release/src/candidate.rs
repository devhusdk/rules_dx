//! Release candidate archives, local registries and git state.

extern crate alloc;

use crate::{
    BCR_WANT_MODULE, BcrError, GitState, RELEASE_REMOTE, RELEASE_REPOSITORY, bcr_candidate_error,
    bcr_candidate_version_error, bcr_integrity_of_digest, bcr_source_url, bcr_strip_prefix,
    modules::{ModuleError, module_version_error, root_only_override_error},
    pretty_json, render_bcr_source_for_digest, write_bcr_source_for_archive,
};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::FromUtf8Error;
use core::error::Error;
use core::fmt;
use core::num::ParseIntError;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_fingerprint::FingerprintError;
use dx_process_core::capture::{
    self, Captured, DEFAULT_TIMEOUT, RunError, run_captured, run_captured_with_input,
};
use std::fs;
use std::io::{self, BufRead, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

const READ_CONFIG: [&str; 4] = ["-c", "core.autocrlf=false", "-c", "core.eol=lf"];

const NOT_SHIPPED_DIRS: [&str; 3] = [".github/", "docs/", "examples/"];

const E2E_DIR: &str = "e2e/";

const E2E_GENERATED: [&str; 2] = [".dx/", "third_party/rules_dx/"];

const FILTER_ATTRS: [&str; 4] = ["eol", "filter", "ident", "working-tree-encoding"];

/// Repository path of the prebuilt pins file.
pub const PINS_PATH: &str = "cli/prebuilt/pins.bzl";

/// Repository path of the prebuilt runtimes file.
pub const RUNTIMES_PATH: &str = "cc/llvm/runtimes_prebuilt.json";

const LOCAL_TAG_FORMAT: &str = "--format=%(refname) %(objectname) %(*objectname)";

/// A release version pinned to one commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    commit: String,
    version: String,
}

impl Candidate {
    /// The full commit SHA.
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

    /// Pins a version to a commit.
    ///
    /// # Errors
    ///
    /// Returns an error if the version is unpublishable or the commit is not a full SHA.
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

    /// The full tag reference.
    #[must_use]
    #[inline]
    pub fn reference(&self) -> String {
        format!("refs/tags/{}", self.tag())
    }

    /// The release repository remote.
    #[must_use]
    #[inline]
    pub const fn remote(&self) -> &'static str {
        RELEASE_REMOTE
    }

    /// The archive strip prefix.
    #[must_use]
    #[inline]
    pub fn strip_prefix(&self) -> String {
        bcr_strip_prefix(BCR_WANT_MODULE, &self.version)
    }

    /// The git tag name.
    #[must_use]
    #[inline]
    pub fn tag(&self) -> String {
        format!("v{}", self.version)
    }

    /// The release asset URL.
    #[must_use]
    #[inline]
    pub fn url(&self) -> String {
        bcr_source_url(BCR_WANT_MODULE, &self.version)
    }

    /// The release version.
    #[must_use]
    #[inline]
    pub fn version(&self) -> &str {
        &self.version
    }
}

/// A built source archive.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourceArchive {
    /// SHA-256 of the archive.
    pub digest: String,
    /// Subresource integrity string of the archive.
    pub integrity: String,
}

/// A failed git command.
#[derive(Debug)]
#[non_exhaustive]
pub enum GitError {
    /// Exit.
    Exit {
        /// The git command line.
        command: String,
        /// The failure detail.
        detail: String,
    },
    /// Not utf8.
    NotUtf8 {
        /// The git command line.
        command: String,
        /// The underlying error.
        source: FromUtf8Error,
    },
    /// Run.
    Run {
        /// The git command line.
        command: String,
        /// The underlying error.
        source: RunError,
    },
}

impl fmt::Display for GitError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Exit {
                ref command,
                ref detail,
            } => write!(f, "{command} failed: {detail}"),
            Self::NotUtf8 { ref command, .. } => write!(f, "{command} printed non-UTF-8 output"),
            Self::Run {
                ref command,
                ref source,
            } => write!(f, "{command} failed: {source}"),
        }
    }
}

impl Error for GitError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn description(&self) -> &'static str {
        "description() is deprecated; use Display"
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Run { ref source, .. } => Some(source),
            Self::NotUtf8 { ref source, .. } => Some(source),
            Self::Exit { .. } => None,
        }
    }
}

/// A failure building, checking or reading a release candidate.
#[derive(Debug)]
#[non_exhaustive]
pub enum CandidateError {
    /// Ambiguous for each ref.
    AmbiguousForEachRef {
        /// The git reference.
        reference: String,
    },
    /// Ambiguous ls remote.
    AmbiguousLsRemote {
        /// The git reference.
        reference: String,
    },
    /// Bad head.
    BadHead {
        /// The HEAD value.
        head: String,
    },
    /// Bad header.
    BadHeader {
        /// The header line.
        header: String,
        /// The path.
        path: String,
    },
    /// Bad size.
    BadSize {
        /// The header line.
        header: String,
        /// The underlying error.
        source: ParseIntError,
    },
    /// Batch read.
    BatchRead(io::Error),
    /// Bcr.
    Bcr(BcrError),
    /// Blob missing.
    BlobMissing {
        /// The commit SHA.
        commit: String,
        /// The path.
        path: String,
    },
    /// Commit missing.
    CommitMissing {
        /// The commit SHA.
        commit: String,
        /// The repository path.
        repo: PathBuf,
        /// The underlying error.
        source: Box<GitError>,
    },
    /// Commit resolves.
    CommitResolves {
        /// The commit SHA.
        commit: String,
        /// The resolved value.
        resolved: String,
        /// The repository path.
        repo: PathBuf,
    },
    /// Committed generated.
    CommittedGenerated {
        /// The path.
        path: String,
    },
    /// Consumer not wired.
    ConsumerNotWired {
        /// The failure detail.
        detail: String,
    },
    /// Dropped member.
    DroppedMember {
        /// The member name.
        name: String,
    },
    /// Empty tree.
    EmptyTree {
        /// The commit SHA.
        commit: String,
    },
    /// Extra member.
    ExtraMember {
        /// The member name.
        name: String,
    },
    /// Git.
    Git(GitError),
    /// Git state.
    GitState(GitError),
    /// Hash.
    Hash {
        /// The path.
        path: PathBuf,
        /// The underlying error.
        source: io::Error,
    },
    /// Immutable.
    Immutable {
        /// The path.
        path: PathBuf,
    },
    /// Integrity differs.
    IntegrityDiffers,
    /// Invalid commit.
    InvalidCommit {
        /// The commit SHA.
        commit: String,
    },
    /// Io.
    Io(PathIoError),
    /// Malformed for each ref.
    MalformedForEachRef {
        /// The output line.
        line: String,
    },
    /// Malformed ls remote.
    MalformedLsRemote {
        /// The output line.
        line: String,
    },
    /// Malformed tree record.
    MalformedTreeRecord {
        /// The record.
        record: String,
    },
    /// Member differs.
    MemberDiffers {
        /// The member name.
        name: String,
        /// The commit SHA.
        commit: String,
    },
    /// Member missing.
    MemberMissing {
        /// The member name.
        member: String,
    },
    /// Member mode.
    MemberMode {
        /// The member name.
        name: String,
        /// The file mode.
        mode: u32,
        /// The expected value.
        want: u32,
    },
    /// Member not utf8.
    MemberNotUtf8 {
        /// The member name.
        member: String,
        /// The underlying error.
        source: FromUtf8Error,
    },
    /// Member read.
    MemberRead {
        /// The member name.
        member: String,
        /// The underlying error.
        source: io::Error,
    },
    /// Mirror digest.
    MirrorDigest {
        /// The path.
        path: PathBuf,
        /// The actual value.
        have: String,
        /// The expected value.
        want: String,
    },
    /// Module.
    Module(ModuleError),
    /// Module calls.
    ModuleCalls {
        /// The count.
        count: usize,
    },
    /// Module name.
    ModuleName {
        /// The names found.
        named: Vec<String>,
        /// The expected value.
        want: String,
    },
    /// Module not closed.
    ModuleNotClosed,
    /// Newline in path.
    NewlineInPath {
        /// The path.
        path: String,
    },
    /// No override.
    NoOverride {
        /// The path.
        path: String,
    },
    /// No remote tag.
    NoRemoteTag {
        /// The tag name.
        tag: String,
    },
    /// Not https.
    NotHttps {
        /// The URL.
        url: String,
    },
    /// Not regular file.
    NotRegularFile {
        /// The path.
        path: String,
        /// The git object kind.
        kind: String,
        /// The file mode.
        mode: String,
    },
    /// Output dir relative.
    OutputDirRelative {
        /// The path.
        path: PathBuf,
    },
    /// Outside prefix.
    OutsidePrefix {
        /// The member name.
        name: String,
        /// The strip prefix.
        prefix: String,
    },
    /// Registry dir relative.
    RegistryDirRelative {
        /// The path.
        path: PathBuf,
    },
    /// Render.
    Render(FingerprintError),
    /// Scratch dir.
    ScratchDir(io::Error),
    /// Short read.
    ShortRead {
        /// The path.
        path: String,
        /// The underlying error.
        source: io::Error,
    },
    /// Size mismatch.
    SizeMismatch {
        /// The path.
        path: String,
    },
    /// Source json not utf8.
    SourceJsonNotUtf8(FromUtf8Error),
    /// Source json write.
    SourceJsonWrite(BcrError),
    /// Version fields.
    VersionFields {
        /// The count.
        count: usize,
    },
    /// Version out of range.
    VersionOutOfRange,
}

impl fmt::Display for CandidateError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Io(ref source) => write!(f, "candidate: {source}"),
            Self::Git(ref source) => write!(f, "candidate: {source}"),
            Self::GitState(ref source) => write!(f, "release: cannot read git state: {source}"),
            Self::Hash {
                ref path,
                ref source,
            } => {
                write!(f, "candidate: cannot hash {}: {source}", path.display())
            }
            Self::Bcr(ref source) => source.fmt(f),
            Self::Module(ref source) => source.fmt(f),
            Self::Render(ref source) => write!(f, "cannot render JSON: {source}"),
            Self::InvalidCommit { ref commit } => write!(
                f,
                "candidate: invalid commit \"{commit}\": want a full 40-char lowercase SHA"
            ),
            Self::CommitMissing {
                ref commit,
                ref repo,
                ref source,
            } => write!(
                f,
                "candidate: commit {commit} is not in {}: {source}",
                repo.display()
            ),
            Self::CommitResolves {
                ref commit,
                ref resolved,
                ref repo,
            } => write!(
                f,
                "candidate: commit {commit} resolves to \"{resolved}\" in {}",
                repo.display()
            ),
            Self::MalformedTreeRecord { ref record } => {
                write!(f, "candidate: malformed git ls-tree record \"{record}\"")
            }
            Self::NotRegularFile {
                ref path,
                ref kind,
                ref mode,
            } => write!(
                f,
                "candidate: {path} is a {kind} with mode {mode}; only regular files are archived"
            ),
            Self::NewlineInPath { ref path } => {
                write!(f, "candidate: path \"{path}\" contains a newline")
            }
            Self::EmptyTree { ref commit } => {
                write!(f, "candidate: commit {commit} has an empty tree")
            }
            Self::CommittedGenerated { ref path } => write!(
                f,
                "candidate: {path} is committed, but the candidate generates it; remove it from the commit"
            ),
            Self::ConsumerNotWired { ref detail } => write!(
                f,
                "candidate: cannot generate the {E2E_DIR} dx files: {detail}"
            ),
            Self::ScratchDir(ref source) => write!(f, "candidate: create scratch dir: {source}"),
            Self::BatchRead(_)
            | Self::BlobMissing { .. }
            | Self::BadSize { .. }
            | Self::BadHeader { .. }
            | Self::ShortRead { .. }
            | Self::SizeMismatch { .. }
            | Self::NoOverride { .. }
            | Self::OutsidePrefix { .. }
            | Self::ExtraMember { .. }
            | Self::MemberMode { .. }
            | Self::MemberDiffers { .. }
            | Self::DroppedMember { .. }
            | Self::Immutable { .. }
            | Self::IntegrityDiffers
            | Self::OutputDirRelative { .. }
            | Self::SourceJsonWrite(_)
            | Self::SourceJsonNotUtf8(_)
            | Self::ModuleCalls { .. }
            | Self::ModuleNotClosed
            | Self::ModuleName { .. }
            | Self::VersionFields { .. }
            | Self::VersionOutOfRange
            | Self::RegistryDirRelative { .. }
            | Self::MemberMissing { .. }
            | Self::MemberRead { .. }
            | Self::MemberNotUtf8 { .. }
            | Self::NotHttps { .. }
            | Self::MirrorDigest { .. }
            | Self::MalformedLsRemote { .. }
            | Self::AmbiguousLsRemote { .. }
            | Self::NoRemoteTag { .. }
            | Self::MalformedForEachRef { .. }
            | Self::AmbiguousForEachRef { .. }
            | Self::BadHead { .. } => self.fmt_archive(f),
        }
    }
}

impl CandidateError {
    fn fmt_archive(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::BatchRead(ref source) => {
                write!(formatter, "candidate: git cat-file output: {source}")
            }
            Self::BlobMissing {
                ref commit,
                ref path,
            } => {
                write!(
                    formatter,
                    "candidate: git cat-file: {commit}:{path} is missing"
                )
            }
            Self::BadSize { ref header, .. } => {
                write!(
                    formatter,
                    "candidate: git cat-file bad size line \"{header}\""
                )
            }
            Self::BadHeader {
                ref header,
                ref path,
            } => {
                write!(
                    formatter,
                    "candidate: git cat-file bad header \"{header}\" for {path}"
                )
            }
            Self::ShortRead {
                ref path,
                ref source,
            } => {
                write!(
                    formatter,
                    "candidate: git cat-file short read for {path}: {source}"
                )
            }
            Self::SizeMismatch { ref path } => {
                write!(
                    formatter,
                    "candidate: git cat-file size mismatch for {path}"
                )
            }
            Self::NoOverride { ref path } => write!(formatter, "candidate: commit has no {path}"),
            Self::OutsidePrefix {
                ref name,
                ref prefix,
            } => write!(
                formatter,
                "candidate: archive member {name} is outside strip prefix {prefix}"
            ),
            Self::ExtraMember { ref name } => {
                write!(formatter, "candidate: archive has extra member {name}")
            }
            Self::MemberMode {
                ref name,
                ref mode,
                ref want,
            } => write!(
                formatter,
                "candidate: archive member {name} has mode {mode:o}, want {want:o}"
            ),
            Self::MemberDiffers {
                ref name,
                ref commit,
            } => write!(
                formatter,
                "candidate: archive member {name} differs from commit {commit}"
            ),
            Self::DroppedMember { ref name } => {
                write!(formatter, "candidate: archive drops member {name}")
            }
            Self::Immutable { ref path } => write!(
                formatter,
                "candidate: {} already exists with different bytes (release assets are immutable)",
                path.display()
            ),
            Self::OutputDirRelative { ref path } => write!(
                formatter,
                "candidate: output directory {} must be absolute",
                path.display()
            ),
            Self::SourceJsonWrite(ref source) => {
                write!(formatter, "candidate: cannot write source.json: {source}")
            }
            Self::IntegrityDiffers => {
                formatter.write_str("candidate: source.json integrity differs from the archive")
            }
            Self::SourceJsonNotUtf8(ref source) => {
                write!(formatter, "candidate: source.json is not UTF-8: {source}")
            }
            Self::ModuleCalls { .. }
            | Self::ModuleNotClosed
            | Self::ModuleName { .. }
            | Self::VersionFields { .. }
            | Self::VersionOutOfRange
            | Self::RegistryDirRelative { .. }
            | Self::MemberMissing { .. }
            | Self::MemberRead { .. }
            | Self::MemberNotUtf8 { .. }
            | Self::NotHttps { .. }
            | Self::MirrorDigest { .. }
            | Self::MalformedLsRemote { .. }
            | Self::AmbiguousLsRemote { .. }
            | Self::NoRemoteTag { .. }
            | Self::MalformedForEachRef { .. }
            | Self::AmbiguousForEachRef { .. }
            | Self::BadHead { .. } => self.fmt_registry(formatter),
            Self::Io(_)
            | Self::Git(_)
            | Self::GitState(_)
            | Self::Hash { .. }
            | Self::Bcr(_)
            | Self::Module(_)
            | Self::Render(_)
            | Self::InvalidCommit { .. }
            | Self::CommitMissing { .. }
            | Self::CommitResolves { .. }
            | Self::MalformedTreeRecord { .. }
            | Self::NotRegularFile { .. }
            | Self::NewlineInPath { .. }
            | Self::EmptyTree { .. }
            | Self::CommittedGenerated { .. }
            | Self::ConsumerNotWired { .. }
            | Self::ScratchDir(_) => fmt::Display::fmt(self, formatter),
        }
    }

    fn fmt_registry(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::ModuleCalls { ref count } => write!(
                formatter,
                "candidate: MODULE.bazel has {count} module() calls, want exactly one"
            ),
            Self::ModuleNotClosed => {
                formatter.write_str("candidate: MODULE.bazel module() call is not closed")
            }
            Self::ModuleName {
                ref named,
                ref want,
            } => {
                let listed = named
                    .iter()
                    .map(|name| format!("\"{name}\""))
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(
                    formatter,
                    "candidate: MODULE.bazel module() name is [{listed}], want [\"{want}\"]"
                )
            }
            Self::VersionFields { ref count } => write!(
                formatter,
                "candidate: MODULE.bazel module() has {count} version fields, want exactly one"
            ),
            Self::VersionOutOfRange => formatter
                .write_str("candidate: MODULE.bazel module() version field is out of range"),
            Self::RegistryDirRelative { ref path } => write!(
                formatter,
                "candidate: registry dir {} must be absolute",
                path.display()
            ),
            Self::MemberMissing { ref member } => {
                write!(formatter, "candidate: cannot read {member}")
            }
            Self::MemberRead {
                ref member,
                ref source,
            } => {
                write!(formatter, "candidate: cannot read {member}: {source}")
            }
            Self::MemberNotUtf8 { ref member, .. } => {
                write!(formatter, "candidate: {member} is not UTF-8")
            }
            Self::NotHttps { ref url } => write!(formatter, "candidate: url {url} is not https"),
            Self::MirrorDigest {
                ref path,
                ref have,
                ref want,
            } => write!(
                formatter,
                "candidate: mirrored archive {} has sha256 {have}, want {want}",
                path.display()
            ),
            Self::MalformedLsRemote { ref line } => {
                write!(
                    formatter,
                    "release: malformed git ls-remote line \"{line}\""
                )
            }
            Self::AmbiguousLsRemote { ref reference } => write!(
                formatter,
                "release: ambiguous git ls-remote output: {reference} listed twice"
            ),
            Self::NoRemoteTag { ref tag } => write!(formatter, "release: remote has no tag {tag}"),
            Self::MalformedForEachRef { ref line } => {
                write!(
                    formatter,
                    "release: malformed git for-each-ref line \"{line}\""
                )
            }
            Self::AmbiguousForEachRef { ref reference } => write!(
                formatter,
                "release: ambiguous git for-each-ref output: {reference} listed twice"
            ),
            Self::BadHead { ref head } => {
                write!(
                    formatter,
                    "release: cannot read git state: HEAD is \"{head}\""
                )
            }
            Self::BatchRead(_)
            | Self::BlobMissing { .. }
            | Self::BadSize { .. }
            | Self::BadHeader { .. }
            | Self::ShortRead { .. }
            | Self::SizeMismatch { .. }
            | Self::NoOverride { .. }
            | Self::OutsidePrefix { .. }
            | Self::ExtraMember { .. }
            | Self::MemberMode { .. }
            | Self::MemberDiffers { .. }
            | Self::DroppedMember { .. }
            | Self::Immutable { .. }
            | Self::IntegrityDiffers
            | Self::OutputDirRelative { .. }
            | Self::SourceJsonWrite(_)
            | Self::SourceJsonNotUtf8(_) => self.fmt_archive(formatter),
            Self::Io(_)
            | Self::Git(_)
            | Self::GitState(_)
            | Self::Hash { .. }
            | Self::Bcr(_)
            | Self::Module(_)
            | Self::Render(_)
            | Self::InvalidCommit { .. }
            | Self::CommitMissing { .. }
            | Self::CommitResolves { .. }
            | Self::MalformedTreeRecord { .. }
            | Self::NotRegularFile { .. }
            | Self::NewlineInPath { .. }
            | Self::EmptyTree { .. }
            | Self::CommittedGenerated { .. }
            | Self::ConsumerNotWired { .. }
            | Self::ScratchDir(_) => fmt::Display::fmt(self, formatter),
        }
    }
}

impl Error for CandidateError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn description(&self) -> &'static str {
        "description() is deprecated; use Display"
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Io(ref source) => Some(source),
            Self::Git(ref source) | Self::GitState(ref source) => Some(source),
            Self::CommitMissing { ref source, .. } => Some(source.as_ref()),
            Self::Hash { ref source, .. }
            | Self::ShortRead { ref source, .. }
            | Self::MemberRead { ref source, .. }
            | Self::ScratchDir(ref source)
            | Self::BatchRead(ref source) => Some(source),
            Self::BadSize { ref source, .. } => Some(source),
            Self::SourceJsonNotUtf8(ref source) | Self::MemberNotUtf8 { ref source, .. } => {
                Some(source)
            }
            Self::Bcr(ref source) | Self::SourceJsonWrite(ref source) => Some(source),
            Self::Module(ref source) => Some(source),
            Self::Render(ref source) => Some(source),
            Self::InvalidCommit { .. }
            | Self::CommitResolves { .. }
            | Self::MalformedTreeRecord { .. }
            | Self::NotRegularFile { .. }
            | Self::NewlineInPath { .. }
            | Self::EmptyTree { .. }
            | Self::CommittedGenerated { .. }
            | Self::ConsumerNotWired { .. }
            | Self::BlobMissing { .. }
            | Self::BadHeader { .. }
            | Self::SizeMismatch { .. }
            | Self::NoOverride { .. }
            | Self::OutsidePrefix { .. }
            | Self::ExtraMember { .. }
            | Self::MemberMode { .. }
            | Self::MemberDiffers { .. }
            | Self::DroppedMember { .. }
            | Self::Immutable { .. }
            | Self::OutputDirRelative { .. }
            | Self::IntegrityDiffers
            | Self::ModuleCalls { .. }
            | Self::ModuleNotClosed
            | Self::ModuleName { .. }
            | Self::VersionFields { .. }
            | Self::VersionOutOfRange
            | Self::RegistryDirRelative { .. }
            | Self::MemberMissing { .. }
            | Self::NotHttps { .. }
            | Self::MirrorDigest { .. }
            | Self::MalformedLsRemote { .. }
            | Self::AmbiguousLsRemote { .. }
            | Self::NoRemoteTag { .. }
            | Self::MalformedForEachRef { .. }
            | Self::AmbiguousForEachRef { .. }
            | Self::BadHead { .. } => None,
        }
    }
}

impl From<BcrError> for CandidateError {
    #[inline]
    fn from(source: BcrError) -> Self {
        Self::Bcr(source)
    }
}

impl From<ModuleError> for CandidateError {
    #[inline]
    fn from(source: ModuleError) -> Self {
        Self::Module(source)
    }
}

impl From<PathIoError> for CandidateError {
    #[inline]
    fn from(source: PathIoError) -> Self {
        Self::Io(source)
    }
}

struct TreeFile {
    data: Vec<u8>,
    mode: u32,
    path: String,
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        dx_atomic_fs::discard_dir(&self.0);
    }
}

struct CommitIndex {
    dir: PathBuf,
    index: PathBuf,
    out: PathBuf,
    tree: PathBuf,
}

impl CommitIndex {
    fn new(repo: &Path, commit: &str) -> Result<Self, CandidateError> {
        let dir = dx_deploy_tools::tempfile_stage_dir(&format!("dx-candidate-{commit}-"))
            .map_err(CandidateError::ScratchDir)?;
        let scratch = Self {
            index: dir.join("index"),
            tree: dir.join("tree"),
            out: dir.join("out"),
            dir,
        };
        for path in [&scratch.tree, &scratch.out] {
            path_io::create_dir_all(path)?;
        }
        scratch.pipe(repo, &["read-tree", commit], &[], |_| Ok(()))?;
        Ok(scratch)
    }

    fn pipe<T>(
        &self,
        repo: &Path,
        args: &[&str],
        input: &[u8],
        read: impl FnOnce(&[u8]) -> Result<T, CandidateError>,
    ) -> Result<T, CandidateError> {
        let work_tree = format!("--work-tree={}", self.tree.display());
        let mut full = vec![work_tree.as_str()];
        full.extend_from_slice(&READ_CONFIG);
        full.extend_from_slice(args);
        git_run(
            capture::git(repo)
                .env("GIT_INDEX_FILE", &self.index)
                .args(&full),
            &full,
            input,
            read,
        )
    }
}

impl Drop for CommitIndex {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.dir) {
            drop(writeln!(
                io::stderr(),
                "candidate: remove {}: {error}",
                self.dir.display()
            ));
        }
    }
}

/// Replacement file contents keyed by repository path.
pub type Overrides<'overrides> = &'overrides [(&'overrides str, &'overrides [u8])];

type StagedOutputs = (SourceArchive, Vec<(String, Vec<u8>)>);

fn hash_file(path: &Path) -> Result<String, CandidateError> {
    dx_digest::sha256_file_hex(path).map_err(|source| CandidateError::Hash {
        path: path.to_path_buf(),
        source,
    })
}

fn git_output_of(args: &[&str], output: Result<Captured, RunError>) -> Result<String, GitError> {
    let command = format!("git {}", args.join(" "));
    match output {
        Ok(out) if out.success() => {
            String::from_utf8(out.stdout).map_err(|source| GitError::NotUtf8 { command, source })
        }
        Ok(out) => {
            let stderr = out.stderr_text();
            let detail = if stderr.is_empty() {
                out.code.map_or_else(
                    || "terminated by signal".to_owned(),
                    |code| format!("exit status: {code}"),
                )
            } else {
                stderr
            };
            Err(GitError::Exit { command, detail })
        }
        Err(source) => Err(GitError::Run { command, source }),
    }
}

fn git_in(dir: Option<&Path>, args: &[&str]) -> Result<String, GitError> {
    let repo = dir.unwrap_or_else(|| Path::new("."));
    git_output_of(
        args,
        run_captured(capture::git(repo).args(args), DEFAULT_TIMEOUT),
    )
}

/// The `git ls-remote` output for the candidate tag.
///
/// # Errors
///
/// Returns an error if git cannot reach the remote.
#[inline]
pub fn ls_remote_output(
    dir: Option<&Path>,
    remote: &str,
    candidate: &Candidate,
) -> Result<String, GitError> {
    let [reference, peeled] = candidate.ls_remote_patterns();
    git_in(dir, &["ls-remote", "--tags", remote, &reference, &peeled])
}

fn git_read(repo: &Path, args: &[&str]) -> Result<String, GitError> {
    let mut full: Vec<&str> = READ_CONFIG.to_vec();
    full.extend_from_slice(args);
    git_in(Some(repo), &full)
}

fn e2e_generated(path: &str) -> bool {
    path.strip_prefix(E2E_DIR)
        .is_some_and(|rel| E2E_GENERATED.iter().any(|dir| rel.starts_with(dir)))
}

#[must_use]
fn is_shipped(path: &str) -> bool {
    path != "MODULE.bazel.lock"
        && !NOT_SHIPPED_DIRS
            .iter()
            .any(|prefix| path.starts_with(prefix))
        && !path.split('/').any(|part| part == "testdata")
}

fn commit_tree(repo: &Path, candidate: &Candidate) -> Result<Vec<TreeFile>, CandidateError> {
    let commit = candidate.commit();
    let resolved = git_read(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{commit}^{{commit}}"),
        ],
    )
    .map_err(|source| CandidateError::CommitMissing {
        commit: commit.to_owned(),
        repo: repo.to_path_buf(),
        source: Box::new(source),
    })?;
    if resolved.trim() != commit {
        return Err(CandidateError::CommitResolves {
            commit: commit.to_owned(),
            resolved: resolved.trim().to_owned(),
            repo: repo.to_path_buf(),
        });
    }
    let listing = git_read(repo, &["ls-tree", "-r", "-z", "--full-tree", commit])
        .map_err(CandidateError::Git)?;
    let malformed = |record: &str| CandidateError::MalformedTreeRecord {
        record: record.to_owned(),
    };
    let mut entries: Vec<(String, u32)> = Vec::new();
    for record in listing.split('\0').filter(|record| !record.is_empty()) {
        let (meta, path) = record.split_once('\t').ok_or_else(|| malformed(record))?;
        let mode = match *meta.split(' ').collect::<Vec<_>>().as_slice() {
            ["100644", "blob", _] => 0o644,
            ["100755", "blob", _] => 0o755,
            [mode, kind, _] => {
                return Err(CandidateError::NotRegularFile {
                    path: path.to_owned(),
                    kind: kind.to_owned(),
                    mode: mode.to_owned(),
                });
            }
            _ => return Err(malformed(record)),
        };
        if path.contains('\n') {
            return Err(CandidateError::NewlineInPath {
                path: path.to_owned(),
            });
        }
        if e2e_generated(path) {
            return Err(CandidateError::CommittedGenerated {
                path: path.to_owned(),
            });
        }
        if is_shipped(path) {
            entries.push((path.to_owned(), mode));
        }
    }
    if entries.is_empty() {
        return Err(CandidateError::EmptyTree {
            commit: commit.to_owned(),
        });
    }
    let blobs = cat_blobs(repo, commit, &entries)?;
    let mut files: Vec<TreeFile> = entries
        .into_iter()
        .zip(blobs)
        .map(|((path, mode), data)| TreeFile { data, mode, path })
        .collect();
    let generated = consumer_files(&files)?;
    files.extend(generated);
    Ok(files)
}

fn consumer_files(files: &[TreeFile]) -> Result<Vec<TreeFile>, CandidateError> {
    let consumer: Vec<(&str, &TreeFile)> = files
        .iter()
        .filter_map(|file| Some((file.path.strip_prefix(E2E_DIR)?, file)))
        .collect();
    if consumer.is_empty() {
        return Ok(Vec::new());
    }
    let scratch = Scratch(
        dx_deploy_tools::tempfile_stage_dir("dx-candidate-consumer-")
            .map_err(CandidateError::ScratchDir)?,
    );
    for &(rel, file) in &consumer {
        let path = scratch.0.join(rel);
        if let Some(parent) = path.parent() {
            path_io::create_dir_all(parent)?;
        }
        fs::write(&path, &file.data).map_err(|source| PathIoError::Write { path, source })?;
    }
    let not_wired = |detail: String| CandidateError::ConsumerNotWired { detail };
    let planned = dx_generate::plan(&scratch.0, &mut dx_adopt::detected_families)
        .map_err(|error| not_wired(error.to_string()))?;
    let patches =
        dx_adopt::plan_user_patches(&scratch.0).map_err(|error| not_wired(error.to_string()))?;
    let mut out: Vec<TreeFile> = planned
        .into_iter()
        .filter(|(rel, _)| {
            E2E_GENERATED
                .first()
                .is_some_and(|dir| rel.starts_with(dir))
        })
        .chain(
            patches
                .edits
                .into_iter()
                .map(|edit| (edit.path, edit.new.into_bytes())),
        )
        .map(|(rel, data)| TreeFile {
            path: format!("{E2E_DIR}{rel}"),
            mode: 0o644,
            data,
        })
        .collect();
    if let Some(file) = out.iter().find(|file| !e2e_generated(&file.path)) {
        return Err(not_wired(format!(
            "{} needs an edit; run dx generate --apply in {E2E_DIR}",
            file.path
        )));
    }
    out.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(out)
}

fn changes_on_checkout(attr: &[u8], value: &[u8]) -> bool {
    match attr {
        b"eol" => value == b"crlf",
        b"ident" => value == b"set",
        _ => value != b"unspecified" && value != b"unset",
    }
}

fn git_run<T>(
    cmd: &mut Command,
    args: &[&str],
    input: &[u8],
    read: impl FnOnce(&[u8]) -> Result<T, CandidateError>,
) -> Result<T, CandidateError> {
    let command = format!("git {}", args.join(" "));
    let output = match run_captured_with_input(cmd, Some(input), DEFAULT_TIMEOUT) {
        Ok(output) => output,
        Err(source) => return Err(CandidateError::Git(GitError::Run { command, source })),
    };
    if !output.success() {
        return Err(CandidateError::Git(GitError::Exit {
            command,
            detail: output.stderr_text().trim().to_owned(),
        }));
    }
    read(&output.stdout)
}

fn git_pipe<T>(
    repo: &Path,
    args: &[&str],
    input: &[u8],
    read: impl FnOnce(&[u8]) -> Result<T, CandidateError>,
) -> Result<T, CandidateError> {
    git_run(capture::git(repo).args(args), args, input, read)
}

fn nul_separated(paths: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<u8> {
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path.as_ref().as_bytes());
        input.push(0);
    }
    input
}

fn filtered_paths(
    repo: &Path,
    index: &CommitIndex,
    entries: &[(String, u32)],
) -> Result<Vec<bool>, CandidateError> {
    let input = nul_separated(entries.iter().map(|(path, _)| path));
    let mut args = vec!["check-attr", "--cached", "-z", "--stdin"];
    args.extend_from_slice(&FILTER_ATTRS);
    let raw = index.pipe(repo, &args, &input, |stdout| Ok(stdout.to_vec()))?;
    let fields: Vec<&[u8]> = raw.split(|byte| *byte == 0).collect();
    let flagged: BTreeSet<&[u8]> = fields
        .chunks(3)
        .filter_map(|record| match *record {
            [path, attr, value] if changes_on_checkout(attr, value) => Some(path),
            _ => None,
        })
        .collect();
    Ok(entries
        .iter()
        .map(|(path, _)| flagged.contains(path.as_bytes()))
        .collect())
}

fn cat_blobs(
    repo: &Path,
    commit: &str,
    entries: &[(String, u32)],
) -> Result<Vec<Vec<u8>>, CandidateError> {
    let mut input = String::new();
    for (path, _) in entries {
        input.extend([commit, ":", path.as_str(), "\n"]);
    }
    let mut blobs = git_pipe(repo, &["cat-file", "--batch"], input.as_bytes(), |stdout| {
        read_batch(stdout, commit, entries)
    })?;
    let index = CommitIndex::new(repo, commit)?;
    let flagged = filtered_paths(repo, &index, entries)?;
    let checkout: Vec<&str> = entries
        .iter()
        .zip(&flagged)
        .filter(|&(_, &filter)| filter)
        .map(|((path, _), _)| path.as_str())
        .collect();
    if checkout.is_empty() {
        return Ok(blobs);
    }
    let prefix = format!("--prefix={}/", index.out.display());
    index.pipe(
        repo,
        &["checkout-index", &prefix, "-z", "--stdin"],
        &nul_separated(&checkout),
        |_| Ok(()),
    )?;
    for ((blob, (path, _)), filter) in blobs.iter_mut().zip(entries).zip(flagged) {
        if filter {
            *blob = path_io::read(&index.out.join(path))?;
        }
    }
    Ok(blobs)
}

fn read_batch(
    mut reader: impl BufRead,
    commit: &str,
    entries: &[(String, u32)],
) -> Result<Vec<Vec<u8>>, CandidateError> {
    let mut blobs = Vec::with_capacity(entries.len());
    for (path, _) in entries {
        let mut header = String::new();
        let _read: usize = reader
            .read_line(&mut header)
            .map_err(CandidateError::BatchRead)?;
        let line = header.trim_end_matches('\n');
        if line.ends_with(" missing") || line.ends_with(" ambiguous") {
            return Err(CandidateError::BlobMissing {
                commit: commit.to_owned(),
                path: path.clone(),
            });
        }
        let fields: Vec<&str> = line.split(' ').collect();
        let size = match fields.as_slice() {
            &[_, "blob", size] => {
                size.parse::<usize>()
                    .map_err(|source| CandidateError::BadSize {
                        header: header.clone(),
                        source,
                    })?
            }
            _ => {
                return Err(CandidateError::BadHeader {
                    header: header.clone(),
                    path: path.clone(),
                });
            }
        };
        let mut data = vec![0; size.saturating_add(1)];
        reader
            .read_exact(&mut data)
            .map_err(|source| CandidateError::ShortRead {
                path: path.clone(),
                source,
            })?;
        if data.pop() != Some(b'\n') {
            return Err(CandidateError::SizeMismatch { path: path.clone() });
        }
        blobs.push(data);
    }
    Ok(blobs)
}

fn no_override(path: &str) -> CandidateError {
    CandidateError::NoOverride {
        path: path.to_owned(),
    }
}

/// Builds the candidate source archive at `dst`.
///
/// # Errors
///
/// Returns an error if the commit cannot be read or the archive cannot be written.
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

/// Checks that `archive` matches the candidate commit.
///
/// # Errors
///
/// Returns an error if a member is missing, extra or differs from the commit.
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

/// The release archive file name.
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

/// Writes the archive, checksum and `source.json` into `out_dir`.
///
/// # Errors
///
/// Returns an error if staging fails or an existing output differs.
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

/// End offset of the call whose `(` sits at `open`.
#[inline]
#[must_use]
pub fn call_end(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (at, ch) in text.get(open..)?.char_indices() {
        if in_string {
            match (escaped, ch) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '(' => depth = depth.saturating_add(1),
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(open.saturating_add(at));
                }
            }
            _ => {}
        }
    }
    None
}

/// The quoted `name = "value"` fields of a call body with their offsets.
#[inline]
#[must_use]
pub fn string_fields(body: &str, base: usize) -> Vec<(String, String, usize, usize)> {
    let mut fields = Vec::new();
    let bytes = body.as_bytes();
    let mut at = 0;
    let mut depth = 0usize;
    while let Some(&current) = bytes.get(at) {
        match current {
            b'(' | b'[' | b'{' => depth = depth.saturating_add(1),
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'"' => {
                at = at.saturating_add(1);
                while let Some(&inner) = bytes.get(at) {
                    if inner == b'"' {
                        break;
                    }
                    at = at.saturating_add(if inner == b'\\' { 2 } else { 1 });
                }
            }
            byte if depth == 0 && (byte.is_ascii_alphabetic() || byte == b'_') => {
                let start = at;
                while bytes
                    .get(at)
                    .is_some_and(|next| next.is_ascii_alphanumeric() || *next == b'_')
                {
                    at = at.saturating_add(1);
                }
                let name = body.get(start..at).unwrap_or("");
                let rest = body.get(at..).unwrap_or("");
                let after_eq = rest.trim_start();
                if let Some(value) = after_eq
                    .strip_prefix('=')
                    .filter(|tail| !tail.starts_with('='))
                {
                    let value_trim = value.trim_start();
                    if let Some(quoted) = value_trim.strip_prefix('"')
                        && let Some((inner, _)) = quoted.split_once('"')
                    {
                        let close = inner.len();
                        let open = body.len().saturating_sub(quoted.len());
                        fields.push((
                            name.to_owned(),
                            inner.to_owned(),
                            base.saturating_add(open),
                            base.saturating_add(open).saturating_add(close),
                        ));
                    }
                }
                continue;
            }
            _ => {}
        }
        at = at.saturating_add(1);
    }
    fields
}

/// Rewrites the `MODULE.bazel` version for the candidate.
///
/// # Errors
///
/// Returns an error if the module call or version field is malformed.
#[inline]
pub fn candidate_module_file(text: &str, version: &str) -> Result<String, CandidateError> {
    candidate_named_module_file(text, version, BCR_WANT_MODULE)
}

fn candidate_named_module_file(
    text: &str,
    version: &str,
    name: &str,
) -> Result<String, CandidateError> {
    bcr_candidate_version_error(version)?;
    let starts: Vec<usize> = text
        .match_indices("module(")
        .map(|(at, _)| at)
        .filter(|at| {
            *at == 0
                || text
                    .as_bytes()
                    .get(..*at)
                    .is_some_and(|before| before.last() == Some(&b'\n'))
        })
        .collect();
    let open = match starts.as_slice() {
        &[one] => one.saturating_add("module".len()),
        found => return Err(CandidateError::ModuleCalls { count: found.len() }),
    };
    let close = call_end(text, open).ok_or(CandidateError::ModuleNotClosed)?;
    let body = text
        .get(open.saturating_add(1)..close)
        .ok_or(CandidateError::ModuleNotClosed)?;
    let fields = string_fields(body, open.saturating_add(1));
    let named: Vec<&String> = fields
        .iter()
        .filter(|field| field.0 == "name")
        .map(|field| &field.1)
        .collect();
    if named.as_slice() != [name] {
        return Err(CandidateError::ModuleName {
            named: named.into_iter().cloned().collect(),
            want: name.to_owned(),
        });
    }
    let versions: Vec<&(String, String, usize, usize)> =
        fields.iter().filter(|field| field.0 == "version").collect();
    let (start, end) = match versions.as_slice() {
        &[one] => (one.2, one.3),
        found => return Err(CandidateError::VersionFields { count: found.len() }),
    };
    let (Some(head), Some(tail)) = (text.get(..start), text.get(end..)) else {
        return Err(CandidateError::VersionOutOfRange);
    };
    Ok(format!("{head}{version}{tail}"))
}

#[must_use]
fn file_url(path: &Path) -> String {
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

/// Stages a local registry serving the candidate archive.
///
/// # Errors
///
/// Returns an error if the archive is unreadable or a registry file cannot be written.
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

/// The commit a remote tag points at.
///
/// # Errors
///
/// Returns an error if the output is malformed, ambiguous or has no such tag.
#[inline]
pub fn remote_tag_commit(output: &str, tag: &str) -> Result<String, CandidateError> {
    let want = format!("refs/tags/{tag}");
    let peeled = format!("{want}^{{}}");
    let mut direct: Option<&str> = None;
    let mut peel: Option<&str> = None;
    for line in output.lines().filter(|line| !line.is_empty()) {
        let (sha, reference) = line
            .split_once('\t')
            .filter(|&(sha, reference)| {
                dx_digest::is_lower_hex(sha, 20)
                    && !reference.is_empty()
                    && !reference.contains(char::is_whitespace)
            })
            .ok_or_else(|| CandidateError::MalformedLsRemote {
                line: line.to_owned(),
            })?;
        let slot = if reference == peeled {
            &mut peel
        } else if reference == want {
            &mut direct
        } else {
            continue;
        };
        if slot.replace(sha).is_some() {
            return Err(CandidateError::AmbiguousLsRemote {
                reference: reference.to_owned(),
            });
        }
    }
    peel.or(direct)
        .map(str::to_owned)
        .ok_or_else(|| CandidateError::NoRemoteTag {
            tag: tag.to_owned(),
        })
}

fn local_tag_commit(output: &str, tag: &str) -> Result<Option<String>, CandidateError> {
    let want = format!("refs/tags/{tag}");
    let mut found: Option<String> = None;
    for line in output.lines().filter(|line| !line.is_empty()) {
        let malformed = || CandidateError::MalformedForEachRef {
            line: line.to_owned(),
        };
        let fields: Vec<&str> = line.split(' ').collect();
        let &[reference, object, peeled] = fields.as_slice() else {
            return Err(malformed());
        };
        if !dx_digest::is_lower_hex(object, 20)
            || !(peeled.is_empty() || dx_digest::is_lower_hex(peeled, 20))
        {
            return Err(malformed());
        }
        if reference != want {
            continue;
        }
        let commit = if peeled.is_empty() { object } else { peeled };
        if found.replace(commit.to_owned()).is_some() {
            return Err(CandidateError::AmbiguousForEachRef { reference: want });
        }
    }
    Ok(found)
}

fn git_state_of(
    status: Result<String, GitError>,
    head: Result<String, GitError>,
    tags: Result<String, GitError>,
    tag: &str,
) -> Result<GitState, CandidateError> {
    let status_text = status.map_err(CandidateError::GitState)?;
    let head_text = head.map_err(CandidateError::GitState)?;
    let tags_text = tags.map_err(CandidateError::GitState)?;
    let head_sha = head_text.trim();
    if !dx_digest::is_lower_hex(head_sha, 20) {
        return Err(CandidateError::BadHead {
            head: head_sha.to_owned(),
        });
    }
    Ok(GitState {
        tree_dirty: !status_text.trim().is_empty(),
        head: head_sha.to_owned(),
        tag_commit: local_tag_commit(&tags_text, tag)?,
    })
}

/// Reads the working tree, HEAD and tag state.
///
/// # Errors
///
/// Returns an error if a git command fails or HEAD is not a SHA.
#[inline]
pub fn read_git_state(repo: Option<&Path>, tag: &str) -> Result<GitState, CandidateError> {
    let read = |args: &[&str]| git_in(repo, args);
    let reference = format!("refs/tags/{tag}");
    git_state_of(
        read(&["status", "--porcelain"]),
        read(&["rev-parse", "--verify", "HEAD"]),
        read(&["for-each-ref", LOCAL_TAG_FORMAT, &reference]),
        tag,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "a948904f2f0f479b8f8197694b30184b0d2ed1c1";
    const PEELED: &str = "b948904f2f0f479b8f8197694b30184b0d2ed1c1";
    const MODULE: &str = "module(\n    name = \"rules_dx\",\n    version = \"0.0.0\",\n    compatibility_level = 1,\n)\n\nbazel_dep(name = \"rules_cc\", version = \"0.1.1\")\nsingle_version_override(\n    module_name = \"rules_cc\",\n    patches = [\"//patches:x.patch\"],\n    patch_strip = 1,\n)\next = use_extension(\"//lib:ext.bzl\", \"ext\")\nuse_repo(ext, \"thing\")\n";

    #[test]
    fn candidate_identity_is_one_version_and_commit() {
        let candidate = Candidate::new("1.2.3-rc1", SHA).expect("candidate");
        assert_eq!(candidate.version(), "1.2.3-rc1");
        assert_eq!(candidate.commit(), SHA);
        assert_eq!(candidate.tag(), "v1.2.3-rc1");
        assert_eq!(candidate.reference(), "refs/tags/v1.2.3-rc1");
        assert_eq!(
            candidate.ls_remote_patterns(),
            [
                "refs/tags/v1.2.3-rc1".to_owned(),
                "refs/tags/v1.2.3-rc1^{}".to_owned()
            ]
        );
        assert_eq!(candidate.strip_prefix(), "rules_dx-1.2.3-rc1");
        assert_eq!(
            candidate.url(),
            "https://github.com/devhusdk/rules_dx/releases/download/v1.2.3-rc1/rules_dx-1.2.3-rc1.tar.gz"
        );
        assert_eq!(
            candidate.remote(),
            "https://github.com/devhusdk/rules_dx.git"
        );
    }

    #[test]
    fn candidate_rejects_bad_versions_and_commits() {
        let error = Candidate::new("0.0.0", SHA).expect_err("shape version");
        assert!(matches!(
            error,
            CandidateError::Bcr(BcrError::UnpublishableVersion)
        ));
        assert!(error.to_string().contains("unpublishable"));
        for bad in ["", "1.2", "v1.2.3", "1.2.3.4", "1..3"] {
            assert!(
                Candidate::new(bad, SHA).is_err(),
                "version {bad:?} must fail"
            );
        }
        for bad in ["a948904", "", &SHA.to_uppercase(), &format!("{SHA}00")] {
            let error_2 = Candidate::new("1.2.3", bad).expect_err("bad commit");
            assert!(matches!(error_2, CandidateError::InvalidCommit { .. }));
            let error_3 = error_2.to_string();
            assert!(error_3.contains("invalid commit"), "{bad:?}: {error_3}");
        }
    }

    #[test]
    fn candidate_module_file_keeps_deps_patches_and_extensions() {
        let text = candidate_module_file(MODULE, "1.2.3-rc1").expect("module");
        assert_eq!(
            text,
            MODULE.replacen("version = \"0.0.0\"", "version = \"1.2.3-rc1\"", 1)
        );
        assert!(text.contains("bazel_dep(name = \"rules_cc\", version = \"0.1.1\")"));
        let single = candidate_module_file(
            "module(name = \"rules_dx\", version = \"0.0.0\")\nbazel_dep(name = \"x\", version = \"1\")\n",
            "2.0.0",
        )
        .expect("single line");
        assert_eq!(
            single,
            "module(name = \"rules_dx\", version = \"2.0.0\")\nbazel_dep(name = \"x\", version = \"1\")\n"
        );
    }

    #[test]
    fn candidate_module_file_rejects_foreign_and_ambiguous_modules() {
        let foreign = MODULE.replacen("\"rules_dx\"", "\"other\"", 1);
        let error = candidate_module_file(&foreign, "1.2.3").expect_err("foreign");
        assert!(matches!(error, CandidateError::ModuleName { .. }));
        assert_eq!(
            error.to_string(),
            "candidate: MODULE.bazel module() name is [\"other\"], want [\"rules_dx\"]"
        );
        let twice = format!("{MODULE}module(name = \"rules_dx\", version = \"1\")\n");
        let error_2 = candidate_module_file(&twice, "1.2.3").expect_err("two calls");
        assert!(matches!(error_2, CandidateError::ModuleCalls { count: 2 }));
        assert!(error_2.to_string().contains("2 module() calls"));
        let unversioned = "module(name = \"rules_dx\")\n";
        let error_3 = candidate_module_file(unversioned, "1.2.3").expect_err("no version");
        assert!(matches!(
            error_3,
            CandidateError::VersionFields { count: 0 }
        ));
        assert!(error_3.to_string().contains("0 version fields"));
        let error_4 =
            candidate_module_file("bazel_dep(name = \"x\")\n", "1.2.3").expect_err("none");
        assert!(matches!(error_4, CandidateError::ModuleCalls { count: 0 }));
        assert!(error_4.to_string().contains("0 module() calls"));
        let error_5 =
            candidate_module_file("module(name = \"rules_dx\"\n", "1.2.3").expect_err("open");
        assert!(matches!(error_5, CandidateError::ModuleNotClosed));
        assert!(error_5.to_string().contains("not closed"));
        assert!(matches!(
            candidate_module_file(MODULE, "0.0.0"),
            Err(CandidateError::Bcr(BcrError::UnpublishableVersion))
        ));
    }

    #[test]
    fn remote_tag_commit_prefers_the_peeled_annotated_commit() {
        let output = format!("{SHA}\trefs/tags/v1.2.3\n{PEELED}\trefs/tags/v1.2.3^{{}}\n");
        assert_eq!(remote_tag_commit(&output, "v1.2.3").expect("tag"), PEELED);
    }

    #[test]
    fn remote_tag_commit_reads_a_lightweight_tag_exactly() {
        let output = format!(
            "{PEELED}\trefs/tags/v1.2.30\n{SHA}\trefs/tags/v1.2.3\n{PEELED}\trefs/heads/v1.2.3\n"
        );
        assert_eq!(remote_tag_commit(&output, "v1.2.3").expect("tag"), SHA);
    }

    #[test]
    fn remote_tag_commit_rejects_malformed_lines() {
        for bad in [
            "garbage without a tab\n".to_owned(),
            "not-a-sha\trefs/tags/v1.2.3\n".to_owned(),
            format!("{}\trefs/tags/v1.2.3\n", SHA.to_uppercase()),
            format!("{SHA}\t\n"),
            format!("{SHA}\trefs/tags/v1.2.3 extra\n"),
        ] {
            let error = remote_tag_commit(&bad, "v1.2.3").expect_err("malformed");
            assert!(matches!(error, CandidateError::MalformedLsRemote { .. }));
            let error_2 = error.to_string();
            assert!(
                error_2.contains("malformed git ls-remote line"),
                "{bad:?}: {error_2}"
            );
        }
    }

    #[test]
    fn remote_tag_commit_rejects_duplicate_and_conflicting_lines() {
        let duplicate = format!("{SHA}\trefs/tags/v1.2.3\n{SHA}\trefs/tags/v1.2.3\n");
        let error = remote_tag_commit(&duplicate, "v1.2.3").expect_err("duplicate");
        assert!(matches!(error, CandidateError::AmbiguousLsRemote { .. }));
        assert!(error.to_string().contains("ambiguous"));
        let conflicting =
            format!("{SHA}\trefs/tags/v1.2.3^{{}}\n{PEELED}\trefs/tags/v1.2.3^{{}}\n");
        assert!(
            remote_tag_commit(&conflicting, "v1.2.3")
                .expect_err("conflicting")
                .to_string()
                .contains("ambiguous")
        );
    }

    #[test]
    fn remote_tag_commit_rejects_empty_output() {
        let error = remote_tag_commit("", "v1.2.3").expect_err("no tag");
        assert!(matches!(error, CandidateError::NoRemoteTag { .. }));
        assert_eq!(error.to_string(), "release: remote has no tag v1.2.3");
    }

    #[test]
    fn local_tag_commit_peels_and_matches_exact_refs() {
        assert_eq!(local_tag_commit("", "v1.2.3").expect("empty"), None);
        assert_eq!(
            local_tag_commit(&format!("refs/tags/v1.2.3 {SHA} \n"), "v1.2.3").expect("direct"),
            Some(SHA.to_owned())
        );
        assert_eq!(
            local_tag_commit(&format!("refs/tags/v1.2.3 {SHA} {PEELED}\n"), "v1.2.3")
                .expect("peeled"),
            Some(PEELED.to_owned())
        );
        assert_eq!(
            local_tag_commit(&format!("refs/tags/v1.2.3/x {SHA} \n"), "v1.2.3").expect("other"),
            None
        );
        let twice = format!("refs/tags/v1.2.3 {SHA} \nrefs/tags/v1.2.3 {PEELED} \n");
        let error = local_tag_commit(&twice, "v1.2.3").expect_err("twice");
        assert!(matches!(error, CandidateError::AmbiguousForEachRef { .. }));
        assert!(error.to_string().contains("ambiguous"));
        for bad in ["v1.2.3\n".to_owned(), "refs/tags/v1.2.3 xyz \n".to_owned()] {
            let error_2 = local_tag_commit(&bad, "v1.2.3").expect_err("malformed");
            assert!(matches!(
                error_2,
                CandidateError::MalformedForEachRef { .. }
            ));
            assert!(error_2.to_string().contains("malformed"));
        }
    }

    #[test]
    fn git_state_of_propagates_first_error_and_parses_ok() {
        let failed = |detail: &str| GitError::Exit {
            command: "git status".to_owned(),
            detail: detail.to_owned(),
        };
        let state = git_state_of(
            Ok(" M a\n".to_owned()),
            Ok(format!("{SHA}\n")),
            Ok(format!("refs/tags/v1.2.3 {SHA} \n")),
            "v1.2.3",
        )
        .expect("state");
        assert!(state.tree_dirty);
        assert_eq!(state.head, SHA);
        assert_eq!(state.tag_commit.as_deref(), Some(SHA));
        let clean = git_state_of(
            Ok("  \n".to_owned()),
            Ok(SHA.to_owned()),
            Ok(String::new()),
            "v1.2.3",
        )
        .expect("state");
        assert!(!clean.tree_dirty);
        assert_eq!(clean.tag_commit, None);
        let error = git_state_of(
            Err(failed("first")),
            Err(failed("second")),
            Ok(String::new()),
            "v1.2.3",
        )
        .expect_err("first");
        assert!(matches!(
            error,
            CandidateError::GitState(GitError::Exit { .. })
        ));
        assert_eq!(
            error.to_string(),
            "release: cannot read git state: git status failed: first"
        );
        assert_eq!(
            git_state_of(
                Ok(String::new()),
                Ok(SHA.to_owned()),
                Err(failed("third")),
                "v1.2.3"
            )
            .expect_err("third")
            .to_string(),
            "release: cannot read git state: git status failed: third"
        );
        let error_2 = git_state_of(
            Ok(String::new()),
            Ok("HEAD".to_owned()),
            Ok(String::new()),
            "v1.2.3",
        )
        .expect_err("bad head");
        assert!(matches!(error_2, CandidateError::BadHead { .. }));
        assert!(error_2.to_string().contains("HEAD is"));
    }

    #[test]
    fn git_failure_is_an_error_not_clean() {
        let captured = |code: Option<i32>, stdout: Vec<u8>, stderr: &[u8]| {
            Captured::new(code, "git".to_owned(), stderr.to_vec(), stdout)
        };
        let failed = captured(Some(1i32), Vec::new(), b"fatal: not a git repository\n");
        let error = git_output_of(&["status", "--porcelain"], Ok(failed)).expect_err("failed");
        assert!(matches!(error, GitError::Exit { .. }));
        assert_eq!(
            error.to_string(),
            "git status --porcelain failed: fatal: not a git repository"
        );
        let silent = captured(Some(1i32), Vec::new(), b"");
        let err = git_output_of(&["tag"], Ok(silent))
            .expect_err("silent failure")
            .to_string();
        assert!(err.starts_with("git tag failed: "), "{err}");
        let spawn = RunError::Spawn {
            command: "git tag".to_owned(),
            source: io::Error::new(io::ErrorKind::NotFound, "no git"),
        };
        let error_2 = git_output_of(&["tag"], Err(spawn)).expect_err("spawn failure");
        assert!(matches!(error_2, GitError::Run { .. }));
        assert!(error_2.to_string().starts_with("git tag failed: "));
        let binary = captured(Some(0i32), vec![0xffu8], b"");
        let error_3 = git_output_of(&["status"], Ok(binary)).expect_err("binary");
        assert!(matches!(error_3, GitError::NotUtf8 { .. }));
        assert!(Error::source(&error_3).is_some_and(<dyn Error>::is::<FromUtf8Error>));
        assert_eq!(error_3.to_string(), "git status printed non-UTF-8 output");
    }

    #[test]
    fn read_batch_rejects_missing_and_short_blobs() {
        let entries = vec![("a.txt".to_owned(), 0o644)];
        assert_eq!(
            read_batch(&b"0123 blob 2\nhi\n"[..], SHA, &entries).expect("blob"),
            vec![b"hi".to_vec()]
        );
        let error = read_batch(&b"a.txt missing\n"[..], SHA, &entries).expect_err("missing");
        assert!(matches!(error, CandidateError::BlobMissing { .. }));
        assert!(error.to_string().contains("is missing"));
        let error_2 = read_batch(&b"0123 blob 5\nhi\n"[..], SHA, &entries).expect_err("short");
        assert!(matches!(error_2, CandidateError::ShortRead { .. }));
        assert!(error_2.to_string().contains("short read"));
        let error_3 = read_batch(&b"0123 blob 1\nhi\n"[..], SHA, &entries).expect_err("size");
        assert!(matches!(error_3, CandidateError::SizeMismatch { .. }));
        assert!(error_3.to_string().contains("size mismatch"));
        let error_4 = read_batch(&b"0123 tree 1\nh\n"[..], SHA, &entries).expect_err("tree");
        assert!(matches!(error_4, CandidateError::BadHeader { .. }));
        assert!(error_4.to_string().contains("bad header"));
        let error_5 = read_batch(&b"0123 blob x\nh\n"[..], SHA, &entries).expect_err("size");
        assert!(matches!(error_5, CandidateError::BadSize { .. }));
        assert!(error_5.to_string().contains("bad size"));
    }

    #[test]
    fn errors_keep_their_sources() {
        let entries = vec![("a.txt".to_owned(), 0o644)];
        let error = read_batch(&b"0123 blob x\nh\n"[..], SHA, &entries).expect_err("size");
        assert!(Error::source(&error).is_some_and(<dyn Error>::is::<ParseIntError>));
        let dir = tempfile::tempdir().expect("tempdir");
        let candidate = Candidate::new("1.2.3", SHA).expect("candidate");
        let missing = dir.path().join("missing.tar.gz");
        let error_2 = stage_local_registry(&dir.path().join("registry"), &candidate, &missing)
            .expect_err("missing archive");
        assert!(
            matches!(&error_2, CandidateError::Hash { path, source }
                if path == &missing && source.kind() == io::ErrorKind::NotFound),
            "{error_2}"
        );
        assert!(Error::source(&error_2).is_some_and(<dyn Error>::is::<io::Error>));
        assert!(error_2.to_string().starts_with("candidate: cannot hash "));
        let error_3 = write_bcr_source_for_archive(&dir.path().join("out.json"), "1.2.3", &missing)
            .map_err(CandidateError::SourceJsonWrite)
            .expect_err("missing archive");
        assert!(
            matches!(
                &error_3,
                CandidateError::SourceJsonWrite(BcrError::Hash {
                    path: _path,
                    source: _source
                })
            ),
            "{error_3}"
        );
        assert!(
            error_3
                .to_string()
                .starts_with("candidate: cannot write source.json: cannot hash ")
        );
        assert!(Error::source(&error_3).is_some_and(<dyn Error>::is::<BcrError>));
    }
}
