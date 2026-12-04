//! Crate root.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![cfg_attr(
    test,
    expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )
)]

use core::time::Duration;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use dx_atomic_fs::commit;
use dx_atomic_fs::commit::CommitError;
use dx_atomic_fs::commit::LockError;
use dx_atomic_fs::commit::ManagedRoot;
use dx_atomic_fs::commit::{TreeSwap, publish_tree_swap, recover_tree_swap};
use dx_path::host;
use dx_path::state;
use dx_path::state::BIN;
use dx_path::state::BIN_NEXT;
use dx_path::state::BIN_PREV;
use marker_proto::dx::env::v1::{EnvIdentity, EnvMarker, ToolEntry};
use prost::Message as _;
use serde::Deserialize;
use std::iter;

/// Marker file name.
pub const MARKER_FILE_NAME: &str = ".rules_dx_managed";
/// Bin dir name.
pub const BIN_DIR_NAME: &str = BIN;
/// Stage dir name.
pub const STAGE_DIR_NAME: &str = BIN_NEXT;
/// Prev dir name.
pub const PREV_DIR_NAME: &str = BIN_PREV;
/// Identity len.
pub const IDENTITY_LEN: usize = 32;
/// Lock timeout.
pub const LOCK_TIMEOUT: Duration = Duration::from_secs(10);

/// Tool plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolPlan {
    /// Bin name.
    pub bin_name: String,
    /// Owner.
    pub owner: String,
    /// Host names.
    pub host_names: Vec<String>,
}

#[derive(Deserialize)]
struct StagedMetadata {
    tools: Vec<StagedTool>,
}

#[derive(Deserialize)]
struct StagedTool {
    bin_name: String,
    owner: String,
    #[serde(default)]
    aliases: Vec<String>,
    host_names: Vec<String>,
}

/// Error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// Workspace root.
    #[error("workspace root {path} is not a directory", path = path.display())]
    WorkspaceRoot { path: PathBuf },
    /// Staged.
    #[error("staged tree is unusable: {reason}")]
    Staged { reason: String },
    /// Invalid tool.
    #[error("staged tool is invalid: {reason}")]
    InvalidTool { reason: String },
    /// Unmanaged.
    #[error("refusing to touch unmanaged {path}: {detail}", path = path.display())]
    Unmanaged { path: PathBuf, detail: String },
    /// Marker invalid.
    #[error("installed marker is invalid: {reason}")]
    MarkerInvalid { reason: String },
    /// Busy.
    #[error("{}", commit::busy_message(path, holder.as_deref()))]
    Busy {
        /// Path.
        path: PathBuf,
        /// Holder.
        holder: Option<String>,
    },
    /// Lock failed.
    #[error("cannot lock {path}: {reason}", path = path.display())]
    LockFailed { path: PathBuf, reason: String },
    /// Symlink unsupported.
    #[error("symlinks are unusable on this host: {detail}")]
    SymlinkUnsupported { detail: String },
    /// Install.
    #[error("installation failed: {reason}")]
    Install { reason: String },
}

impl From<LockError> for Error {
    #[inline]
    fn from(error: LockError) -> Self {
        use dx_atomic_fs::commit::LockError;
        match error {
            LockError::Busy { path, holder } => Self::Busy { path, holder },
            LockError::LockFailed { path, reason } => Self::LockFailed { path, reason },
        }
    }
}

impl From<CommitError> for Error {
    #[inline]
    fn from(error: CommitError) -> Self {
        use dx_atomic_fs::commit::CommitError;
        match error {
            CommitError::Install { reason } => Self::Install { reason },
            CommitError::Foreign { path, reason } => Self::Unmanaged {
                path,
                detail: reason,
            },
        }
    }
}

/// Refresh options.
pub struct RefreshOptions {
    /// Workspace root.
    pub workspace_root: PathBuf,
    /// Staged bin.
    pub staged_bin: PathBuf,
    /// Staged metadata.
    pub staged_metadata: PathBuf,
    /// Str.
    pub os: &'static str,
    /// Lock timeout.
    pub lock_timeout: Duration,
}

/// Refresh outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshOutcome {
    /// Already current.
    AlreadyCurrent,
    /// Installed fresh.
    InstalledFresh,
    /// Installed replacement.
    InstalledReplacement,
}

/// Canonical identity bytes.
#[must_use]
#[inline]
pub fn canonical_identity_bytes(tools: &[ToolPlan]) -> Vec<u8> {
    let mut sorted: Vec<&ToolPlan> = tools.iter().collect();
    sorted.sort_by(|a, b| {
        a.bin_name
            .cmp(&b.bin_name)
            .then_with(|| a.owner.cmp(&b.owner))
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

/// Identity hex.
#[must_use]
#[inline]
pub fn identity_hex(tools: &[ToolPlan]) -> String {
    dx_digest::to_hex(&identity_digest(&canonical_identity_bytes(tools)))
}

/// Encode marker.
#[must_use]
#[inline]
pub fn encode_marker(identity: &[u8; 32]) -> Vec<u8> {
    EnvMarker {
        identity: identity.to_vec(),
    }
    .encode_to_vec()
}

/// Decode marker.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn decode_marker(bytes: &[u8]) -> Result<[u8; 32], Error> {
    let marker = EnvMarker::decode(bytes).map_err(|e| Error::MarkerInvalid {
        reason: format!("not a valid marker: {e}"),
    })?;
    if marker.identity.len() != IDENTITY_LEN {
        return Err(Error::MarkerInvalid {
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

/// Parse staged.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn parse_staged(text: &str, windows: bool) -> Result<Vec<ToolPlan>, Error> {
    let metadata: StagedMetadata = serde_json::from_str(text).map_err(|e| Error::Staged {
        reason: format!("metadata is not valid JSON: {e}"),
    })?;
    if metadata.tools.is_empty() {
        return Err(Error::InvalidTool {
            reason: "metadata carries no tools".to_owned(),
        });
    }
    let mut claimed: Vec<(String, String)> = Vec::new();
    metadata
        .tools
        .iter()
        .map(|tool| {
            if tool.bin_name.is_empty() {
                return Err(Error::InvalidTool {
                    reason: "tool with empty bin_name".to_owned(),
                });
            }
            if tool.owner.is_empty() {
                return Err(Error::InvalidTool {
                    reason: format!("tool '{}' has an empty owner", tool.bin_name),
                });
            }
            if tool.host_names.is_empty() {
                return Err(Error::InvalidTool {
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
                return Err(Error::InvalidTool {
                    reason: format!(
                        "tool '{}' declares host names {:?} but its logical names map to {:?}",
                        tool.bin_name, tool.host_names, expected
                    ),
                });
            }
            for name in &tool.host_names {
                let key = name.to_lowercase();
                if let Some((_, other)) = claimed.iter().find(|(held, _)| *held == key) {
                    return Err(Error::InvalidTool {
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

fn validate_logical_name(bin_name: &str, name: &str) -> Result<(), Error> {
    let bad = |why: &str| Error::InvalidTool {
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
    if name.chars().any(|c| c.is_control() || c == ':') {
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

/// Probe symlink.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn probe_symlink(dir: &Path) -> io::Result<()> {
    let link = dir.join("symlink.probe");
    match fs::remove_file(&link) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    symlink_entry(&PathBuf::from("symlink.target"), &link)?;
    dx_atomic_fs::discard_file(&link);
    Ok(())
}

#[cfg(windows)]
fn symlink_entry(target: &Path, link: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

#[cfg(not(windows))]
fn symlink_entry(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

fn symlink_guidance(os: &str) -> &'static str {
    if os == "windows" {
        return "enable Developer Mode or grant SeCreateSymbolicLinkPrivilege (Create symbolic links) so symlink creation works, then retry; no changes were made";
    }
    "symlink creation failed: check the filesystem and permissions, then retry; no changes were made"
}

/// Refresh.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn refresh(
    options: &RefreshOptions,
    probe: &dyn Fn(&Path) -> io::Result<()>,
) -> Result<RefreshOutcome, Error> {
    let text = fs::read_to_string(&options.staged_metadata).map_err(|e| Error::Staged {
        reason: format!(
            "cannot read staged metadata {}: {e}",
            options.staged_metadata.display()
        ),
    })?;
    let tools = parse_staged(&text, options.os == "windows")?;
    let staged = read_staged_links(&options.staged_bin, &tools)?;
    if !options.workspace_root.is_dir() {
        return Err(Error::WorkspaceRoot {
            path: options.workspace_root.clone(),
        });
    }
    let dx_dir = state::local_dir(&options.workspace_root);
    fs::create_dir_all(&dx_dir).map_err(|e| Error::Install {
        reason: format!("cannot create {}: {e}", dx_dir.display()),
    })?;
    let _lock =
        commit::acquire_commit_lock(&ManagedRoot::new(dx_dir.clone()), options.lock_timeout)?;
    probe(&dx_dir).map_err(|e| Error::SymlinkUnsupported {
        detail: format!("{}: {e}", symlink_guidance(options.os)),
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
        fs::remove_dir_all(&prev_dir).map_err(|e| Error::Install {
            reason: format!("cannot clear stale {}: {e}", prev_dir.display()),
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
) -> Result<Vec<(String, PathBuf)>, Error> {
    let mut staged = Vec::new();
    for tool in tools {
        for name in &tool.host_names {
            let link = staged_bin.join(name);
            let target = fs::read_link(&link).map_err(|e| Error::Staged {
                reason: format!(
                    "staged link {} is unreadable or not a symlink: {e}",
                    link.display()
                ),
            })?;
            let absolute = link.parent().unwrap_or(staged_bin).join(&target);
            let canonical = fs::canonicalize(&absolute).map_err(|e| Error::Staged {
                reason: format!(
                    "staged link {} has an unresolvable target: {e}",
                    link.display()
                ),
            })?;
            staged.push((name.clone(), canonical));
        }
    }
    Ok(staged)
}

fn read_current_identity(bin_dir: &Path) -> Result<Option<[u8; 32]>, Error> {
    let meta = match fs::symlink_metadata(bin_dir) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(Error::Unmanaged {
                path: bin_dir.to_path_buf(),
                detail: format!("cannot inspect installed tree: {e}"),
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
    let bytes = fs::read(&marker_path).map_err(|e| Error::Unmanaged {
        path: bin_dir.to_path_buf(),
        detail: format!("provenance marker is unreadable: {e}"),
    })?;
    match decode_marker(&bytes) {
        Ok(identity) => Ok(Some(identity)),
        Err(other) => Err(Error::Unmanaged {
            path: bin_dir.to_path_buf(),
            detail: format!("provenance marker is not ours: {other}"),
        }),
    }
}

fn verify_installed(bin_dir: &Path, staged: &[(String, PathBuf)]) -> Result<bool, Error> {
    let entries = fs::read_dir(bin_dir).map_err(|e| Error::Unmanaged {
        path: bin_dir.to_path_buf(),
        detail: format!("cannot list installed tree: {e}"),
    })?;
    for entry in entries {
        // LCOV_EXCL_START - reason: read_dir entry errors need a failing filesystem, issue: 8104
        let entry = entry.map_err(|e| Error::Unmanaged {
            path: bin_dir.to_path_buf(),
            detail: format!("cannot list installed tree: {e}"),
        })?;
        // LCOV_EXCL_STOP - reason: end read_dir entry errors, issue: 8104
        let name = entry.file_name();
        let known = name == MARKER_FILE_NAME
            || staged
                .iter()
                .any(|(staged_name, _)| name.as_os_str() == staged_name.as_str());
        if !known {
            return Err(unmanaged(
                bin_dir,
                &format!("contains unexpected entry {}", name.to_string_lossy()),
            ));
        }
    }
    for (name, target) in staged {
        let link = bin_dir.join(name);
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

fn unmanaged(bin_dir: &Path, detail: &str) -> Error {
    Error::Unmanaged {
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
) -> Result<(), Error> {
    if present(stage_dir) {
        fs::remove_dir_all(stage_dir).map_err(|e| Error::Install {
            reason: format!("cannot clear stale staging {}: {e}", stage_dir.display()),
        })?;
    }
    fs::create_dir_all(stage_dir).map_err(|e| Error::Install {
        reason: format!("cannot create staging {}: {e}", stage_dir.display()),
    })?;
    dx_atomic_fs::write_atomic(&stage_dir.join(MARKER_FILE_NAME), &encode_marker(identity))
        .map_err(|e| {
            // LCOV_EXCL_START - reason: freshly created staging dir, issue: 1055
            Error::Install {
                reason: format!("cannot stage provenance marker: {e}"),
            }
        })?;
    // LCOV_EXCL_STOP - reason: end freshly created staging dir, issue: 1055
    for (name, target) in staged {
        symlink_entry(target, &stage_dir.join(name)).map_err(|e| Error::Install {
            reason: format!("cannot stage host name '{name}': {e}"),
        })?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
