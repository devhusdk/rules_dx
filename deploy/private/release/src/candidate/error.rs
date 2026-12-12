use super::tree::E2E_DIR;
use crate::{BcrError, modules::ModuleError};
use alloc::string::FromUtf8Error;
use core::error::Error;
use core::fmt;
use core::num::ParseIntError;
use dx_atomic_fs::path_io::PathIoError;
use dx_fingerprint::FingerprintError;
use dx_process_core::capture::RunError;
use std::io;
use std::path::PathBuf;

#[derive(Debug)]
#[non_exhaustive]
pub enum GitError {
    Exit {
        command: String,
        detail: String,
    },
    NotUtf8 {
        command: String,
        source: FromUtf8Error,
    },
    Run {
        command: String,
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
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Run { ref source, .. } => Some(source),
            Self::NotUtf8 { ref source, .. } => Some(source),
            Self::Exit { .. } => None,
        }
    }
}

#[derive(Debug)]
#[non_exhaustive]
pub enum CandidateError {
    AmbiguousForEachRef {
        reference: String,
    },
    AmbiguousLsRemote {
        reference: String,
    },
    BadHead {
        head: String,
    },
    BadHeader {
        header: String,
        path: String,
    },
    BadSize {
        header: String,
        source: ParseIntError,
    },
    BatchRead(io::Error),
    Bcr(BcrError),
    BlobMissing {
        commit: String,
        path: String,
    },
    CommitMissing {
        commit: String,
        repo: PathBuf,
        source: Box<GitError>,
    },
    CommitResolves {
        commit: String,
        resolved: String,
        repo: PathBuf,
    },
    CommittedGenerated {
        path: String,
    },
    ConsumerNotWired {
        detail: String,
    },
    DroppedMember {
        name: String,
    },
    EmptyTree {
        commit: String,
    },
    ExtraMember {
        name: String,
    },
    Git(GitError),
    GitState(GitError),
    Hash {
        path: PathBuf,
        source: io::Error,
    },
    Immutable {
        path: PathBuf,
    },
    IntegrityDiffers,
    InvalidCommit {
        commit: String,
    },
    Io(PathIoError),
    MalformedForEachRef {
        line: String,
    },
    MalformedLsRemote {
        line: String,
    },
    MalformedTreeRecord {
        record: String,
    },
    MemberDiffers {
        name: String,
        commit: String,
    },
    MemberMissing {
        member: String,
    },
    MemberMode {
        name: String,
        mode: u32,
        want: u32,
    },
    MemberNotUtf8 {
        member: String,
        source: FromUtf8Error,
    },
    MemberRead {
        member: String,
        source: io::Error,
    },
    MirrorDigest {
        path: PathBuf,
        have: String,
        want: String,
    },
    Module(ModuleError),
    ModuleCalls {
        count: usize,
    },
    ModuleName {
        named: Vec<String>,
        want: String,
    },
    ModuleNotClosed,
    NewlineInPath {
        path: String,
    },
    NoOverride {
        path: String,
    },
    NoRemoteTag {
        tag: String,
    },
    NotHttps {
        url: String,
    },
    NotRegularFile {
        path: String,
        kind: String,
        mode: String,
    },
    OutputDirRelative {
        path: PathBuf,
    },
    OutsidePrefix {
        name: String,
        prefix: String,
    },
    RegistryDirRelative {
        path: PathBuf,
    },
    Render(FingerprintError),
    ScratchDir(io::Error),
    ShortRead {
        path: String,
        source: io::Error,
    },
    SizeMismatch {
        path: String,
    },
    SourceJsonNotUtf8(FromUtf8Error),
    SourceJsonWrite(BcrError),
    VersionFields {
        count: usize,
    },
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
