//! Commits and reads the setup pair that selects the current environment and generated trees.
#![deny(clippy::indexing_slicing, clippy::panic, clippy::string_slice)]

extern crate alloc;

pub mod prune;

use core::time::Duration;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use dx_atomic_fs::commit::{
    CommitError as StageError, CommitLock, LockError, ManagedRoot, PointerSwap,
    acquire_commit_lock, busy_message, clear_stale_stage, publish_pointer_swap,
};
use dx_atomic_fs::lease::GenerationUse;
use dx_atomic_fs::{PointerKind, create_pointer};
use dx_digest::blake3 as digest;
use dx_path::state;
use dx_roots::{ExactScopeError, resolve_exact_target};

/// How long a commit waits for the setup lock.
pub const COMMIT_LOCK_TIMEOUT: Duration = Duration::from_secs(10);

/// Name of the link to the current setup record.
pub const CURRENT_LINK_NAME: &str = state::CURRENT;

/// Name of the staged link that replaces the current one.
pub const CURRENT_STAGE_NAME: &str = state::CURRENT_NEXT;

/// Name of the directory that holds environment generations.
pub const ENVIRONMENTS_DIR_NAME: &str = GenerationUse::Environment.dir_name();

/// Name of the link to the environment generation inside a setup record.
pub const ENVIRONMENT_LINK_NAME: &str = "environment";

/// Name of the directory that holds generated-code generations.
pub const GENERATED_DIR_NAME: &str = GenerationUse::Generated.dir_name();

/// Name of the link to the generated generation inside a setup record.
pub const GENERATED_LINK_NAME: &str = "generated";

/// Name of the directory that holds setup records.
pub const SETUPS_DIR_NAME: &str = state::SETUPS;

/// Failure to commit or read the current setup pair.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommitError {
    /// Another process holds the setup lock.
    #[error("{}", busy_message(path, holder.as_deref()))]
    Busy {
        /// Description of the process that holds it.
        holder: Option<String>,
        /// Lock file that is held.
        path: PathBuf,
    },
    /// The current selection is not a valid setup record.
    #[error("invalid current selection: {reason}")]
    CurrentInvalid {
        /// What is wrong with the selection.
        reason: String,
    },
    /// A setup record could not be written.
    #[error("install failed: {reason}")]
    Install {
        /// Why the install failed.
        reason: String,
    },
    /// The setup lock could not be taken.
    #[error("cannot lock {path:?}: {reason}", path = path.display())]
    LockFailed {
        /// Lock file that failed.
        path: PathBuf,
        /// Why locking failed.
        reason: String,
    },
    /// Neither side of the pair was prepared.
    #[error("no capability: selected scope prepared neither environment nor codegen")]
    NoCapability,
    /// An existing record disagrees with the pair being committed.
    #[error("record mismatch: {reason}")]
    RecordMismatch {
        /// How the record differs.
        reason: String,
    },
    /// The workspace root is missing or not a directory.
    #[error("invalid workspace root {path:?}: missing or not a directory", path = path.display())]
    WorkspaceRoot {
        /// The rejected root.
        path: PathBuf,
    },
}

/// Result of committing a setup pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitOutcome {
    /// The pair was already current.
    AlreadyCurrent,
    /// The first pair was installed.
    InstalledFresh,
    /// A different pair was replaced.
    InstalledReplacement,
}

/// Content digest of one generation, as 64 lowercase hex characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationId(String);

impl GenerationId {
    /// Returns the hex digest.
    #[inline]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Wraps a raw digest.
    #[inline]
    #[must_use]
    pub fn from_digest(digest: dx_digest::RawDigest) -> Self {
        Self(dx_digest::to_hex(&digest))
    }

    /// Parses a hex digest.
    ///
    /// # Errors
    /// Returns an error when the text is not 64 lowercase hex characters.
    #[inline]
    pub fn new(id: &str) -> Result<Self, GenerationIdError> {
        if dx_digest::is_hex(id) {
            Ok(Self(id.to_owned()))
        } else {
            Err(GenerationIdError(id.to_owned()))
        }
    }
}

/// A rejected generation id.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid generation id {0:?}: want 64 lowercase hex chars")]
pub struct GenerationIdError(String);

/// Inputs that choose the next setup pair.
#[derive(Debug)]
pub struct PairInputs {
    /// The pair that is current now.
    pub current: Option<SetupPair>,
    /// Empty environment generation used when none is prepared or current.
    pub empty_environment: GenerationId,
    /// Empty generated generation used when none is prepared or current.
    pub empty_generated: GenerationId,
    /// Environment generation prepared by this run.
    pub prepared_environment: Option<GenerationId>,
    /// Generated generation prepared by this run.
    pub prepared_generated: Option<GenerationId>,
}

/// Generations prepared by one run and the empty fallbacks.
#[derive(Debug)]
pub struct PreparedSides {
    /// Empty environment generation.
    pub empty_environment: GenerationId,
    /// Empty generated generation.
    pub empty_generated: GenerationId,
    /// Environment generation prepared by this run.
    pub prepared_environment: Option<GenerationId>,
    /// Generated generation prepared by this run.
    pub prepared_generated: Option<GenerationId>,
}

/// Failure to choose a setup pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    /// Neither side of the pair was prepared.
    #[error("no capability: selected scope prepared neither environment nor codegen")]
    NoCapability,
}

impl From<ResolveError> for dx_error::DxError {
    fn from(error: ResolveError) -> Self {
        Self::failure(error.to_string())
    }
}

/// Failure to read the setup scope from targets.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScopeError {
    /// More than one target was given.
    #[error("expected at most one target, found {count}")]
    MultipleTargets {
        /// Number of targets given.
        count: usize,
    },
    /// The target is not an exact label.
    #[error("invalid target {value:?}: want an exact // or @ label")]
    NotTargetLabel {
        /// The rejected target.
        value: String,
    },
    /// The target is a pattern.
    #[error("invalid target {value:?}: patterns never select setup")]
    TargetPattern {
        /// The rejected target.
        value: String,
    },
}

/// Environment and generated generations that are selected together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupPair {
    /// The environment generation.
    pub environment: GenerationId,
    /// The generated-code generation.
    pub generated: GenerationId,
}

/// The targets that setup covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupScope {
    /// One exact target label.
    Exact(String),
    /// The whole repository.
    Repository,
}

/// Reads the setup scope from command-line targets.
///
/// # Errors
/// Returns an error when more than one target is given or the target is not an exact label.
#[inline]
pub fn resolve_scope(targets: &[String]) -> Result<SetupScope, ScopeError> {
    match resolve_exact_target(targets) {
        Ok(None) => Ok(SetupScope::Repository),
        Ok(Some(label)) => Ok(SetupScope::Exact(label)),
        Err(ExactScopeError::MultipleTargets { count }) => {
            Err(ScopeError::MultipleTargets { count })
        }
        Err(ExactScopeError::TargetPattern { value }) => Err(ScopeError::TargetPattern { value }),
        Err(ExactScopeError::NotTargetLabel { value }) => Err(ScopeError::NotTargetLabel { value }),
    }
}

/// Picks the next pair from what was prepared and what is current.
///
/// # Errors
/// Returns an error when neither side was prepared.
#[inline]
pub fn resolve_pair(inputs: PairInputs) -> Result<SetupPair, ResolveError> {
    let PairInputs {
        current,
        empty_environment,
        empty_generated,
        prepared_environment,
        prepared_generated,
    } = inputs;
    match (prepared_environment, prepared_generated) {
        (None, None) => Err(ResolveError::NoCapability),
        (environment, generated) => {
            let (current_environment, current_generated) = current.map_or((None, None), |pair| {
                (Some(pair.environment), Some(pair.generated))
            });
            Ok(SetupPair {
                environment: environment
                    .or(current_environment)
                    .unwrap_or(empty_environment),
                generated: generated.or(current_generated).unwrap_or(empty_generated),
            })
        }
    }
}

/// Returns the text that the setup digest covers.
#[inline]
#[must_use]
pub fn setup_fingerprint(pair: &SetupPair) -> String {
    format!(
        "dx-setup/v0\n{}\n{}\n",
        pair.environment.as_str(),
        pair.generated.as_str()
    )
}

/// Returns the digest of a setup pair.
#[inline]
#[must_use]
pub fn setup_digest(pair: &SetupPair) -> [u8; 32] {
    digest(setup_fingerprint(pair).as_bytes())
}

/// Returns the hex digest of a setup pair.
#[inline]
#[must_use]
pub fn setup_hex(pair: &SetupPair) -> String {
    dx_digest::to_hex(&setup_digest(pair))
}

fn expected_environment_target(pair: &SetupPair) -> String {
    format!(
        "../../{}/{}/",
        ENVIRONMENTS_DIR_NAME,
        pair.environment.as_str()
    )
}

fn expected_generated_target(pair: &SetupPair) -> String {
    format!("../../{}/{}/", GENERATED_DIR_NAME, pair.generated.as_str())
}

fn map_lock_error(error: LockError) -> CommitError {
    match error {
        LockError::Busy { path, holder } => CommitError::Busy { holder, path },
        LockError::LockFailed { path, reason } => CommitError::LockFailed { path, reason },
    }
}

fn map_commit_error(error: StageError) -> CommitError {
    match error {
        StageError::Foreign { reason, .. } | StageError::Install { reason } => {
            CommitError::Install { reason }
        }
    }
}

fn acquire_setup_commit_lock(dx_dir: &Path, timeout: Duration) -> Result<CommitLock, CommitError> {
    acquire_commit_lock(&ManagedRoot::new(dx_dir.to_path_buf()), timeout).map_err(map_lock_error)
}

fn generation_from_link_target(target: &Path) -> Option<GenerationId> {
    let text = target.file_name().and_then(|name| name.to_str())?;
    GenerationId::new(text).ok()
}

fn read_record_side(current: &Path, link: &str) -> Result<(PathBuf, GenerationId), CommitError> {
    let path = current.join(link);
    let target = fs::read_link(&path).map_err(|error| CommitError::CurrentInvalid {
        reason: format!("cannot read {}: {error}", path.display()),
    })?;
    match generation_from_link_target(&target) {
        Some(generation) => Ok((target, generation)),
        None => Err(CommitError::CurrentInvalid {
            reason: format!(
                "{} points at {}, want a generation digest",
                path.display(),
                target.display()
            ),
        }),
    }
}

fn foreign_parent(workspace_root: &Path) -> Option<PathBuf> {
    let dx = state::dx_dir(workspace_root);
    let local = state::local_dir(workspace_root);
    let setups = local.join(SETUPS_DIR_NAME);
    [dx, local, setups]
        .into_iter()
        .find(|dir| fs::metadata(dir).is_ok_and(|meta| !meta.is_dir()))
}

/// Reads the pair that the current link selects.
///
/// # Errors
/// Returns an error when the workspace root is missing or the current link is foreign or malformed.
#[inline]
pub fn read_current_pair(workspace_root: &Path) -> Result<Option<SetupPair>, CommitError> {
    if !workspace_root.is_dir() {
        return Err(CommitError::WorkspaceRoot {
            path: workspace_root.to_path_buf(),
        });
    }
    let current = state::local_dir(workspace_root)
        .join(SETUPS_DIR_NAME)
        .join(CURRENT_LINK_NAME);
    let meta = match fs::symlink_metadata(&current) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return match foreign_parent(workspace_root) {
                Some(path) => Err(CommitError::CurrentInvalid {
                    reason: format!(
                        "{} is not a directory; refusing to adopt foreign state",
                        path.display()
                    ),
                }),
                None => Ok(None),
            };
        }
        Err(error) => {
            return Err(CommitError::CurrentInvalid {
                reason: format!("cannot inspect {}: {error}", current.display()),
            });
        }
    };
    if !meta.file_type().is_symlink() {
        return Err(CommitError::CurrentInvalid {
            reason: format!(
                "{} is not a symlink; refusing to adopt foreign state",
                current.display()
            ),
        });
    }
    let pointer_target = fs::read_link(&current).map_err(|error| CommitError::CurrentInvalid {
        reason: format!("cannot read {}: {error}", current.display()),
    })?;
    let (environment_target, environment) = read_record_side(&current, ENVIRONMENT_LINK_NAME)?;
    let (generated_target, generated) = read_record_side(&current, GENERATED_LINK_NAME)?;
    let pair = SetupPair {
        environment,
        generated,
    };
    let in_layout = environment_target.to_str()
        == Some(expected_environment_target(&pair).as_str())
        && generated_target.to_str() == Some(expected_generated_target(&pair).as_str());
    if !in_layout {
        return Err(CommitError::CurrentInvalid {
            reason: format!(
                "{} links leave the setup layout; refusing to adopt foreign state",
                current.display()
            ),
        });
    }
    let want = setup_hex(&pair);
    if pointer_target.to_str() != Some(want.as_str()) {
        return Err(CommitError::CurrentInvalid {
            reason: format!(
                "{} points at {}, want setup {want:?}; refusing foreign or digest-spoofed state",
                current.display(),
                pointer_target.display()
            ),
        });
    }
    Ok(Some(pair))
}

fn ensure_setup_record(setups_dir: &Path, pair: &SetupPair) -> Result<PathBuf, CommitError> {
    let record = setups_dir.join(setup_hex(pair));
    if record.exists() {
        let environment = fs::read_link(record.join(ENVIRONMENT_LINK_NAME)).map_err(|error| {
            CommitError::RecordMismatch {
                reason: format!("existing record {} is malformed: {error}", record.display()),
            }
        })?;
        let generated = fs::read_link(record.join(GENERATED_LINK_NAME)).map_err(|error| {
            CommitError::RecordMismatch {
                reason: format!("existing record {} is malformed: {error}", record.display()),
            }
        })?;
        if environment.as_os_str().to_string_lossy().as_ref() != expected_environment_target(pair)
            || generated.as_os_str().to_string_lossy().as_ref() != expected_generated_target(pair)
        {
            return Err(CommitError::RecordMismatch {
                reason: format!(
                    "existing record {} does not match the committing pair; refusing to replace it",
                    record.display()
                ),
            });
        }
        return Ok(record);
    }
    fs::create_dir_all(&record).map_err(|error| CommitError::Install {
        reason: format!("cannot create {}: {error}", record.display()),
    })?;
    let created = |link: &str, target: &str| {
        create_pointer(
            Path::new(target),
            &record.join(link),
            PointerKind::Directory,
        )
        .map_err(|error| CommitError::Install {
            reason: format!("cannot stage setup link '{link}': {error}"),
        })
    };
    if let Err(error) = created(ENVIRONMENT_LINK_NAME, &expected_environment_target(pair))
        .and_then(|()| created(GENERATED_LINK_NAME, &expected_generated_target(pair)))
    {
        dx_atomic_fs::discard_dir(&record);
        return Err(error);
    }
    Ok(record)
}

fn install_and_swap(
    setups_dir: &Path,
    prior: Option<&SetupPair>,
    pair: &SetupPair,
) -> Result<CommitOutcome, CommitError> {
    fs::create_dir_all(setups_dir).map_err(|error| CommitError::Install {
        reason: format!("cannot create {}: {error}", setups_dir.display()),
    })?;
    let current = setups_dir.join(CURRENT_LINK_NAME);
    let stage = setups_dir.join(CURRENT_STAGE_NAME);
    clear_stale_stage(&stage).map_err(map_commit_error)?;
    let record_name = setup_hex(pair);
    let _record: PathBuf = ensure_setup_record(setups_dir, pair)?;
    if prior == Some(pair) {
        return Ok(CommitOutcome::AlreadyCurrent);
    }
    let fresh = prior.is_none();
    publish_pointer_swap(&PointerSwap {
        current,
        kind: PointerKind::Directory,
        stage,
        target: record_name.into(),
    })
    .map_err(map_commit_error)?;
    if fresh {
        Ok(CommitOutcome::InstalledFresh)
    } else {
        Ok(CommitOutcome::InstalledReplacement)
    }
}

/// Installs a pair as current.
///
/// # Errors
/// Returns an error when the lock, the record or the link swap fails.
#[inline]
pub fn commit_pair(workspace_root: &Path, pair: &SetupPair) -> Result<CommitOutcome, CommitError> {
    commit_pair_with_timeout(workspace_root, pair, COMMIT_LOCK_TIMEOUT)
}

/// Installs a pair as current, waiting up to `timeout` for the lock.
///
/// # Errors
/// Returns an error when the lock, the record or the link swap fails.
#[inline]
pub fn commit_pair_with_timeout(
    workspace_root: &Path,
    pair: &SetupPair,
    timeout: Duration,
) -> Result<CommitOutcome, CommitError> {
    if !workspace_root.is_dir() {
        return Err(CommitError::WorkspaceRoot {
            path: workspace_root.to_path_buf(),
        });
    }
    let dx_dir = state::local_dir(workspace_root);
    fs::create_dir_all(&dx_dir).map_err(|error| CommitError::Install {
        reason: format!("cannot create {}: {error}", dx_dir.display()),
    })?;
    let _lock = acquire_setup_commit_lock(&dx_dir, timeout)?;
    let setups_dir = dx_dir.join(SETUPS_DIR_NAME);
    let prior = read_current_pair(workspace_root)?;
    install_and_swap(&setups_dir, prior.as_ref(), pair)
}

/// Resolves and installs the pair for prepared sides.
///
/// # Errors
/// Returns an error when no side was prepared or the install fails.
#[inline]
pub fn commit_prepared(
    workspace_root: &Path,
    sides: PreparedSides,
) -> Result<(SetupPair, CommitOutcome), CommitError> {
    commit_prepared_with_timeout(workspace_root, sides, COMMIT_LOCK_TIMEOUT)
}

/// Resolves and installs the pair for prepared sides, waiting up to `timeout` for the lock.
///
/// # Errors
/// Returns an error when no side was prepared or the install fails.
#[inline]
pub fn commit_prepared_with_timeout(
    workspace_root: &Path,
    sides: PreparedSides,
    timeout: Duration,
) -> Result<(SetupPair, CommitOutcome), CommitError> {
    if !workspace_root.is_dir() {
        return Err(CommitError::WorkspaceRoot {
            path: workspace_root.to_path_buf(),
        });
    }
    let dx_dir = state::local_dir(workspace_root);
    fs::create_dir_all(&dx_dir).map_err(|error| CommitError::Install {
        reason: format!("cannot create {}: {error}", dx_dir.display()),
    })?;
    let _lock = acquire_setup_commit_lock(&dx_dir, timeout)?;
    let current = read_current_pair(workspace_root)?;
    let PreparedSides {
        empty_environment,
        empty_generated,
        prepared_environment,
        prepared_generated,
    } = sides;
    let pair = resolve_pair(PairInputs {
        current,
        empty_environment,
        empty_generated,
        prepared_environment,
        prepared_generated,
    })
    .map_err(|ResolveError::NoCapability| CommitError::NoCapability)?;
    let setups_dir = dx_dir.join(SETUPS_DIR_NAME);
    let prior = read_current_pair(workspace_root)?;
    let outcome = install_and_swap(&setups_dir, prior.as_ref(), &pair)?;
    Ok((pair, outcome))
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
