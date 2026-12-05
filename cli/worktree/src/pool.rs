use core::sync::atomic::AtomicU32;
use core::sync::atomic::Ordering;
use core::time::Duration;
use dx_atomic_fs::lease;
use dx_atomic_fs::lease::ExclusiveLease;
#[cfg(unix)]
use dx_process_core::procs;
#[cfg(unix)]
use std::ffi::OsStr;
use std::fs;
use std::fs::File;
use std::io;
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
use std::os::unix::process;
use std::path::{Path, PathBuf};
use std::process::id as process_id;
use std::time::{SystemTime, UNIX_EPOCH};

use dx_path::state;
use dx_process::rc;
use serde::{Deserialize, Serialize};

use super::WorktreeError;
use super::git;
use super::host;

#[cfg(windows)]
use dx_process_core::procs::process_table;

/// The `POOL_LOCK_WAIT` constant.
pub const POOL_LOCK_WAIT: Duration = Duration::from_secs(120);
const QUIET_WAIT: Duration = Duration::from_millis(250);

pub(crate) const HOLDER_ENV: &str = "DX_WORKTREE_HOLDER";

pub(crate) const SESSION_ENV: &str = "DX_WORKTREE_SESSION";

const SKIPPED: &[&str] = &[
    "dx",
    "dx.exe",
    "sh",
    "bash",
    "zsh",
    "dash",
    "fish",
    "ksh",
    "cmd",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "timeout",
    "env",
    "nice",
    "nohup",
    "setsid",
    "stdbuf",
    "time",
    "xargs",
    "flock",
    "gtimeout",
];

/// The `Who` struct.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Who {
    /// The `agent` field.
    pub agent: Option<String>,
    /// The `pid` field.
    pub pid: u32,
    /// The `session` field.
    pub session: Option<String>,
}

impl Who {
    /// The `from_env` function.
    #[inline]
    pub fn from_env(env_get: &dyn Fn(&str) -> Option<String>) -> Self {
        Self {
            agent: env_get(HOLDER_ENV).filter(|value| !value.is_empty()),
            pid: parent_pid(claude_pid(env_get)),
            session: session_from_env(env_get),
        }
    }

    /// The `new` function.
    #[must_use]
    #[inline]
    pub const fn new(agent: Option<String>, pid: u32, session: Option<String>) -> Self {
        Self {
            agent,
            pid,
            session,
        }
    }
}

/// The `Health` struct.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Health {
    /// The `broken` field.
    pub broken: bool,
    /// The `gone` field.
    pub gone: bool,
}

/// The `Record` struct.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Record {
    /// The `agent` field.
    pub agent: Option<String>,
    /// The `boot_id` field.
    pub boot_id: Option<String>,
    /// The `branch` field.
    pub branch: Option<String>,
    /// The `health` field.
    #[serde(flatten)]
    pub health: Health,
    /// The `held` field.
    pub held: bool,
    /// The `last_branch` field.
    pub last_branch: Option<String>,
    /// The `last_used` field.
    pub last_used: u64,
    /// The `leased_at` field.
    pub leased_at: u64,
    /// The `lock_digest` field.
    pub lock_digest: Option<String>,
    /// The `pid` field.
    pub pid: Option<u32>,
    /// The `pid_start` field.
    pub pid_start: Option<String>,
    /// The `session` field.
    pub session: Option<String>,
    /// The `slot` field.
    pub slot: u32,
    /// The `stopped_at` field.
    pub stopped_at: Option<u64>,
    /// The `unclaimed` field.
    pub unclaimed: bool,
}

impl Record {
    pub(crate) fn claimable_by(&self, who: &Who) -> bool {
        self.held && self.unclaimed && self.same_session(who)
    }

    pub(crate) fn free(&mut self) {
        self.held = false;
        self.branch = None;
        self.session = None;
        self.agent = None;
        self.pid = None;
        self.pid_start = None;
        self.boot_id = None;
        self.health.gone = false;
        self.stopped_at = None;
        self.unclaimed = false;
    }

    pub(crate) fn held_by(&self, who: &Who) -> bool {
        self.same_session(who) && self.agent == who.agent
    }

    /// The `holder` function.
    #[must_use]
    #[inline]
    pub fn holder(&self, alive: bool) -> Option<String> {
        if !self.held {
            return None;
        }
        let mut parts = Vec::new();
        if let Some(session) = self.session.as_ref() {
            parts.push(format!("session {session}"));
        }
        if let Some(agent) = self.agent.as_ref() {
            parts.push(format!("agent {agent}"));
        }
        if let Some(pid) = self.pid {
            parts.push(format!("pid {pid}"));
        }
        let mut label = if parts.is_empty() {
            "unknown".to_owned()
        } else {
            parts.join(" ")
        };
        if !alive {
            label.push_str(" (gone)");
        }
        Some(label)
    }

    pub(crate) fn lease_to(&mut self, who: &Who) {
        self.session.clone_from(&who.session);
        self.agent.clone_from(&who.agent);
        self.pid = Some(who.pid);
        self.health.gone = false;
        self.stopped_at = None;
        self.unclaimed = false;
    }

    /// The `refuses` function.
    #[must_use]
    #[inline]
    pub fn refuses(&self, who: &Who) -> bool {
        if !self.held || self.session.is_none() {
            return false;
        }
        if !self.same_session(who) {
            return true;
        }
        !self.unclaimed
            && !self.health.gone
            && matches!(
                (self.agent.as_ref(), who.agent.as_ref()),
                (Some(mine), Some(theirs)) if mine != theirs
            )
    }

    /// The `same_session` function.
    #[must_use]
    #[inline]
    pub fn same_session(&self, who: &Who) -> bool {
        match (self.session.as_ref(), who.session.as_ref()) {
            (Some(left), Some(right)) => left == right,
            (None, None) => self.pid == Some(who.pid),
            _ => false,
        }
    }
}

/// The `Pool` struct.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Pool {
    /// The `base` field.
    pub base: PathBuf,
    /// The `lock_wait` field.
    pub lock_wait: Duration,
    /// The `main` field.
    pub main: PathBuf,
}

impl Pool {
    pub(crate) fn busy(&self, slot: u32) -> bool {
        self.while_quiet(slot, || ()).is_none()
    }

    pub(crate) fn busy_path(&self, slot: u32) -> PathBuf {
        busy_file(&self.base, slot)
    }

    pub(super) fn checkouts(&self) -> Result<Vec<git::Checkout>, WorktreeError> {
        let mut found = git::checkouts(&self.main)?;
        if let Some(first) = found.first_mut() {
            first.path.clone_from(&self.main);
        }
        Ok(found)
    }

    pub(crate) fn find(dir: &Path, cache_base: &Path) -> Option<Self> {
        Self::locate(dir, cache_base, false).ok().flatten()
    }

    pub(crate) fn forget_missing(&self) -> Vec<u32> {
        let mut gone = Vec::new();
        for record in self.records() {
            if !self.slot_path(record.slot).exists() {
                self.remove(record.slot);
                gone.push(record.slot);
            }
        }
        if !gone.is_empty() {
            drop(git::run(&self.main, &["worktree", "prune"]));
        }
        gone
    }

    fn locate(dir: &Path, cache_base: &Path, create: bool) -> Result<Option<Self>, WorktreeError> {
        let main = main_checkout(dir)?;
        let name = main
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("repo")
            .to_owned();
        for suffix in 0u32.. {
            let candidate = if suffix == 0 {
                name.clone()
            } else {
                format!("{name}-{}", suffix.saturating_add(1))
            };
            let base = cache_base.join(&candidate);
            let marker = state::dx_dir(&base).join("repo");
            let claimed = fs::read(&marker).ok();
            match claimed {
                Some(bytes) if marker_matches(&bytes, &main) => {
                    return Ok(Some(Self {
                        base,
                        lock_wait: POOL_LOCK_WAIT,
                        main,
                    }));
                }
                Some(_) => {}
                None if !create => return Ok(None),
                None => {
                    fs::create_dir_all(state::dx_dir(&base)).map_err(WorktreeError::from)?;
                    let ours = claim_marker(&marker, &marker_bytes(&main))
                        .map_err(WorktreeError::from)?
                        || fs::read(&marker).is_ok_and(|bytes| marker_matches(&bytes, &main));
                    if ours {
                        return Ok(Some(Self {
                            base,
                            lock_wait: POOL_LOCK_WAIT,
                            main,
                        }));
                    }
                }
            }
        }
        Ok(None)
    }

    pub(crate) fn lock(&self) -> Result<ExclusiveLease, WorktreeError> {
        lease::acquire_exclusive_at(&self.meta_dir().join("pool.lock"), self.lock_wait).map_err(
            |error| {
                if error.kind() == ErrorKind::WouldBlock {
                    WorktreeError::refused(
                        "pool_busy",
                        "another dx worktree command holds the pool lock; run the command again",
                    )
                } else {
                    WorktreeError::from(error)
                }
            },
        )
    }

    fn meta_dir(&self) -> PathBuf {
        state::dx_dir(&self.base)
    }

    pub(crate) fn next_slot(&self, records: &[Record]) -> u32 {
        (1u32..=u32::MAX)
            .find(|candidate| {
                !records.iter().any(|record| record.slot == *candidate)
                    && !self.slot_path(*candidate).exists()
            })
            .unwrap_or(1)
    }

    /// The `open` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn open(dir: &Path, cache_base: &Path) -> Result<Self, WorktreeError> {
        Self::locate(dir, cache_base, true)?.ok_or_else(|| {
            WorktreeError::refused(
                "pool_unavailable",
                &format!(
                    "cannot name a pool for this repository; remove unused pool directories under {}",
                    cache_base.display()
                ),
            )
        })
    }

    /// The `open_slot` function.
    #[must_use]
    #[inline]
    pub fn open_slot(path: &Path) -> Option<Self> {
        let resolved = host::resolved(path);
        resolved.ancestors().skip(1).find_map(|base| {
            let main = marker_path(&fs::read(state::dx_dir(base).join("repo")).ok()?)?;
            main.is_dir().then(|| Self {
                base: base.to_path_buf(),
                lock_wait: POOL_LOCK_WAIT,
                main,
            })
        })
    }

    pub(crate) fn record(&self, slot: u32) -> Option<Record> {
        self.records()
            .into_iter()
            .find(|record| record.slot == slot)
    }

    fn record_path(&self, slot: u32) -> PathBuf {
        self.meta_dir().join(format!("{slot}.json"))
    }

    pub(crate) fn records(&self) -> Vec<Record> {
        let mut records: Vec<Record> = Vec::new();
        let Ok(entries) = fs::read_dir(self.meta_dir()) else {
            return records;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            if let Some(mut record) = fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Record>(&bytes).ok())
            {
                record.last_used = record.last_used.max(used_at(&self.base, record.slot));
                records.push(record);
            }
        }
        records.sort_by_key(|record| record.slot);
        records
    }

    pub(crate) fn remove(&self, slot: u32) {
        dx_atomic_fs::discard_file(self.record_path(slot));
        dx_atomic_fs::discard_file(used_file(&self.base, slot));
    }

    /// The `slot_of` function.
    #[must_use]
    #[inline]
    pub fn slot_of(&self, path: &Path) -> Option<u32> {
        let resolved = host::resolved(path);
        let base = host::resolved(&self.base);
        let rest = resolved.strip_prefix(&base).ok()?;
        rest.components()
            .next()?
            .as_os_str()
            .to_str()
            .and_then(slot_number)
    }

    /// The `slot_path` function.
    #[must_use]
    #[inline]
    pub fn slot_path(&self, slot: u32) -> PathBuf {
        self.base.join(slot.to_string())
    }

    pub(crate) fn try_quiet(&self, slot: u32) -> Result<Option<File>, WorktreeError> {
        match lease::acquire_exclusive_at(&self.busy_path(slot), QUIET_WAIT) {
            Ok(lease) => Ok(Some(lease.into_file())),
            Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(WorktreeError::from(error)),
        }
    }

    /// Runs `work` while holding the slot's busy gate exclusively, so no dx command enters the
    /// slot until it returns. `None` when a command holds the slot.
    pub(crate) fn while_quiet<T>(&self, slot: u32, work: impl FnOnce() -> T) -> Option<T> {
        let _quiet = self.try_quiet(slot).ok().flatten()?;
        Some(work())
    }

    pub(crate) fn write(&self, record: &Record) -> Result<(), WorktreeError> {
        let bytes = serde_json::to_vec_pretty(record)
            .map_err(|error| WorktreeError::refused("record_unwritable", &error.to_string()))?;
        dx_atomic_fs::write_atomic(&self.record_path(record.slot), &bytes)
            .map_err(WorktreeError::from)
    }
}

/// A dx command's shared hold on a slot's busy gate. Taking it and dropping it both stamp the slot
/// as used, so prune sees a long command as activity until it ends.
#[derive(Debug)]
pub struct BusyHold {
    base: PathBuf,
    file: File,
    now: fn() -> u64,
    slot: u32,
}

impl BusyHold {
    /// The locked busy file, for children that keep the gate after dx exits.
    #[must_use]
    #[inline]
    pub const fn file(&self) -> &File {
        &self.file
    }
}

impl Drop for BusyHold {
    #[inline]
    fn drop(&mut self) {
        mark_used(&self.base, self.slot, (self.now)());
    }
}

pub(crate) fn session_from_env(env_get: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    ["CLAUDE_CODE_SESSION_ID", "CODEX_THREAD_ID", SESSION_ENV]
        .iter()
        .find_map(|name| env_get(name).filter(|value| !value.is_empty()))
}

fn claude_pid(env_get: &dyn Fn(&str) -> Option<String>) -> Option<u32> {
    let value = env_get("CLAUDE_PID")?;
    value.trim().parse().ok()
}

fn outliving_ancestor(chain: &[(u32, String)], preferred: Option<u32>) -> Option<u32> {
    if let Some(pid) = preferred.filter(|pid| chain.iter().any(|&(entry, _)| entry == *pid)) {
        return Some(pid);
    }
    let is_skipped = |name: &str| {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        SKIPPED.contains(&base.trim_start_matches('-').to_lowercase().as_str())
    };
    let mut hosts = chain.iter().filter(|&&(pid, _)| pid != 1);
    hosts
        .clone()
        .find(|entry| !is_skipped(&entry.1))
        .or_else(|| hosts.next())
        .map(|entry| entry.0)
}

#[cfg(unix)]
fn ancestors() -> Vec<(u32, String)> {
    let mut chain = Vec::new();
    let mut pid = process::parent_id();
    while pid >= 1 && chain.len() < 8 {
        let Some((parent, name)) = procs::parent_and_name(pid) else {
            break;
        };
        chain.push((pid, name));
        if pid == 1 {
            break;
        }
        pid = parent;
    }
    chain
}

#[cfg(windows)]
fn chain_in(table: &[(u32, u32, String)], own: u32) -> Vec<(u32, String)> {
    let parent_of = |pid: u32| table.iter().find(|entry| entry.0 == pid);
    let mut chain: Vec<(u32, String)> = Vec::new();
    let mut seen = vec![own];
    let mut pid = parent_of(own).map_or(0, |entry| entry.1);
    while pid != 0 && !seen.contains(&pid) && chain.len() < 8 {
        let Some(entry) = parent_of(pid) else {
            break;
        };
        chain.push((pid, entry.2.clone()));
        seen.push(pid);
        pid = entry.1;
    }
    chain
}

#[cfg(windows)]
fn parent_in(table: &[(u32, u32, String)], own: u32) -> Option<u32> {
    table
        .iter()
        .find(|entry| entry.0 == own)
        .map(|entry| entry.1)
        .filter(|parent| *parent != 0 && *parent != own)
}

#[cfg(unix)]
fn parent_pid(preferred: Option<u32>) -> u32 {
    outliving_ancestor(&ancestors(), preferred).unwrap_or_else(process::parent_id)
}

#[cfg(windows)]
fn parent_pid(preferred: Option<u32>) -> u32 {
    let table = process_table();
    let own = process_id();
    outliving_ancestor(&chain_in(&table, own), preferred)
        .or_else(|| parent_in(&table, own))
        .unwrap_or(0)
}

/// The `cache_base` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn cache_base(env_get: &dyn Fn(&str) -> Option<String>) -> Result<PathBuf, WorktreeError> {
    let cache = rc::user_cache_dir(env_get).ok_or_else(|| {
        WorktreeError::refused(
            "no_home",
            "cannot find a cache directory for the worktree pool; set XDG_CACHE_HOME, HOME or LOCALAPPDATA",
        )
    })?;
    Ok(cache.join("dx").join("worktrees"))
}

pub(crate) fn main_checkout(dir: &Path) -> Result<PathBuf, WorktreeError> {
    let dirs = git::line(
        dir,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
            "--git-dir",
        ],
    )
    .map_err(|error| {
        WorktreeError::usage(
            "not_a_repository",
            &format!(
                "{} is not inside a git repository ({}); run dx worktree from a git checkout",
                dir.display(),
                error.message.trim()
            ),
        )
    })?;
    let mut lines = dirs.lines();
    let common = PathBuf::from(lines.next().unwrap_or_default().trim());
    let git_dir = PathBuf::from(lines.next().unwrap_or_default().trim());
    if git::checkouts(dir)?.first().is_some_and(|entry| entry.bare) {
        return Err(WorktreeError::usage(
            "bare_repository",
            "dx worktree needs a repository with a main checkout, not a bare one; clone it without --bare and run dx worktree there",
        ));
    }
    git::common_worktree(&common)
        .or_else(|| dot_git_parent(&common))
        .or_else(|| (git_dir == common).then(|| toplevel(dir)).flatten())
        .or_else(|| pool_marker(dir))
        .ok_or_else(|| {
            WorktreeError::usage(
                "no_main_checkout",
                "cannot find the main checkout; run dx worktree from it",
            )
        })
}

fn dot_git_parent(common: &Path) -> Option<PathBuf> {
    if common.file_name().and_then(|name| name.to_str()) != Some(".git") {
        return None;
    }
    common.parent().map(Path::to_path_buf)
}

fn toplevel(dir: &Path) -> Option<PathBuf> {
    let top = git::line(dir, &["rev-parse", "--show-toplevel"]).ok()?;
    (!top.is_empty()).then(|| host::resolved(Path::new(&top)))
}

fn pool_marker(dir: &Path) -> Option<PathBuf> {
    let (slot, _) = lease_for_workspace(&host::resolved(dir))?;
    let marker = state::dx_dir(slot.parent()?).join("repo");
    marker_path(&fs::read(marker).ok()?)
}

fn slot_number(name: &str) -> Option<u32> {
    let slot = name.parse::<u32>().ok()?;
    (slot.to_string() == name).then_some(slot)
}

fn busy_file(base: &Path, slot: u32) -> PathBuf {
    state::dx_dir(base).join(format!("{slot}.busy"))
}

fn used_file(base: &Path, slot: u32) -> PathBuf {
    state::dx_dir(base).join(format!("{slot}.used"))
}

fn used_at(base: &Path, slot: u32) -> u64 {
    fs::read_to_string(used_file(base, slot))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

fn mark_used(base: &Path, slot: u32, now: u64) {
    drop(dx_atomic_fs::write_scratch(
        &used_file(base, slot),
        now.to_string().as_bytes(),
    ));
}

fn system_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn read_record(base: &Path, slot: u32) -> Option<Record> {
    let bytes = fs::read(state::dx_dir(base).join(format!("{slot}.json"))).ok()?;
    serde_json::from_slice::<Record>(&bytes)
        .ok()
        .filter(|record| record.slot == slot)
}

/// The `hold_busy` function.
#[must_use]
#[inline]
pub fn hold_busy(workspace: &Path, wait: Duration) -> Option<Result<BusyHold, dx_error::DxError>> {
    let (dir, record) = lease_for_workspace(workspace)?;
    let base = dir.parent()?;
    Some(hold_busy_at(base, &record, wait, system_now))
}

pub(crate) fn hold_busy_at(
    base: &Path,
    seen: &Record,
    wait: Duration,
    now: fn() -> u64,
) -> Result<BusyHold, dx_error::DxError> {
    let file = lease::acquire_shared_at(&busy_file(base, seen.slot), wait)
        .map_err(|error| busy_error(&error, seen.slot))?
        .into_file();
    if !read_record(base, seen.slot).is_some_and(|record| record.held) {
        return Err(dx_error::DxError::failure(format!(
            "slot {} at {} was released; run dx worktree add <branch> to lease a slot",
            seen.slot,
            base.join(seen.slot.to_string()).display()
        )));
    }
    mark_used(base, seen.slot, now());
    Ok(BusyHold {
        base: base.to_path_buf(),
        file,
        now,
        slot: seen.slot,
    })
}

/// The `lease_for_dir` function.
#[must_use]
#[inline]
pub fn lease_for_dir(dir: &Path) -> Option<(PathBuf, Record)> {
    lease_for_workspace(&host::resolved(dir))
}

fn busy_error(error: &io::Error, slot: u32) -> dx_error::DxError {
    if error.kind() == ErrorKind::WouldBlock {
        dx_error::DxError::failure(format!(
            "slot {slot} is being switched by dx worktree; run the command again"
        ))
    } else {
        dx_error::DxError::from_io(format!("cannot lock slot {slot}: {error}"), error)
    }
}

pub(crate) fn in_main_checkout(dir: &Path) -> bool {
    host::resolved(dir)
        .ancestors()
        .map(|ancestor| ancestor.join(".git"))
        .find(|entry| entry.symlink_metadata().is_ok())
        .is_some_and(|entry| entry.is_dir())
}

/// The `lease_for_workspace` function.
#[must_use]
#[inline]
pub fn lease_for_workspace(workspace: &Path) -> Option<(PathBuf, Record)> {
    let mut current = Some(workspace);
    while let Some(dir) = current {
        let parent = dir.parent()?;
        let slot = dir
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(slot_number);
        if let Some(number) = slot
            && let Some(found) = read_record(parent, number)
        {
            return Some((dir.to_path_buf(), found));
        }
        current = Some(parent);
    }
    None
}

#[cfg(unix)]
fn marker_main(bytes: &[u8]) -> PathBuf {
    PathBuf::from(<OsStr as OsStrExt>::from_bytes(bytes))
}

#[cfg(not(unix))]
fn marker_main(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

#[cfg(unix)]
fn marker_bytes(main: &Path) -> Vec<u8> {
    OsStrExt::as_bytes(main.as_os_str()).to_vec()
}

#[cfg(not(unix))]
fn marker_bytes(main: &Path) -> Vec<u8> {
    main.to_string_lossy().into_owned().into_bytes()
}

fn claim_marker(marker: &Path, bytes: &[u8]) -> io::Result<bool> {
    static CLAIMS: AtomicU32 = AtomicU32::new(0);
    let claim = CLAIMS.fetch_add(1, Ordering::Relaxed);
    let staged = marker.with_extension(format!("claim-{}-{claim}", process_id()));
    dx_atomic_fs::write_atomic(&staged, bytes)?;
    let linked = fs::hard_link(&staged, marker);
    dx_atomic_fs::discard_file(&staged);
    match linked {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(err),
    }
}

fn marker_line(bytes: &[u8]) -> &[u8] {
    let trimmed = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    trimmed.strip_suffix(b"\r").unwrap_or(trimmed)
}

fn marker_matches(bytes: &[u8], main: &Path) -> bool {
    marker_line(bytes) == marker_bytes(main).as_slice()
}

fn marker_path(bytes: &[u8]) -> Option<PathBuf> {
    let main = marker_main(marker_line(bytes));
    main.is_absolute().then_some(main)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::ffi::OsStr;
    use std::io;
    use std::io::ErrorKind;

    #[cfg(unix)]
    #[test]
    fn the_marker_round_trips_a_non_utf8_path() {
        use std::os::unix::ffi::OsStrExt as _;
        let main = Path::new(OsStr::from_bytes(b"/work/repo-\xff"));
        assert!(marker_matches(&marker_bytes(main), main));
        assert!(marker_matches(b"/work/repo-\xff\n", main));
        assert!(!marker_matches(b"/work/repo-\xef\xbf\xbd", main));
    }

    #[test]
    fn a_busy_slot_is_a_failure_and_other_lock_errors_are_infra() {
        let busy = busy_error(&io::Error::from(ErrorKind::WouldBlock), 3);
        assert_eq!(busy.kind(), dx_error::ErrorKind::Failure);
        let other = busy_error(&io::Error::from(ErrorKind::PermissionDenied), 3);
        assert_eq!(other.kind(), dx_error::ErrorKind::Infra);
    }

    #[test]
    fn the_marker_reads_utf8_paths() {
        let main = Path::new("/work/repo");
        assert!(marker_matches(b"/work/repo\n", main));
        assert!(!marker_matches(b"/work/other", main));
    }

    #[test]
    fn pid_one_is_only_recorded_when_preferred() {
        let chain = vec![
            (10, "bash".to_owned()),
            (11, "sh".to_owned()),
            (1, "claude".to_owned()),
        ];
        assert_eq!(outliving_ancestor(&chain, Some(1)), Some(1));
        assert_eq!(outliving_ancestor(&chain, None), Some(10));
        let init = vec![(10, "bash".to_owned()), (1, "systemd".to_owned())];
        assert_eq!(outliving_ancestor(&init, None), Some(10));
    }

    #[test]
    fn the_recorded_process_skips_shells() {
        let chain = |names: &[&str]| -> Vec<(u32, String)> {
            names
                .iter()
                .enumerate()
                .map(|(index, name)| {
                    (
                        u32::try_from(index).expect("index") + 10,
                        (*name).to_owned(),
                    )
                })
                .collect()
        };
        assert_eq!(
            outliving_ancestor(&chain(&["bash", "-zsh", "/usr/bin/claude", "login"]), None),
            Some(12)
        );
        assert_eq!(outliving_ancestor(&chain(&["bash", "sh"]), None), Some(10));
        assert_eq!(outliving_ancestor(&[], None), None);
    }

    #[test]
    fn the_recorded_process_skips_wrappers() {
        let chain: Vec<(u32, String)> = ["timeout", "/usr/bin/env", "bash", "nice", "claude"]
            .iter()
            .enumerate()
            .map(|(index, name)| {
                (
                    u32::try_from(index).expect("index") + 10,
                    (*name).to_owned(),
                )
            })
            .collect();
        assert_eq!(outliving_ancestor(&chain, None), Some(14));
        let wrapped: Vec<(u32, String)> =
            ["flock", "/usr/bin/timeout", "gtimeout", "bash", "claude"]
                .iter()
                .enumerate()
                .map(|(index, name)| {
                    (
                        u32::try_from(index).expect("index") + 10,
                        (*name).to_owned(),
                    )
                })
                .collect();
        assert_eq!(outliving_ancestor(&wrapped, None), Some(14));
    }

    #[test]
    fn claude_pid_in_the_chain_wins() {
        let chain = vec![
            (30, "bash".to_owned()),
            (20, "node".to_owned()),
            (10, "claude".to_owned()),
        ];
        assert_eq!(outliving_ancestor(&chain, Some(10)), Some(10));
        assert_eq!(outliving_ancestor(&chain, Some(99)), Some(20));
        let env = |name: &str| (name == "CLAUDE_PID").then(|| " 4242 ".to_owned());
        assert_eq!(claude_pid(&env), Some(4242));
        assert_eq!(claude_pid(&|_: &str| Some("x".to_owned())), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_windows_chain_skips_dx() {
        let table = vec![
            (4200, 4100, "dx.exe".to_owned()),
            (4100, 4000, "cmd.exe".to_owned()),
            (4000, 3900, "cmd.exe".to_owned()),
            (3900, 1, "claude.exe".to_owned()),
        ];
        let chain = chain_in(&table, 4200);
        assert_eq!(
            chain,
            vec![
                (4100, "cmd.exe".to_owned()),
                (4000, "cmd.exe".to_owned()),
                (3900, "claude.exe".to_owned()),
            ]
        );
        assert_eq!(outliving_ancestor(&chain, None), Some(3900));
        let unix = vec![
            (30, "dx".to_owned()),
            (20, "bash".to_owned()),
            (10, "claude".to_owned()),
        ];
        assert_eq!(outliving_ancestor(&unix, None), Some(10));
    }

    #[cfg(windows)]
    #[test]
    fn the_holder_falls_back_to_the_parent_not_dx() {
        let orphan = vec![(4200, 4100, "dx.exe".to_owned())];
        assert_eq!(chain_in(&orphan, 4200), Vec::new());
        assert_eq!(parent_in(&orphan, 4200), Some(4100));
        assert_eq!(parent_in(&[], 4200), None);
        assert_eq!(chain_in(&[], 4200), Vec::new());
        let own_parent = vec![(4200, 4200, "dx.exe".to_owned())];
        assert_eq!(parent_in(&own_parent, 4200), None);
        assert_eq!(chain_in(&own_parent, 4200), Vec::new());
        let cycle = vec![
            (4200, 10, "dx.exe".to_owned()),
            (10, 20, "a.exe".to_owned()),
            (20, 10, "b.exe".to_owned()),
        ];
        assert_eq!(
            chain_in(&cycle, 4200),
            vec![(10, "a.exe".to_owned()), (20, "b.exe".to_owned())]
        );
        let mut deep = vec![(4200, 1, "dx.exe".to_owned())];
        deep.extend((1..=20).map(|pid| (pid, pid + 1, format!("p{pid}.exe"))));
        let chain = chain_in(&deep, 4200);
        assert_eq!(chain.len(), 8);
        assert_eq!(chain.first(), Some(&(1, "p1.exe".to_owned())));
        assert_eq!(chain.last(), Some(&(8, "p8.exe".to_owned())));
    }

    #[test]
    fn sessions_come_from_claude_then_codex_then_the_guard_then_nothing() {
        let both = |name: &str| match name {
            "CLAUDE_CODE_SESSION_ID" => Some("c1".to_owned()),
            "CODEX_THREAD_ID" => Some("x1".to_owned()),
            _ => None,
        };
        assert_eq!(session_from_env(&both).as_deref(), Some("c1"));
        let codex = |name: &str| (name == "CODEX_THREAD_ID").then(|| "x1".to_owned());
        assert_eq!(session_from_env(&codex).as_deref(), Some("x1"));
        let codex_and_guard = |name: &str| match name {
            "CODEX_THREAD_ID" => Some("x1".to_owned()),
            SESSION_ENV => Some("g1".to_owned()),
            _ => None,
        };
        assert_eq!(session_from_env(&codex_and_guard).as_deref(), Some("x1"));
        let guard = |name: &str| (name == SESSION_ENV).then(|| "g1".to_owned());
        assert_eq!(session_from_env(&guard).as_deref(), Some("g1"));
        let empty = |name: &str| (name == "CLAUDE_CODE_SESSION_ID").then(String::new);
        assert_eq!(session_from_env(&empty), None);
        let empty_guard = |name: &str| (name == SESSION_ENV).then(String::new);
        assert_eq!(session_from_env(&empty_guard), None);
    }

    fn record() -> Record {
        Record {
            agent: None,
            boot_id: None,
            branch: Some("b".to_owned()),
            health: Health::default(),
            held: true,
            last_branch: None,
            last_used: 0,
            leased_at: 0,
            lock_digest: None,
            pid: Some(7),
            pid_start: None,
            session: Some("s1".to_owned()),
            slot: 1,
            stopped_at: None,
            unclaimed: false,
        }
    }

    fn who(session: Option<&str>, agent: Option<&str>, pid: u32) -> Who {
        Who {
            agent: agent.map(str::to_owned),
            pid,
            session: session.map(str::to_owned),
        }
    }

    #[test]
    fn the_holder_agent_comes_from_its_own_variable() {
        let env = |name: &str| match name {
            "CLAUDE_CODE_SESSION_ID" => Some("s1".to_owned()),
            HOLDER_ENV => Some("a1".to_owned()),
            _ => None,
        };
        let got = Who::from_env(&env);
        assert_eq!(got.session.as_deref(), Some("s1"));
        assert_eq!(got.agent.as_deref(), Some("a1"));
        let empty = |name: &str| (name == HOLDER_ENV).then(String::new);
        assert_eq!(Who::from_env(&empty).agent, None);
    }

    #[test]
    fn two_agents_in_one_session_are_different_holders() {
        let mut record = record();
        let first = who(Some("s1"), Some("a1"), 7);
        let second = who(Some("s1"), Some("a2"), 7);
        record.lease_to(&first);
        assert!(record.held_by(&first));
        assert!(!record.held_by(&second));
        assert!(!record.held_by(&who(Some("s1"), None, 7)));
        assert!(record.same_session(&second));
        assert_eq!(
            record.holder(true).as_deref(),
            Some("session s1 agent a1 pid 7")
        );
        record.lease_to(&second);
        assert_eq!(
            record.holder(true).as_deref(),
            Some("session s1 agent a2 pid 7")
        );
    }

    #[test]
    fn refuses_other_sessions_and_other_agents_only() {
        let mut record = record();
        record.agent = Some("a1".to_owned());
        assert!(record.refuses(&who(Some("s2"), None, 9)));
        assert!(record.refuses(&who(Some("s1"), Some("a2"), 9)));
        assert!(!record.refuses(&who(Some("s1"), Some("a1"), 9)));
        assert!(!record.refuses(&who(Some("s1"), None, 9)));
        record.unclaimed = true;
        assert!(!record.refuses(&who(Some("s1"), Some("a2"), 9)));
        record.unclaimed = false;
        record.health.gone = true;
        assert!(!record.refuses(&who(Some("s1"), Some("a2"), 9)));
        assert!(record.refuses(&who(Some("s2"), Some("a2"), 9)));
        record.held = false;
        assert!(!record.refuses(&who(Some("s2"), None, 9)));
    }

    #[test]
    fn only_the_same_session_can_claim_an_unclaimed_lease_once() {
        let mut record = record();
        let first = who(Some("s1"), Some("a1"), 7);
        assert!(!record.claimable_by(&first));
        record.unclaimed = true;
        assert!(record.claimable_by(&first));
        assert!(record.claimable_by(&who(Some("s1"), None, 9)));
        assert!(!record.claimable_by(&who(Some("s2"), Some("a1"), 7)));
        record.lease_to(&first);
        assert!(!record.unclaimed);
        assert!(!record.claimable_by(&who(Some("s1"), Some("a2"), 7)));
        assert!(record.held_by(&first));
        record.unclaimed = true;
        record.free();
        assert!(!record.unclaimed);
        assert!(!record.claimable_by(&first));
    }

    #[test]
    fn a_record_must_carry_every_flag() {
        let text = r#"{"slot":2,"held":true,"branch":"b","last_branch":null,"session":"s1","agent":null,"pid":7,"pid_start":null,"boot_id":null,"gone":false,"stopped_at":null,"unclaimed":false,"broken":false,"leased_at":0,"last_used":0,"lock_digest":null}"#;
        drop(serde_json::from_str::<Record>(&text.replace(r#""broken":false,"#, "")).unwrap_err());
        let loaded: Record = serde_json::from_str(text).expect("loads");
        assert_eq!(loaded.agent, None);
        assert!(!loaded.health.gone);
        assert_eq!(loaded.stopped_at, None);
        assert!(!loaded.unclaimed);
        assert!(loaded.held_by(&who(Some("s1"), None, 1)));
    }

    #[test]
    fn holders_match_by_session_or_by_process_when_both_have_none() {
        let mut record = record();
        let same = who(Some("s1"), None, 99);
        let other = who(Some("s2"), None, 7);
        assert!(record.held_by(&same));
        assert!(!record.held_by(&other));
        record.session = None;
        assert!(record.held_by(&who(None, None, 7)));
        assert!(!record.held_by(&who(None, None, 8)));
        assert_eq!(record.holder(true).as_deref(), Some("pid 7"));
        assert_eq!(record.holder(false).as_deref(), Some("pid 7 (gone)"));
        record.held = false;
        assert_eq!(record.holder(true), None);
    }

    #[test]
    fn the_cache_base_follows_xdg_then_home_then_local_app_data() {
        let xdg = |name: &str| match name {
            "XDG_CACHE_HOME" => Some("/x".to_owned()),
            "HOME" => Some("/home/u".to_owned()),
            _ => None,
        };
        assert_eq!(cache_base(&xdg), Ok(PathBuf::from("/x/dx/worktrees")));
        let home = |name: &str| (name == "HOME").then(|| "/home/u".to_owned());
        assert_eq!(
            cache_base(&home),
            Ok(PathBuf::from("/home/u/.cache/dx/worktrees"))
        );
        let windows =
            |name: &str| (name == "LOCALAPPDATA").then(|| "C:\\Users\\u\\AppData".to_owned());
        assert_eq!(
            cache_base(&windows),
            Ok(PathBuf::from("C:\\Users\\u\\AppData")
                .join("dx")
                .join("worktrees"))
        );
        let empty_home = |name: &str| match name {
            "HOME" => Some(String::new()),
            "LOCALAPPDATA" => Some("C:\\Users\\u\\AppData".to_owned()),
            _ => None,
        };
        assert_eq!(
            cache_base(&empty_home),
            Ok(PathBuf::from("C:\\Users\\u\\AppData")
                .join("dx")
                .join("worktrees"))
        );
        let error = cache_base(&|_| None).unwrap_err();
        assert_eq!(error.code, "no_home");
        assert!(
            error.message.contains("XDG_CACHE_HOME"),
            "{}",
            error.message
        );
        assert!(error.message.contains("HOME"), "{}", error.message);
    }
}
