#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![cfg_attr(
    test,
    expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )
)]
//! Installs the staged tool tree into the workspace `.dx/local/bin`.

use core::iter;
use core::time::Duration;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use dx_atomic_fs::commit::{
    CommitError, LockError, ManagedRoot, TreeSwap, acquire_commit_lock, busy_message,
    publish_tree_swap, recover_tree_swap,
};
use dx_path::{host, state};
use marker_proto::dx::env::v1::{EnvIdentity, EnvMarker, ToolEntry};
use prost::Message as _;
use serde::Deserialize;

/// Directory name of the installed tool tree.
pub const BIN_DIR_NAME: &str = state::BIN;
const IDENTITY_LEN: usize = 32;
/// Default time to wait for the commit lock.
pub const LOCK_TIMEOUT: Duration = Duration::from_secs(10);
const MARKER_FILE_NAME: &str = ".rules_dx_managed";
const PREV_DIR_NAME: &str = state::BIN_PREV;
const STAGE_DIR_NAME: &str = state::BIN_NEXT;

/// One tool the staged tree provides.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ToolPlan {
    /// Logical binary name.
    pub bin_name: String,
    /// File names the tool takes on this host.
    pub host_names: Vec<String>,
    /// Owner that provides the tool.
    pub owner: String,
}

#[derive(Deserialize)]
struct StagedMetadata {
    tools: Vec<StagedTool>,
}

#[derive(Deserialize)]
struct StagedTool {
    #[serde(default)]
    aliases: Vec<String>,
    bin_name: String,
    host_names: Vec<String>,
    owner: String,
}

/// Failure to install the staged tree.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EnvError {
    #[error("{}", busy_message(path, holder.as_deref()))]
    /// Another process holds the commit lock.
    Busy {
        /// Holder of the lock, when known.
        holder: Option<String>,
        /// Locked path.
        path: PathBuf,
    },
    #[error("installation failed: {reason}")]
    /// Installing the tree failed.
    Install {
        /// What failed.
        reason: String,
    },
    #[error("staged tool is invalid: {reason}")]
    /// A staged tool entry is invalid.
    InvalidTool {
        /// What is invalid.
        reason: String,
    },
    #[error("cannot lock {path}: {reason}", path = path.display())]
    /// The commit lock could not be taken.
    LockFailed {
        /// Path of the lock.
        path: PathBuf,
        /// What failed.
        reason: String,
    },
    #[error("installed marker is invalid: {reason}")]
    /// The installed marker is unreadable.
    MarkerInvalid {
        /// What is wrong with the marker.
        reason: String,
    },
    #[error("staged tree is unusable: {reason}")]
    /// The staged tree is unusable.
    Staged {
        /// What is wrong with the staged tree.
        reason: String,
    },
    #[error("symlinks are unusable on this host: {detail}")]
    /// The host cannot create symlinks.
    SymlinkUnsupported {
        /// Guidance for the user.
        detail: String,
    },
    #[error("refusing to touch unmanaged {path}: {detail}", path = path.display())]
    /// The target holds state this tool did not create.
    Unmanaged {
        /// Why the path is unmanaged.
        detail: String,
        /// The unmanaged path.
        path: PathBuf,
    },
    #[error("workspace root {path} is not a directory", path = path.display())]
    /// The workspace root is not a directory.
    WorkspaceRoot {
        /// The workspace root.
        path: PathBuf,
    },
}

impl From<LockError> for EnvError {
    #[inline]
    fn from(error: LockError) -> Self {
        match error {
            LockError::Busy { path, holder } => Self::Busy { holder, path },
            LockError::LockFailed { path, reason } => Self::LockFailed { path, reason },
        }
    }
}

impl From<CommitError> for EnvError {
    #[inline]
    fn from(error: CommitError) -> Self {
        match error {
            CommitError::Install { reason } => Self::Install { reason },
            CommitError::Foreign { path, reason } => Self::Unmanaged {
                detail: reason,
                path,
            },
        }
    }
}

/// Inputs for [`refresh`].
#[derive(Debug)]
#[non_exhaustive]
pub struct RefreshOptions {
    /// How long to wait for the commit lock.
    pub lock_timeout: Duration,
    /// Host operating system name.
    pub os: &'static str,
    /// Directory holding the staged tool links.
    pub staged_bin: PathBuf,
    /// Staged metadata JSON file.
    pub staged_metadata: PathBuf,
    /// Workspace root to install into.
    pub workspace_root: PathBuf,
}

impl RefreshOptions {
    /// Builds options for one refresh.
    #[inline]
    #[must_use]
    pub const fn new(
        lock_timeout: Duration,
        os: &'static str,
        staged_bin: PathBuf,
        staged_metadata: PathBuf,
        workspace_root: PathBuf,
    ) -> Self {
        Self {
            lock_timeout,
            os,
            staged_bin,
            staged_metadata,
            workspace_root,
        }
    }
}

/// What [`refresh`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RefreshOutcome {
    /// The installed tree already matched.
    AlreadyCurrent,
    /// No tree existed; a new one was installed.
    InstalledFresh,
    /// An existing managed tree was replaced.
    InstalledReplacement,
}

impl RefreshOutcome {
    /// Renders the one-line report for this outcome.
    #[inline]
    #[must_use]
    pub fn message(self, count: usize, identity: &str) -> String {
        match self {
            Self::AlreadyCurrent => {
                format!("dx sync: already current (.dx/local/bin {identity})")
            }
            Self::InstalledFresh => {
                format!("dx sync: installed {count} tool(s) (.dx/local/bin {identity})")
            }
            Self::InstalledReplacement => {
                format!(
                    "dx sync: replaced managed tree with {count} tool(s) (.dx/local/bin {identity})"
                )
            }
        }
    }
}

fn canonical_identity_bytes(tools: &[ToolPlan]) -> Vec<u8> {
    let mut sorted: Vec<&ToolPlan> = tools.iter().collect();
    sorted.sort_by(|left, right| {
        left.bin_name
            .cmp(&right.bin_name)
            .then_with(|| left.owner.cmp(&right.owner))
    });
    let identity = EnvIdentity {
        tools: sorted
            .iter()
            .map(|tool| {
                let mut host_names = tool.host_names.clone();
                host_names.sort();
                ToolEntry {
                    bin_name: tool.bin_name.clone(),
                    owner: tool.owner.clone(),
                    host_names,
                }
            })
            .collect(),
    };
    identity.encode_to_vec()
}

fn identity_digest(canonical: &[u8]) -> [u8; 32] {
    dx_digest::blake3(canonical)
}

/// Hex digest of the tool set.
#[inline]
#[must_use]
pub fn identity_hex(tools: &[ToolPlan]) -> String {
    dx_digest::to_hex(&identity_digest(&canonical_identity_bytes(tools)))
}

#[must_use]
fn encode_marker(identity: &[u8; 32]) -> Vec<u8> {
    EnvMarker {
        identity: identity.to_vec(),
    }
    .encode_to_vec()
}

fn decode_marker(bytes: &[u8]) -> Result<[u8; 32], EnvError> {
    let marker = EnvMarker::decode(bytes).map_err(|error| EnvError::MarkerInvalid {
        reason: format!("not a valid marker: {error}"),
    })?;
    if marker.identity.len() != IDENTITY_LEN {
        return Err(EnvError::MarkerInvalid {
            reason: format!(
                "identity is {} bytes, want {IDENTITY_LEN}",
                marker.identity.len()
            ),
        });
    }
    let mut identity = [0u8; IDENTITY_LEN];
    identity.copy_from_slice(&marker.identity);
    Ok(identity)
}

/// Parses and validates the staged metadata JSON.
///
/// # Errors
///
/// Returns an error when the JSON is malformed or any tool entry is invalid.
#[inline]
pub fn parse_staged(text: &str, windows: bool) -> Result<Vec<ToolPlan>, EnvError> {
    let metadata: StagedMetadata =
        serde_json::from_str(text).map_err(|error| EnvError::Staged {
            reason: format!("metadata is not valid JSON: {error}"),
        })?;
    if metadata.tools.is_empty() {
        return Err(EnvError::InvalidTool {
            reason: "metadata carries no tools".to_owned(),
        });
    }
    let mut claimed: Vec<(String, String)> = Vec::new();
    metadata
        .tools
        .iter()
        .map(|tool| {
            if tool.bin_name.is_empty() {
                return Err(EnvError::InvalidTool {
                    reason: "tool with empty bin_name".to_owned(),
                });
            }
            if tool.owner.is_empty() {
                return Err(EnvError::InvalidTool {
                    reason: format!("tool '{}' has an empty owner", tool.bin_name),
                });
            }
            if tool.host_names.is_empty() {
                return Err(EnvError::InvalidTool {
                    reason: format!("tool '{}' has no host names", tool.bin_name),
                });
            }
            let logical: Vec<&String> = iter::once(&tool.bin_name)
                .chain(tool.aliases.iter())
                .collect();
            for name in &logical {
                validate_logical_name(&tool.bin_name, name)?;
            }
            let mut expected: Vec<String> = logical
                .iter()
                .map(|name| host::host_filename_for(name, windows))
                .collect();
            let mut declared = tool.host_names.clone();
            expected.sort();
            declared.sort();
            if declared != expected {
                return Err(EnvError::InvalidTool {
                    reason: format!(
                        "tool '{}' declares host names {:?} but its logical names map to {:?}",
                        tool.bin_name, tool.host_names, expected
                    ),
                });
            }
            for name in &tool.host_names {
                let key = name.to_lowercase();
                if let Some(other) = claimed
                    .iter()
                    .find(|pair| pair.0 == key)
                    .map(|pair| &pair.1)
                {
                    return Err(EnvError::InvalidTool {
                        reason: format!(
                            "host name '{name}' of tool '{}' collides with tool '{other}'",
                            tool.bin_name
                        ),
                    });
                }
                claimed.push((key, tool.bin_name.clone()));
            }
            Ok(ToolPlan {
                bin_name: tool.bin_name.clone(),
                owner: tool.owner.clone(),
                host_names: tool.host_names.clone(),
            })
        })
        .collect()
}

fn validate_logical_name(bin_name: &str, name: &str) -> Result<(), EnvError> {
    let bad = |why: &str| EnvError::InvalidTool {
        reason: format!("tool '{bin_name}' has invalid name '{name}': {why}"),
    };
    if name.is_empty() {
        return Err(bad("must be a non-empty single path component"));
    }
    if name == "." || name == ".." {
        return Err(bad("must not be '.' or '..'"));
    }
    if name.contains('/') || name.contains('\\') {
        return Err(bad("must not contain '/' or '\\'"));
    }
    if name.chars().any(|ch| ch.is_control() || ch == ':') {
        return Err(bad("must not contain control characters or ':'"));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err(bad("must not end with '.' or a space"));
    }
    let lower = name.to_lowercase();
    if lower == MARKER_FILE_NAME {
        return Err(bad("is reserved for the provenance marker"));
    }
    if let Some(suffix) = host::executable_suffix(&lower) {
        return Err(bad(&format!(
            "must not carry an executable suffix (found '{suffix}')"
        )));
    }
    if host::is_reserved_device(name) {
        let stem = lower.split('.').next().unwrap_or_default();
        return Err(bad(&format!("stem '{stem}' is reserved on Windows")));
    }
    Ok(())
}

/// Checks that the host can create symlinks in `dir`.
///
/// # Errors
///
/// Returns the I/O error when the probe link cannot be created.
#[inline]
pub fn probe_symlink(dir: &Path) -> io::Result<()> {
    let link = dir.join("symlink.probe");
    match fs::remove_file(&link) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    symlink_entry(&PathBuf::from("symlink.target"), &link)?;
    dx_atomic_fs::discard_file(&link);
    Ok(())
}

#[cfg(windows)]
fn symlink_entry(target: &Path, link: &Path) -> io::Result<()> {
    use std::os::windows::fs::symlink_file;
    symlink_file(target, link)
}

#[cfg(not(windows))]
fn symlink_entry(target: &Path, link: &Path) -> io::Result<()> {
    use std::os::unix::fs::symlink;
    symlink(target, link)
}

fn symlink_guidance(os: &str) -> &'static str {
    if os == "windows" {
        return "enable Developer Mode or grant SeCreateSymbolicLinkPrivilege (Create symbolic links) so symlink creation works, then retry; no changes were made";
    }
    "symlink creation failed: check the filesystem and permissions, then retry; no changes were made"
}

/// Installs the staged tree into the workspace when it differs.
///
/// # Errors
///
/// Returns an error when the staged tree is unusable, the lock is unavailable, or
/// the installed tree is not managed by this tool.
#[inline]
pub fn refresh(
    options: &RefreshOptions,
    probe: &dyn Fn(&Path) -> io::Result<()>,
) -> Result<RefreshOutcome, EnvError> {
    let text = fs::read_to_string(&options.staged_metadata).map_err(|error| EnvError::Staged {
        reason: format!(
            "cannot read staged metadata {}: {error}",
            options.staged_metadata.display()
        ),
    })?;
    let tools = parse_staged(&text, options.os == "windows")?;
    let staged = read_staged_links(&options.staged_bin, &tools)?;
    if !options.workspace_root.is_dir() {
        return Err(EnvError::WorkspaceRoot {
            path: options.workspace_root.clone(),
        });
    }
    let dx_dir = state::local_dir(&options.workspace_root);
    fs::create_dir_all(&dx_dir).map_err(|error| EnvError::Install {
        reason: format!("cannot create {}: {error}", dx_dir.display()),
    })?;
    let _lock = acquire_commit_lock(&ManagedRoot::new(dx_dir.clone()), options.lock_timeout)?;
    probe(&dx_dir).map_err(|error| EnvError::SymlinkUnsupported {
        detail: format!("{}: {error}", symlink_guidance(options.os)),
    })?;
    let bin_dir = dx_dir.join(BIN_DIR_NAME);
    let prev_dir = dx_dir.join(PREV_DIR_NAME);
    let stage_dir = dx_dir.join(STAGE_DIR_NAME);
    let swap = TreeSwap {
        current: bin_dir.clone(),
        retired: prev_dir.clone(),
        stage: stage_dir.clone(),
    };
    recover_tree_swap(&swap)?;
    if prev_dir.exists() {
        fs::remove_dir_all(&prev_dir).map_err(|error| EnvError::Install {
            reason: format!("cannot clear stale {}: {error}", prev_dir.display()),
        })?;
    }
    let current = read_current_identity(&bin_dir)?;
    let candidate = identity_digest(&canonical_identity_bytes(&tools));
    if current == Some(candidate) && verify_installed(&bin_dir, &staged)? {
        dx_atomic_fs::discard_dir(&stage_dir);
        return Ok(RefreshOutcome::AlreadyCurrent);
    }
    let fresh = current.is_none();
    stage_tree(&stage_dir, &staged, &candidate)?;
    publish_tree_swap(&swap)?;
    if fresh {
        Ok(RefreshOutcome::InstalledFresh)
    } else {
        Ok(RefreshOutcome::InstalledReplacement)
    }
}

fn read_staged_links(
    staged_bin: &Path,
    tools: &[ToolPlan],
) -> Result<Vec<(String, PathBuf)>, EnvError> {
    let mut staged = Vec::new();
    for tool in tools {
        for name in &tool.host_names {
            let link = staged_bin.join(name);
            let target = fs::read_link(&link).map_err(|error| EnvError::Staged {
                reason: format!(
                    "staged link {} is unreadable or not a symlink: {error}",
                    link.display()
                ),
            })?;
            let absolute = link.parent().unwrap_or(staged_bin).join(&target);
            let canonical = fs::canonicalize(&absolute).map_err(|error| EnvError::Staged {
                reason: format!(
                    "staged link {} has an unresolvable target: {error}",
                    link.display()
                ),
            })?;
            staged.push((name.clone(), canonical));
        }
    }
    Ok(staged)
}

fn read_current_identity(bin_dir: &Path) -> Result<Option<[u8; 32]>, EnvError> {
    let meta = match fs::symlink_metadata(bin_dir) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(EnvError::Unmanaged {
                path: bin_dir.to_path_buf(),
                detail: format!("cannot inspect installed tree: {error}"),
            });
        }
    };
    if meta.file_type().is_symlink() {
        return Err(unmanaged(
            bin_dir,
            "is a symlink; refusing to adopt foreign state",
        ));
    }
    if !meta.is_dir() {
        return Err(unmanaged(
            bin_dir,
            "is not a directory; refusing to adopt foreign state",
        ));
    }
    let marker_path = bin_dir.join(MARKER_FILE_NAME);
    if !marker_path.exists() {
        return Err(unmanaged(bin_dir, "exists without a provenance marker"));
    }
    let bytes = fs::read(&marker_path).map_err(|error| EnvError::Unmanaged {
        path: bin_dir.to_path_buf(),
        detail: format!("provenance marker is unreadable: {error}"),
    })?;
    match decode_marker(&bytes) {
        Ok(identity) => Ok(Some(identity)),
        Err(other) => Err(EnvError::Unmanaged {
            path: bin_dir.to_path_buf(),
            detail: format!("provenance marker is not ours: {other}"),
        }),
    }
}

fn verify_installed(bin_dir: &Path, staged: &[(String, PathBuf)]) -> Result<bool, EnvError> {
    let entries = fs::read_dir(bin_dir).map_err(|error| EnvError::Unmanaged {
        path: bin_dir.to_path_buf(),
        detail: format!("cannot list installed tree: {error}"),
    })?;
    for listed in entries {
        // LCOV_EXCL_START - reason: read_dir entry errors need a failing filesystem, issue: 8104
        let entry = listed.map_err(|error| EnvError::Unmanaged {
            path: bin_dir.to_path_buf(),
            detail: format!("cannot list installed tree: {error}"),
        })?;
        // LCOV_EXCL_STOP - reason: end read_dir entry errors, issue: 8104
        let name = entry.file_name();
        let known = name == MARKER_FILE_NAME
            || staged
                .iter()
                .any(|pair| name.as_os_str() == pair.0.as_str());
        if !known {
            return Err(unmanaged(
                bin_dir,
                &format!("contains unexpected entry {}", name.to_string_lossy()),
            ));
        }
    }
    for pair in staged {
        let target = &pair.1;
        let link = bin_dir.join(&pair.0);
        match fs::read_link(&link).and_then(fs::canonicalize) {
            Ok(installed) if installed == *target => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

fn present(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn unmanaged(bin_dir: &Path, detail: &str) -> EnvError {
    EnvError::Unmanaged {
        path: bin_dir.to_path_buf(),
        detail: format!(
            "{detail}; remove or rename it so the installer can start from a clean state"
        ),
    }
}

fn stage_tree(
    stage_dir: &Path,
    staged: &[(String, PathBuf)],
    identity: &[u8; 32],
) -> Result<(), EnvError> {
    if present(stage_dir) {
        fs::remove_dir_all(stage_dir).map_err(|error| EnvError::Install {
            reason: format!(
                "cannot clear stale staging {}: {error}",
                stage_dir.display()
            ),
        })?;
    }
    fs::create_dir_all(stage_dir).map_err(|error| EnvError::Install {
        reason: format!("cannot create staging {}: {error}", stage_dir.display()),
    })?;
    dx_atomic_fs::write_atomic(&stage_dir.join(MARKER_FILE_NAME), &encode_marker(identity))
        .map_err(|error| {
            // LCOV_EXCL_START - reason: freshly created staging dir, issue: 1055
            EnvError::Install {
                reason: format!("cannot stage provenance marker: {error}"),
            }
        })?;
    // LCOV_EXCL_STOP - reason: end freshly created staging dir, issue: 1055
    for pair in staged {
        let name = &pair.0;
        symlink_entry(&pair.1, &stage_dir.join(name)).map_err(|error| EnvError::Install {
            reason: format!("cannot stage host name '{name}': {error}"),
        })?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
