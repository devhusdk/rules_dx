use core::sync::atomic::AtomicU32;
use core::sync::atomic::Ordering;
use core::time::Duration;
use dx_atomic_fs::lease;
use dx_atomic_fs::lease::ExclusiveLease;
use dx_atomic_fs::path_io::{self, PathIoError, if_exists};
use dx_error::code::ErrorCode;
#[cfg(unix)]
use dx_process_core::procs;
use std::collections::HashSet;
use std::fs;
use std::fs::File;
use std::io;
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::process;
use std::path::{Path, PathBuf};
use std::process::id as process_id;
use std::time::{SystemTime, UNIX_EPOCH};

use dx_path::{path_from_bytes, state};
use dx_process::rc;
use serde::{Deserialize, Serialize};

use super::WorktreeError;
use super::git;
use super::host::{self, Host};
use super::keep::keep;

#[cfg(windows)]
use dx_process_core::procs::process_table;

pub const POOL_LOCK_WAIT: Duration = Duration::from_secs(120);
const QUIET_WAIT: Duration = Duration::from_millis(250);

pub(crate) use dx_process_core::{
    WORKTREE_HOLDER_ENV as HOLDER_ENV, WORKTREE_SESSION_ENV as SESSION_ENV,
};

const SKIPPED: &[&str] = &[
    "dx",
    "sh",
    "bash",
    "zsh",
    "dash",
    "fish",
    "ksh",
    "cmd",
    "powershell",
    "pwsh",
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

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Who {
    pub agent: Option<String>,
    pub bypass: bool,
    pub pid: u32,
    pub session: Option<String>,
}

impl Who {
    #[inline]
    pub fn from_env(env_get: &dyn Fn(&str) -> Option<String>) -> Self {
        Self {
            agent: env_get(HOLDER_ENV).filter(|value| !value.is_empty()),
            bypass: dx_process::is_agent_bypass(env_get),
            pid: parent_pid(claude_pid(env_get)),
            session: session_from_env(env_get),
        }
    }

    #[must_use]
    #[inline]
    pub const fn new(agent: Option<String>, pid: u32, session: Option<String>) -> Self {
        Self {
            agent,
            bypass: false,
            pid,
            session,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Health {
    pub broken: bool,
    pub gone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Record {
    pub agent: Option<String>,
    pub boot_id: Option<String>,
    pub branch: Option<String>,
    pub given_up: Option<String>,
    #[serde(flatten)]
    pub health: Health,
    pub held: bool,
    pub last_branch: Option<String>,
    pub last_used: u64,
    pub leased_at: u64,
    pub lock_digest: Option<String>,
    pub pid: Option<u32>,
    pub pid_start: Option<String>,
    pub session: Option<String>,
    pub slot: u32,
    pub stopped_at: Option<u64>,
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

#[derive(Debug)]
pub(crate) struct UnreadableRecord {
    pub error: WorktreeError,
    pub slot: u32,
}

#[derive(Debug, Default)]
pub(crate) struct Records {
    pub readable: Vec<Record>,
    pub unreadable: Vec<UnreadableRecord>,
}

impl Records {
    pub(crate) fn slots(&self) -> impl Iterator<Item = u32> {
        self.readable
            .iter()
            .map(|record| record.slot)
            .chain(self.unreadable.iter().map(|record| record.slot))
    }
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Pool {
    pub base: PathBuf,
    pub lock_wait: Duration,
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

    pub(crate) fn forget(&self, slot: u32) {
        git::forget_worktree(&self.main, &self.slot_path(slot));
        self.remove(slot);
    }

    pub(crate) fn forget_missing(
        &self,
        host: &dyn Host,
        _lock: &ExclusiveLease,
    ) -> Result<Vec<git::Checkout>, WorktreeError> {
        for record in self.records() {
            let path = self.slot_path(record.slot);
            if host::is_gone(&path) && keep(host, &self.main, &path).is_none() {
                self.forget(record.slot);
            }
        }
        self.checkouts()
    }

    #[inline]
    pub fn open(dir: &Path, cache_base: &Path) -> Result<Self, WorktreeError> {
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
            match path_io::read_if_exists(&marker)? {
                Some(bytes) if marker_matches(&bytes, &main) => {
                    return Ok(Self {
                        base,
                        lock_wait: POOL_LOCK_WAIT,
                        main,
                    });
                }
                Some(_) => {}
                None => {
                    fs::create_dir_all(state::dx_dir(&base)).map_err(WorktreeError::from)?;
                    let ours = claim_marker(&marker, &marker_bytes(&main))
                        .map_err(WorktreeError::from)?
                        || marker_matches(&path_io::read(&marker)?, &main);
                    if ours {
                        return Ok(Self {
                            base,
                            lock_wait: POOL_LOCK_WAIT,
                            main,
                        });
                    }
                }
            }
        }
        Err(WorktreeError::refused(
            ErrorCode::PoolUnavailable,
            &format!(
                "cannot name a pool for this repository; remove unused pool directories under {}",
                cache_base.display()
            ),
        ))
    }

    pub(crate) fn lock(&self) -> Result<ExclusiveLease, WorktreeError> {
        lease::acquire_exclusive_at(&self.meta_dir().join("pool.lock"), self.lock_wait).map_err(
            |error| {
                if error.kind() == ErrorKind::WouldBlock {
                    WorktreeError::refused(
                        ErrorCode::PoolBusy,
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

    pub(crate) fn next_slot(
        &self,
        records: &Records,
        checkouts: &[git::Checkout],
    ) -> Result<(u32, File), WorktreeError> {
        let taken: HashSet<u32> = records
            .slots()
            .chain(
                checkouts
                    .iter()
                    .filter_map(|checkout| self.slot_of(&checkout.path)),
            )
            .collect();
        let mut slot = 1;
        loop {
            // Why: a command may still hold the lock of a deleted slot, and a slot is only set up under its lock.
            if !taken.contains(&slot)
                && !self.slot_path(slot).exists()
                && let Some(quiet) = self.try_quiet(slot)?
            {
                return Ok((slot, quiet));
            }
            slot += 1;
        }
    }

    #[must_use]
    #[inline]
    pub fn open_slot(path: &Path) -> Option<Self> {
        let resolved = host::resolved(path);
        resolved.ancestors().skip(1).find_map(|base| {
            let main = marker_path(&path_io::read(&state::dx_dir(base).join("repo")).ok()?)?;
            main.is_dir().then(|| Self {
                base: base.to_path_buf(),
                lock_wait: POOL_LOCK_WAIT,
                main,
            })
        })
    }

    pub(crate) fn pools(&self) -> Vec<Result<Self, PathBuf>> {
        let Some(cache_base) = self.base.parent() else {
            return Vec::new();
        };
        let Ok(entries) = if_exists(fs::read_dir(cache_base)) else {
            return vec![Err(cache_base.to_path_buf())];
        };
        entries
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                entry.map_or_else(
                    |_unread| Some(Err(cache_base.to_path_buf())),
                    |found| self.sibling(found.path()).transpose(),
                )
            })
            .collect()
    }

    fn sibling(&self, base: PathBuf) -> Result<Option<Self>, PathBuf> {
        let marker = state::dx_dir(&base).join("repo");
        let Ok(read) = path_io::read_if_exists(&marker) else {
            return Err(marker);
        };
        let Some(bytes) = read else {
            return Ok(None);
        };
        let Some(main) = marker_path(&bytes) else {
            return Err(marker);
        };
        let Ok(found) = if_exists(fs::metadata(&main)) else {
            return Err(main);
        };
        Ok(found.is_some_and(|meta| meta.is_dir()).then_some(Self {
            base,
            lock_wait: self.lock_wait,
            main,
        }))
    }

    pub(crate) fn read_records(&self) -> Result<Records, WorktreeError> {
        let dir = self.meta_dir();
        let unlisted = |error: &io::Error| {
            WorktreeError::refused(
                ErrorCode::RecordUnreadable,
                &format!(
                    "cannot list the lease records in {}: {error}; make that directory readable and run the command again",
                    dir.display()
                ),
            )
        };
        let mut records = Records::default();
        let Some(entries) = if_exists(fs::read_dir(&dir)).map_err(|error| unlisted(&error))? else {
            return Ok(records);
        };
        for entry in entries {
            let name = entry.map_err(|error| unlisted(&error))?.file_name();
            let Some(slot) = name
                .to_str()
                .and_then(|name| name.strip_suffix(".json"))
                .and_then(slot_number)
            else {
                continue;
            };
            match read_record(&self.base, slot) {
                Ok(mut record) => {
                    record.last_used = record.last_used.max(used_at(&self.base, slot));
                    records.readable.push(record);
                }
                Err(_removed) if host::is_gone(&self.record_path(slot)) => {}
                Err(error) => records.unreadable.push(UnreadableRecord {
                    error: self.unreadable(slot, &error),
                    slot,
                }),
            }
        }
        records.readable.sort_by_key(|record| record.slot);
        records.unreadable.sort_by_key(|record| record.slot);
        Ok(records)
    }

    fn unreadable(&self, slot: u32, error: &PathIoError) -> WorktreeError {
        let path = self.slot_path(slot);
        let shown = path.display();
        WorktreeError::refused(
            ErrorCode::RecordUnreadable,
            &format!(
                "the lease record of slot {slot} is unusable ({error}), so dx counts the slot as in use; repair that file, or save what you need from {shown} and run `dx worktree release --force {shown}`",
            ),
        )
    }

    pub(crate) fn record(&self, slot: u32) -> Option<Record> {
        self.records()
            .into_iter()
            .find(|record| record.slot == slot)
    }

    pub(crate) fn record_path(&self, slot: u32) -> PathBuf {
        record_file(&self.base, slot)
    }

    #[must_use]
    #[inline]
    pub fn records(&self) -> Vec<Record> {
        self.read_records()
            .map_or_else(|_unlisted| Vec::new(), |records| records.readable)
    }

    pub(crate) fn remove(&self, slot: u32) {
        dx_atomic_fs::discard_file(self.record_path(slot));
        dx_atomic_fs::discard_file(used_file(&self.base, slot));
    }

    #[inline]
    pub fn slot_count(&self) -> Result<usize, WorktreeError> {
        Ok(self.read_records()?.slots().count())
    }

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

    pub(crate) fn settled(&self, slot: u32) -> io::Result<Option<Record>> {
        lock_then_read(&self.base, slot, QUIET_WAIT).map(|(_lock, record)| record)
    }

    pub(crate) fn while_quiet<T>(&self, slot: u32, work: impl FnOnce() -> T) -> Option<T> {
        let _quiet = self.try_quiet(slot).ok().flatten()?;
        Some(work())
    }

    pub(crate) fn write(&self, record: &Record) -> Result<(), WorktreeError> {
        let bytes = serde_json::to_vec_pretty(record).map_err(|error| {
            WorktreeError::refused(ErrorCode::RecordUnwritable, &error.to_string())
        })?;
        dx_atomic_fs::write_scratch(&self.record_path(record.slot), &bytes)
            .map_err(WorktreeError::from)
    }
}

#[derive(Debug)]
pub struct BusyHold {
    base: PathBuf,
    file: File,
    now: fn() -> u64,
    slot: u32,
}

impl BusyHold {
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
        let stem = dx_path::host::strip_executable_suffix(base.trim_start_matches('-'));
        SKIPPED.contains(&stem.to_lowercase().as_str())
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

#[must_use]
#[inline]
pub fn chain_in(table: &[(u32, u32, String)], own: u32) -> Vec<(u32, String)> {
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

#[must_use]
#[inline]
pub fn parent_in(table: &[(u32, u32, String)], own: u32) -> Option<u32> {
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

#[inline]
pub fn cache_base(env_get: &dyn Fn(&str) -> Option<String>) -> Result<PathBuf, WorktreeError> {
    let cache = rc::user_cache_dir(env_get).ok_or_else(|| {
        WorktreeError::refused(
            ErrorCode::NoHome,
            "cannot find a cache directory for the worktree pool; set XDG_CACHE_HOME, HOME or LOCALAPPDATA",
        )
    })?;
    Ok(cache.join("dx").join("worktrees"))
}

#[inline]
pub fn main_checkout(dir: &Path) -> Result<PathBuf, WorktreeError> {
    let dirs = git::line(
        dir,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
            "--git-dir",
            "--is-bare-repository",
        ],
    )
    .map_err(|error| {
        WorktreeError::usage(
            ErrorCode::NotARepository,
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
    let bare = if git_dir == common {
        lines.next() == Some("true")
    } else {
        git::checkouts(dir)?.first().is_some_and(|entry| entry.bare)
    };
    if bare {
        return Err(WorktreeError::usage(
            ErrorCode::BareRepository,
            "dx worktree needs a repository with a main checkout, not a bare one; clone it without --bare and run dx worktree there",
        ));
    }
    git::common_worktree(&common)
        .or_else(|| dot_git_parent(&common))
        .or_else(|| (git_dir == common).then(|| toplevel(dir)).flatten())
        .or_else(|| pool_marker(dir))
        .ok_or_else(|| {
            WorktreeError::usage(
                ErrorCode::NoMainCheckout,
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
    marker_path(&path_io::read(&marker).ok()?)
}

fn slot_number(name: &str) -> Option<u32> {
    let slot = name.parse::<u32>().ok()?;
    (slot.to_string() == name).then_some(slot)
}

fn record_file(base: &Path, slot: u32) -> PathBuf {
    state::dx_dir(base).join(format!("{slot}.json"))
}

fn busy_file(base: &Path, slot: u32) -> PathBuf {
    state::dx_dir(base).join(format!("{slot}.busy"))
}

fn used_file(base: &Path, slot: u32) -> PathBuf {
    state::dx_dir(base).join(format!("{slot}.used"))
}

fn used_at(base: &Path, slot: u32) -> u64 {
    path_io::read_to_string(&used_file(base, slot))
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

fn read_record(base: &Path, slot: u32) -> Result<Record, PathIoError> {
    record_if_exists(base, slot)?.ok_or_else(|| PathIoError::Read {
        path: record_file(base, slot),
        source: ErrorKind::NotFound.into(),
    })
}

fn record_if_exists(base: &Path, slot: u32) -> Result<Option<Record>, PathIoError> {
    let path = record_file(base, slot);
    let Some(bytes) = path_io::read_if_exists(&path)? else {
        return Ok(None);
    };
    let checked = serde_json::from_slice(&bytes)
        .map_err(io::Error::from)
        .and_then(|record: Record| {
            if record.slot == slot {
                Ok(record)
            } else {
                Err(io::Error::new(
                    ErrorKind::InvalidData,
                    format!("it is the record of slot {}", record.slot),
                ))
            }
        });
    checked
        .map(Some)
        .map_err(|source| PathIoError::Read { path, source })
}

// Why: whoever holds the lock exclusively may free the slot, so a record read before the lock can be out of date.
fn lock_then_read(base: &Path, slot: u32, wait: Duration) -> io::Result<(File, Option<Record>)> {
    let file = lease::acquire_shared_at(&busy_file(base, slot), wait)?.into_file();
    Ok((file, record_if_exists(base, slot)?))
}

#[must_use]
#[inline]
pub fn hold_busy(workspace: &Path, wait: Duration) -> Option<Result<BusyHold, dx_error::DxError>> {
    let (dir, record) = match find_lease(workspace) {
        Ok(found) => found?,
        Err(unread) => {
            let error = io::Error::from(unread);
            return Some(Err(dx_error::DxError::from_io(
                format!(
                    "{error}, so dx cannot tell who holds this slot; repair that file, or save what you need from the slot and run dx worktree release --force"
                ),
                &error,
            )));
        }
    };
    let base = dir.parent()?;
    Some(hold_busy_at(base, &record, wait, system_now))
}

pub(crate) fn hold_busy_at(
    base: &Path,
    seen: &Record,
    wait: Duration,
    now: fn() -> u64,
) -> Result<BusyHold, dx_error::DxError> {
    let (file, record) =
        lock_then_read(base, seen.slot, wait).map_err(|error| busy_error(&error, seen.slot))?;
    if !record.is_some_and(|found| found.held) {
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
        dx_error::DxError::from_io(format!("cannot use slot {slot}: {error}"), error)
    }
}

pub(crate) fn in_main_checkout(dir: &Path) -> bool {
    host::resolved(dir)
        .ancestors()
        .map(|ancestor| ancestor.join(".git"))
        .find(|entry| entry.symlink_metadata().is_ok())
        .is_some_and(|entry| entry.is_dir())
}

#[must_use]
#[inline]
pub fn lease_for_workspace(workspace: &Path) -> Option<(PathBuf, Record)> {
    find_lease(workspace).ok().flatten()
}

pub(crate) fn find_lease(workspace: &Path) -> Result<Option<(PathBuf, Record)>, PathIoError> {
    let mut current = workspace;
    while let Some(parent) = current.parent() {
        let slot = current
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(slot_number);
        if let Some(number) = slot
            && let Some(found) = record_if_exists(parent, number)?
        {
            return Ok(Some((current.to_path_buf(), found)));
        }
        current = parent;
    }
    Ok(None)
}

fn marker_bytes(main: &Path) -> Vec<u8> {
    main.as_os_str().as_encoded_bytes().to_vec()
}

fn claim_marker(marker: &Path, bytes: &[u8]) -> io::Result<bool> {
    static CLAIMS: AtomicU32 = AtomicU32::new(0);
    let claim = CLAIMS.fetch_add(1, Ordering::Relaxed);
    let staged = marker.with_extension(format!("claim-{}-{claim}", process_id()));
    dx_atomic_fs::write_scratch(&staged, bytes)?;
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
    path_from_bytes(marker_line(bytes).to_vec()).filter(|main| main.is_absolute())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_marker_matches_a_non_utf8_path_exactly() {
        let name = dx_test_scratch::non_utf8_name("/work/repo-", "");
        let main = Path::new(&name);
        let mut marker = marker_bytes(main);
        assert!(marker_matches(&marker, main));
        marker.push(b'\n');
        assert!(marker_matches(&marker, main));
        assert!(!marker_matches(main.to_string_lossy().as_bytes(), main));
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
            given_up: None,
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
            bypass: false,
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
        assert_eq!(error.code, ErrorCode::NoHome);
        assert!(
            error.message.contains("XDG_CACHE_HOME"),
            "{}",
            error.message
        );
        assert!(error.message.contains("HOME"), "{}", error.message);
    }
}
