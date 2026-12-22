pub mod prune;

use core::time::Duration;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use dx_atomic_fs::commit::{
    CommitError as StageError, CommitLock, LockError, ManagedRoot, PointerSwap,
    acquire_commit_lock, busy_message, clear_stale_stage, publish_pointer_swap,
};
use dx_atomic_fs::lease::GenerationUse;
use dx_atomic_fs::{EntryKind, PointerKind, classify, create_pointer};
use dx_digest::blake3 as digest;
use dx_path::host::Os;
use dx_path::state;
use dx_roots::{ExactScopeError, resolve_exact_target};

pub const COMMIT_LOCK_TIMEOUT: Duration = Duration::from_secs(10);

pub const CURRENT_LINK_NAME: &str = state::CURRENT;

pub const CURRENT_STAGE_NAME: &str = state::CURRENT_NEXT;

pub const ENV_ARTIFACTS_DIR: &str = "artifacts";

pub const ENV_VALUES_FILE: &str = "values.json";

pub const ENVIRONMENTS_DIR_NAME: &str = GenerationUse::Environment.dir_name();

pub const ENVIRONMENT_LINK_NAME: &str = "environment";

pub const GENERATED_DIR_NAME: &str = GenerationUse::Generated.dir_name();

pub const GENERATED_LINK_NAME: &str = "generated";

pub const SETUPS_DIR_NAME: &str = state::SETUPS;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommitError {
    #[error("{}", busy_message(path, holder.as_deref()))]
    Busy {
        holder: Option<String>,
        path: PathBuf,
    },
    #[error("invalid current selection: {reason}")]
    CurrentInvalid { reason: String },
    #[error("install failed: {reason}")]
    Install { reason: String },
    #[error("cannot lock {}: {reason}", path.display())]
    LockFailed { path: PathBuf, reason: String },
    #[error("no capability: selected scope prepared neither environment nor codegen")]
    NoCapability,
    #[error("record mismatch: {reason}")]
    RecordMismatch { reason: String },
    #[error("invalid workspace root {}: missing or not a directory", path.display())]
    WorkspaceRoot { path: PathBuf },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitOutcome {
    AlreadyCurrent,
    InstalledFresh,
    InstalledReplacement,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationId(String);

impl GenerationId {
    #[inline]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[inline]
    #[must_use]
    pub fn from_digest(digest: dx_digest::RawDigest) -> Self {
        Self(dx_digest::to_hex(&digest))
    }

    #[inline]
    pub fn new(id: &str) -> Result<Self, GenerationIdError> {
        if dx_digest::is_hex(id) {
            Ok(Self(id.to_owned()))
        } else {
            Err(GenerationIdError(id.to_owned()))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid generation id {0:?}: want 64 lowercase hex chars")]
pub struct GenerationIdError(String);

#[derive(Debug)]
pub struct PairInputs {
    pub current: Option<SetupPair>,
    pub empty_environment: GenerationId,
    pub empty_generated: GenerationId,
    pub prepared_environment: Option<GenerationId>,
    pub prepared_generated: Option<GenerationId>,
}

#[derive(Debug)]
pub struct PreparedSides {
    pub empty_environment: GenerationId,
    pub empty_generated: GenerationId,
    pub prepared_environment: Option<GenerationId>,
    pub prepared_generated: Option<GenerationId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    #[error("no capability: selected scope prepared neither environment nor codegen")]
    NoCapability,
}

impl From<ResolveError> for dx_error::DxError {
    #[inline]
    fn from(error: ResolveError) -> Self {
        Self::failure(error.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScopeError {
    #[error("expected at most one target, found {count}")]
    MultipleTargets { count: usize },
    #[error("invalid target {value:?}: want an exact // or @ label")]
    NotTargetLabel { value: String },
    #[error("invalid target {value:?}: patterns never select setup")]
    TargetPattern { value: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupPair {
    pub environment: GenerationId,
    pub generated: GenerationId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupScope {
    Exact(String),
    Repository,
}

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

#[inline]
#[must_use]
pub fn setup_fingerprint(pair: &SetupPair) -> String {
    format!(
        "dx-setup/v0\n{}\n{}\n",
        pair.environment.as_str(),
        pair.generated.as_str()
    )
}

#[inline]
#[must_use]
pub fn setup_digest(pair: &SetupPair) -> [u8; 32] {
    digest(setup_fingerprint(pair).as_bytes())
}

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

fn is_layout_target(target: &Path, base: &Path, want: &str, os: Os) -> bool {
    if target.is_absolute() {
        return normal_components(target) == normal_components(&base.join(want));
    }
    target.to_str().is_some_and(|text| {
        let text = if os == Os::Windows {
            text.replace('\\', "/")
        } else {
            text.to_owned()
        };
        text.trim_end_matches('/') == want.trim_end_matches('/')
    })
}

fn normal_components(path: &Path) -> Vec<&std::ffi::OsStr> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => parts.push(name),
            Component::ParentDir => drop(parts.pop()),
            Component::Prefix(_) | Component::RootDir | Component::CurDir => {}
        }
    }
    parts
}

fn setups_dir_of(current: &Path) -> &Path {
    current.parent().unwrap_or(current)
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
    let cache = workspace_root.join(state::CACHE_DIR);
    let local = state::local_dir(workspace_root);
    let setups = local.join(SETUPS_DIR_NAME);
    [cache, local, setups]
        .into_iter()
        .find(|dir| fs::metadata(dir).is_ok_and(|meta| !meta.is_dir()))
}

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
    match fs::symlink_metadata(&current) {
        Ok(_) => {}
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
    }
    if classify(&current).ok() != Some(EntryKind::Link) {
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
    let in_layout = is_layout_target(
        &environment_target,
        &current,
        &expected_environment_target(&pair),
        Os::host(),
    ) && is_layout_target(
        &generated_target,
        &current,
        &expected_generated_target(&pair),
        Os::host(),
    );
    if !in_layout {
        return Err(CommitError::CurrentInvalid {
            reason: format!(
                "{} links leave the setup layout; refusing to adopt foreign state",
                current.display()
            ),
        });
    }
    let want = setup_hex(&pair);
    if !is_layout_target(&pointer_target, setups_dir_of(&current), &want, Os::host()) {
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
        let host = Os::host();
        if !is_layout_target(
            &environment,
            &record,
            &expected_environment_target(pair),
            host,
        ) || !is_layout_target(&generated, &record, &expected_generated_target(pair), host)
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

#[inline]
pub fn commit_pair(workspace_root: &Path, pair: &SetupPair) -> Result<CommitOutcome, CommitError> {
    commit_pair_with_timeout(workspace_root, pair, COMMIT_LOCK_TIMEOUT)
}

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

#[inline]
pub fn commit_prepared(
    workspace_root: &Path,
    sides: PreparedSides,
) -> Result<(SetupPair, CommitOutcome), CommitError> {
    commit_prepared_with_timeout(workspace_root, sides, COMMIT_LOCK_TIMEOUT)
}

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
