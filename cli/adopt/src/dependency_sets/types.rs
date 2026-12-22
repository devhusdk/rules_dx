use super::MODULE_BAZEL;
use super::validation::manifest_dir;
use crate::AdoptError;
use dx_ecosystems::Ecosystem;
use dx_error::{DxError, Location};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DependencySet {
    pub ecosystem: Ecosystem,
    pub locks: Vec<String>,
    pub manifests: Vec<String>,
    pub name: String,
    pub repository: Option<String>,
    pub scopes: Vec<String>,
}

impl DependencySet {
    #[must_use]
    #[inline]
    pub fn dir(&self) -> String {
        manifest_dir(if self.manifests.is_empty() {
            &self.locks
        } else {
            &self.manifests
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Registry {
    pub sets: Vec<DependencySet>,
}

impl Registry {
    #[must_use]
    #[inline]
    pub fn find(&self, name: &str) -> Option<&DependencySet> {
        self.sets.iter().find(|set| set.name == name)
    }

    #[must_use]
    #[inline]
    pub fn name_list(&self) -> String {
        self.names().join(", ")
    }

    #[must_use]
    #[inline]
    pub fn names(&self) -> Vec<&str> {
        self.sets.iter().map(|set| set.name.as_str()).collect()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Selection {
    Full,
    Packages(Vec<String>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedSet {
    pub dir: String,
    pub ecosystem: Ecosystem,
    pub locks: Vec<String>,
    pub manifests: Vec<String>,
    pub name: String,
    pub repository: Option<String>,
}

impl ResolvedSet {
    #[must_use]
    #[inline]
    pub fn of(set: &DependencySet) -> Self {
        Self {
            dir: set.dir(),
            ecosystem: set.ecosystem,
            locks: set.locks.clone(),
            manifests: set.manifests.clone(),
            name: set.name.clone(),
            repository: set.repository.clone(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DependencySetsError {
    #[error("invalid {MODULE_BAZEL}: {path:?} is owned by dependency sets {names}")]
    ConflictingOwnership { names: String, path: String },
    #[error("invalid {MODULE_BAZEL}: duplicate dependency set name {name:?}")]
    DuplicateName { name: String },
    #[error(
        "invalid {MODULE_BAZEL}: dependency set {name:?} owns path {path:?} which escapes the workspace"
    )]
    EscapingPath { name: String, path: String },
    #[error("{detail}")]
    Hubs { detail: DxError },
    #[error(
        "invalid {MODULE_BAZEL}: dependency set {name:?} manifest {path:?} must be named {want} for ecosystem {ecosystem}"
    )]
    InvalidManifest {
        ecosystem: &'static str,
        name: String,
        path: String,
        want: &'static str,
    },
    #[error(
        "invalid {MODULE_BAZEL}: dependency set name {name:?} must start alphanumerically and use [A-Za-z0-9_.-] only"
    )]
    InvalidName { name: String },
    #[error("invalid package {package:?} for set {set}: {reason}")]
    InvalidPackage {
        package: String,
        reason: &'static str,
        set: String,
    },
    #[error(
        "invalid {MODULE_BAZEL}: dependency set {name:?} repository {repository:?} must start with a letter and use [A-Za-z0-9_.-] only"
    )]
    InvalidRepository { name: String, repository: String },
    #[error("invalid {rel}: {detail}")]
    InvalidToml {
        detail: String,
        line: Option<usize>,
        rel: String,
    },
    #[error("dependency set {name:?} is missing {path} (declared in {rel})")]
    MissingFile {
        name: String,
        path: String,
        rel: String,
    },
    #[error(
        "dependency set {name:?} must declare {path} in locks; dx reads the {ecosystem} lock beside its manifest"
    )]
    MissingPinnedLock {
        ecosystem: &'static str,
        name: String,
        path: String,
    },
    #[error("cannot read dependency sets from {MODULE_BAZEL}: {detail}")]
    Module { detail: DxError },
    #[error(
        "no owning dependency set for {scope:?} (non-dependency paths are out of dependency-set scope; sets: {names})"
    )]
    NoOwningSet { names: String, scope: String },
    #[error("could not read {rel}: not valid UTF-8 ({detail})")]
    NotUtf8 { detail: String, rel: String },
    #[error("dependency set {name:?} path {path} leaves the workspace (declared in {rel})")]
    OutsideWorkspace {
        name: String,
        path: String,
        rel: String,
    },
    #[error("could not read {rel}: {detail}")]
    Read { detail: String, rel: String },
    #[error("dependency set {name:?} has a stale {lock}: {detail}; run `dx update --apply {name}`")]
    StaleLock {
        detail: String,
        lock: String,
        name: String,
    },
    #[error(
        "unknown dependency set or scope {selector:?}; expected {names}, set:package, or a workspace path"
    )]
    UnknownSelector { names: String, selector: String },
    #[error("dependency set {name:?} cannot resolve cargo hub {repository:?}: {detail}")]
    UnsupportedCargoHub {
        detail: String,
        name: String,
        repository: String,
    },
    #[error("dependency set {name:?} cannot run go mod download: {detail}")]
    UnsupportedGoLayout { detail: String, name: String },
    #[error("dependency set {name:?} cannot resolve maven hub {repository:?}: {detail}")]
    UnsupportedMavenHub {
        detail: String,
        name: String,
        repository: String,
    },
    #[error("dependency set {name:?} cannot run pnpm in {dir}: {detail}")]
    UnsupportedNpmLayout {
        detail: String,
        dir: String,
        name: String,
    },
    #[error(
        "dependency set {name:?} relies on uv settings dx does not apply: {detail}; keep resolver settings out of uv.toml and [tool.uv]"
    )]
    UnsupportedSettings { detail: String, name: String },
}

impl DependencySetsError {
    #[inline]
    #[must_use]
    pub fn location(&self) -> Option<Location> {
        match *self {
            Self::Hubs { ref detail } | Self::Module { ref detail } => detail.location().cloned(),
            Self::InvalidToml { line, ref rel, .. } => {
                Some(Location::new(rel.as_str()).with_line(line))
            }
            Self::MissingFile { ref rel, .. }
            | Self::NotUtf8 { ref rel, .. }
            | Self::OutsideWorkspace { ref rel, .. }
            | Self::Read { ref rel, .. } => Some(Location::new(rel.as_str())),
            Self::StaleLock { ref lock, .. } => Some(Location::new(lock.as_str())),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedTarget {
    pub request: Selection,
    pub set: ResolvedSet,
}

impl From<AdoptError> for DependencySetsError {
    #[inline]
    fn from(error: AdoptError) -> Self {
        Self::Hubs {
            detail: DxError::failure(error.to_string()).with_location(error.location()),
        }
    }
}
