use super::tree::E2E_DIR;
use crate::{BcrError, modules::ModuleError};
use alloc::string::FromUtf8Error;
use core::num::ParseIntError;
use dx_atomic_fs::path_io::PathIoError;
use dx_fingerprint::FingerprintError;
use dx_process_core::capture::RunError;
use std::io;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum GitError {
    #[error("{command} failed: {detail}")]
    Exit { command: String, detail: String },
    #[error("{command} printed non-UTF-8 output")]
    NotUtf8 {
        command: String,
        source: FromUtf8Error,
    },
    #[error("{source}")]
    Run { source: RunError },
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CandidateError {
    #[error("release: ambiguous git for-each-ref output: {reference} listed twice")]
    AmbiguousForEachRef { reference: String },
    #[error("release: ambiguous git ls-remote output: {reference} listed twice")]
    AmbiguousLsRemote { reference: String },
    #[error("release: cannot read git state: HEAD is \"{head}\"")]
    BadHead { head: String },
    #[error("candidate: git cat-file bad header \"{header}\" for {path}")]
    BadHeader { header: String, path: String },
    #[error("candidate: git cat-file bad size line \"{header}\"")]
    BadSize {
        header: String,
        source: ParseIntError,
    },
    #[error("candidate: git cat-file output: {0}")]
    BatchRead(#[source] io::Error),
    #[error("{0}")]
    Bcr(#[from] BcrError),
    #[error("candidate: git cat-file: {commit}:{path} is missing")]
    BlobMissing { commit: String, path: String },
    #[error("candidate: commit {commit} is not in {}: {source}", .repo.display())]
    CommitMissing {
        commit: String,
        repo: PathBuf,
        source: Box<GitError>,
    },
    #[error("candidate: commit {commit} resolves to \"{resolved}\" in {}", .repo.display())]
    CommitResolves {
        commit: String,
        resolved: String,
        repo: PathBuf,
    },
    #[error(
        "candidate: {path} is committed, but the candidate generates it; remove it from the commit"
    )]
    CommittedGenerated { path: String },
    #[error("candidate: cannot generate the {E2E_DIR} dx files: {detail}")]
    ConsumerNotWired { detail: String },
    #[error("candidate: archive drops member {name}")]
    DroppedMember { name: String },
    #[error("candidate: commit {commit} has an empty tree")]
    EmptyTree { commit: String },
    #[error("candidate: archive has extra member {name}")]
    ExtraMember { name: String },
    #[error("candidate: {0}")]
    Git(#[source] GitError),
    #[error("release: cannot read git state: {0}")]
    GitState(#[source] GitError),
    #[error("candidate: cannot hash {}: {source}", .path.display())]
    Hash { path: PathBuf, source: io::Error },
    #[error("candidate: {} already exists with different bytes (release assets are immutable)", .path.display())]
    Immutable { path: PathBuf },
    #[error("candidate: source.json integrity differs from the archive")]
    IntegrityDiffers,
    #[error("candidate: invalid commit \"{commit}\": want a full 40-char lowercase SHA")]
    InvalidCommit { commit: String },
    #[error("candidate: {0}")]
    Io(#[from] PathIoError),
    #[error("release: malformed git for-each-ref line \"{line}\"")]
    MalformedForEachRef { line: String },
    #[error("release: malformed git ls-remote line \"{line}\"")]
    MalformedLsRemote { line: String },
    #[error("candidate: malformed git ls-tree record \"{record}\"")]
    MalformedTreeRecord { record: String },
    #[error("candidate: archive member {name} differs from commit {commit}")]
    MemberDiffers { name: String, commit: String },
    #[error("candidate: cannot read {member}")]
    MemberMissing { member: String },
    #[error("candidate: archive member {name} has mode {mode:o}, want {want:o}")]
    MemberMode { name: String, mode: u32, want: u32 },
    #[error("candidate: {member} is not UTF-8")]
    MemberNotUtf8 {
        member: String,
        source: FromUtf8Error,
    },
    #[error("candidate: cannot read {member}: {source}")]
    MemberRead { member: String, source: io::Error },
    #[error("candidate: mirrored archive {} has sha256 {have}, want {want}", .path.display())]
    MirrorDigest {
        path: PathBuf,
        have: String,
        want: String,
    },
    #[error("{0}")]
    Module(#[from] ModuleError),
    #[error("candidate: MODULE.bazel has {count} module() calls, want exactly one")]
    ModuleCalls { count: usize },
    #[error("candidate: MODULE.bazel module() name is [{}], want [\"{want}\"]", quoted_list(.named))]
    ModuleName { named: Vec<String>, want: String },
    #[error("candidate: MODULE.bazel module() call is not closed")]
    ModuleNotClosed,
    #[error("candidate: path \"{path}\" contains a newline")]
    NewlineInPath { path: String },
    #[error("candidate: commit has no {path}")]
    NoOverride { path: String },
    #[error("release: remote has no tag {tag}")]
    NoRemoteTag { tag: String },
    #[error("candidate: url {url} is not https")]
    NotHttps { url: String },
    #[error("candidate: {path} is a {kind} with mode {mode}; only regular files are archived")]
    NotRegularFile {
        path: String,
        kind: String,
        mode: String,
    },
    #[error("candidate: output directory {} must be absolute", .path.display())]
    OutputDirRelative { path: PathBuf },
    #[error("candidate: archive member {name} is outside strip prefix {prefix}")]
    OutsidePrefix { name: String, prefix: String },
    #[error("candidate: registry dir {} must be absolute", .path.display())]
    RegistryDirRelative { path: PathBuf },
    #[error("cannot render JSON: {0}")]
    Render(#[source] FingerprintError),
    #[error("candidate: create scratch dir: {0}")]
    ScratchDir(#[source] io::Error),
    #[error("candidate: git cat-file short read for {path}: {source}")]
    ShortRead { path: String, source: io::Error },
    #[error("candidate: git cat-file size mismatch for {path}")]
    SizeMismatch { path: String },
    #[error("candidate: source.json is not UTF-8: {0}")]
    SourceJsonNotUtf8(#[source] FromUtf8Error),
    #[error("candidate: cannot write source.json: {0}")]
    SourceJsonWrite(#[source] BcrError),
    #[error("candidate: MODULE.bazel module() has {count} version fields, want exactly one")]
    VersionFields { count: usize },
    #[error("candidate: MODULE.bazel module() version field is out of range")]
    VersionOutOfRange,
}

fn quoted_list(names: &[String]) -> String {
    names
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ")
}
