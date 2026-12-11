use core::cell::Cell;
use core::cmp::Reverse;
use core::mem;
use core::time::Duration;
use dx_atomic_fs::lease::ExclusiveLease;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::fs::File;
use std::io::{self, ErrorKind, Read as _};
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::thread;

use super::WorktreeError;
use super::bazelisk::{self, Binary, Pin};
use super::cache;
use super::configs::{base_of, stale_configs, still_stale};
use super::git;
use super::host::{
    DiskSpace, Download, Host, MAX_SLOTS_ENV, OutputBase, Server, Snapshot, download_used,
    find_output_bases, linked_output_bases, path_key, same_path, scan_downloads,
    scan_install_bases, scan_output_bases,
};
use super::keep::{Keep, keep, keep_on_reuse, touched_within};
use super::pool::{Health, Pool, Record, Who};

const DAY_SECS: u64 = 24 * 60 * 60;
const STALE_AFTER_SECS: u64 = 30 * DAY_SECS;
pub(crate) const RELEASE_IDLE_SECS: u64 = 8 * 60 * 60;
pub(crate) const RELEASE_LIVE_IDLE_SECS: u64 = 24 * 60 * 60;
pub(crate) const EXTERNAL_GRACE_SECS: u64 = 24 * 60 * 60;
const FREE_LOCK_REASON: &str = "dx: free";
const BASE_DEPTH: usize = 2;

pub const STOP_GRACE_SECS: u64 = 30 * 60;

const SCAN_EXTRA: usize = 4;

const OLD_GIT_HOOK_MARK: &str = "# Written by dx worktree add, which rewrites it.";

const SLOT_UNCLEAN: &str = "slot_unclean";

const IN_USE: &str = "in use";
const SOURCE_DIR: &str = "source";
const SOURCE_CHECKOUT_FILE: &str = "checkout";
const SOURCE_LOCK_FILE: &str = "lock";

pub(crate) const USER_BAZELRC: &str = "user.bazelrc";
const USER_BAZELRC_LIMIT: u64 = 1 << 20;
pub(crate) const SLOT_BAZELRC_LIMIT: u64 = 2 << 20;
pub(crate) const WORKTREE_INCLUDE: &str = ".worktreeinclude";
const SLOT_RC_BEGIN: &str = "# dx: worktree slot settings begin";
const SLOT_RC_END: &str = "# dx: worktree slot settings end";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum State {
    External,
    #[default]
    Free,
    Held,
    Reclaimable,
}

impl State {
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Held => "held",
            Self::Free => "free",
            Self::Reclaimable => "reclaimable",
            Self::External => "external",
        }
    }
}

#[derive(Clone)]
enum Start {
    Create(String),
    Local,
    Remote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AddRequest {
    pub branch: String,
    pub create: Option<String>,
    pub force: bool,
    pub unclaimed: bool,
}

impl AddRequest {
    #[must_use]
    #[inline]
    pub const fn new(branch: String, create: Option<String>, force: bool, unclaimed: bool) -> Self {
        Self {
            branch,
            create,
            force,
            unclaimed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Added {
    pub base: Option<String>,
    pub path: PathBuf,
    pub reused: bool,
    pub slot: u32,
    pub warnings: Vec<Warning>,
}

impl Added {
    #[must_use]
    #[inline]
    pub const fn new(
        base: Option<String>,
        path: PathBuf,
        reused: bool,
        slot: u32,
        warnings: Vec<Warning>,
    ) -> Self {
        Self {
            base,
            path,
            reused,
            slot,
            warnings,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Warning {
    pub code: &'static str,
    pub message: String,
}

impl Warning {
    #[must_use]
    #[inline]
    pub const fn new(code: &'static str, message: String) -> Self {
        Self { code, message }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reclaim {
    pub removed: bool,
    pub skipped: bool,
    pub warning: Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Released {
    pub already_free: bool,
    pub branch: Option<String>,
    pub path: PathBuf,
    pub removed: bool,
    pub slot: Option<u32>,
    pub warnings: Vec<Warning>,
}

impl Released {
    #[must_use]
    #[inline]
    pub const fn new(
        already_free: bool,
        branch: Option<String>,
        path: PathBuf,
        removed: bool,
        slot: Option<u32>,
        warnings: Vec<Warning>,
    ) -> Self {
        Self {
            already_free,
            branch,
            path,
            removed,
            slot,
            warnings,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Row {
    pub branch: Option<String>,
    pub busy: bool,
    pub disk_bytes: Option<u64>,
    pub holder: Option<String>,
    pub path: PathBuf,
    pub prunable: bool,
    pub reason: Option<&'static str>,
    pub server: bool,
    pub slot: Option<u32>,
    pub state: State,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Capacity {
    pub cache_free_bytes: Option<u64>,
    pub memory_available_bytes: Option<u64>,
    pub memory_total_bytes: Option<u64>,
    pub servers: Vec<Server>,
}

impl Capacity {
    #[must_use]
    #[inline]
    pub const fn new(
        cache_free_bytes: Option<u64>,
        memory_available_bytes: Option<u64>,
        memory_total_bytes: Option<u64>,
        servers: Vec<Server>,
    ) -> Self {
        Self {
            cache_free_bytes,
            memory_available_bytes,
            memory_total_bytes,
            servers,
        }
    }

    #[must_use]
    #[inline]
    pub fn servers_rss_bytes(&self) -> u64 {
        self.servers.iter().map(|server| server.rss_bytes).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Listing {
    pub capacity: Capacity,
    pub disk_bytes: Option<u64>,
    pub disk_cache_bytes: Option<u64>,
    pub rows: Vec<Row>,
}

impl Listing {
    #[must_use]
    #[inline]
    pub const fn new(
        capacity: Capacity,
        disk_bytes: Option<u64>,
        disk_cache_bytes: Option<u64>,
        rows: Vec<Row>,
    ) -> Self {
        Self {
            capacity,
            disk_bytes,
            disk_cache_bytes,
            rows,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneSlot {
    pub bytes: u64,
    pub idle_days: u64,
    pub path: PathBuf,
    pub slot: u32,
}

impl PruneSlot {
    #[must_use]
    #[inline]
    pub const fn new(bytes: u64, idle_days: u64, path: PathBuf, slot: u32) -> Self {
        Self {
            bytes,
            idle_days,
            path,
            slot,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneRelease {
    pub bytes: u64,
    pub idle_hours: u64,
    pub path: PathBuf,
    pub record: Record,
    pub slot: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum BaseOwner {
    Bazel,
    Config(u32),
    Install,
    #[default]
    Orphan,
    Slot(u32),
    Source,
}

impl BaseOwner {
    #[must_use]
    #[inline]
    pub const fn slot(self) -> Option<u32> {
        match self {
            Self::Slot(slot) | Self::Config(slot) => Some(slot),
            Self::Bazel | Self::Orphan | Self::Install | Self::Source => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneBase {
    pub bytes: u64,
    pub dir: PathBuf,
    pub owner: BaseOwner,
    pub workspace: PathBuf,
}

impl PruneBase {
    #[must_use]
    #[inline]
    pub const fn new(bytes: u64, dir: PathBuf, owner: BaseOwner, workspace: PathBuf) -> Self {
        Self {
            bytes,
            dir,
            owner,
            workspace,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneCache {
    pub bytes: u64,
    pub path: PathBuf,
    pub slot: u32,
}

impl PruneCache {
    #[must_use]
    #[inline]
    pub const fn new(bytes: u64, path: PathBuf, slot: u32) -> Self {
        Self { bytes, path, slot }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneSkippedCache {
    pub path: PathBuf,
    pub reason: &'static str,
    pub slot: u32,
}

impl PruneSkippedCache {
    #[must_use]
    #[inline]
    pub const fn new(path: PathBuf, reason: &'static str, slot: u32) -> Self {
        Self { path, reason, slot }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneKeptBase {
    pub dir: PathBuf,
    pub owner: BaseOwner,
    pub reason: &'static str,
    pub workspace: PathBuf,
}

impl PruneKeptBase {
    #[must_use]
    #[inline]
    pub const fn new(
        dir: PathBuf,
        owner: BaseOwner,
        reason: &'static str,
        workspace: PathBuf,
    ) -> Self {
        Self {
            dir,
            owner,
            reason,
            workspace,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneExternal {
    pub branch: Option<String>,
    pub bytes: u64,
    pub path: PathBuf,
}

impl PruneExternal {
    #[must_use]
    #[inline]
    pub const fn new(branch: Option<String>, bytes: u64, path: PathBuf) -> Self {
        Self {
            branch,
            bytes,
            path,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneKept {
    pub branch: Option<String>,
    pub path: PathBuf,
    pub reason: &'static str,
}

impl PruneKept {
    #[must_use]
    #[inline]
    pub const fn new(branch: Option<String>, path: PathBuf, reason: &'static str) -> Self {
        Self {
            branch,
            path,
            reason,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneDownloads {
    pub bytes: u64,
    pub cache: PathBuf,
    pub entries: Vec<Download>,
}

impl PruneDownloads {
    #[must_use]
    #[inline]
    pub const fn new(bytes: u64, cache: PathBuf, entries: Vec<Download>) -> Self {
        Self {
            bytes,
            cache,
            entries,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneSkippedSlot {
    pub path: PathBuf,
    pub reason: &'static str,
    pub slot: u32,
}

impl PruneSkippedSlot {
    #[must_use]
    #[inline]
    pub const fn new(path: PathBuf, reason: &'static str, slot: u32) -> Self {
        Self { path, reason, slot }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Applied {
    pub kept: Vec<PruneKept>,
    pub skipped_bases: Vec<PruneKeptBase>,
    pub skipped_caches: Vec<PruneSkippedCache>,
    pub skipped_slots: Vec<PruneSkippedSlot>,
    pub used_downloads: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Pruned {
    pub kept: Vec<PruneKept>,
    pub plan: PrunePlan,
    pub skipped_bases: Vec<PruneKeptBase>,
    pub skipped_caches: Vec<PruneSkippedCache>,
    pub skipped_slots: Vec<PruneSkippedSlot>,
}

impl Pruned {
    #[must_use]
    #[inline]
    pub const fn new(
        kept: Vec<PruneKept>,
        plan: PrunePlan,
        skipped_bases: Vec<PruneKeptBase>,
        skipped_caches: Vec<PruneSkippedCache>,
        skipped_slots: Vec<PruneSkippedSlot>,
    ) -> Self {
        Self {
            kept,
            plan,
            skipped_bases,
            skipped_caches,
            skipped_slots,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct PrunePlan {
    pub bases: Vec<PruneBase>,
    pub caches: Vec<PruneCache>,
    pub downloads: Vec<PruneDownloads>,
    pub externals: Vec<PruneExternal>,
    pub kept_bases: Vec<PruneKeptBase>,
    pub kept_externals: Vec<PruneKept>,
    pub releases: Vec<PruneRelease>,
    pub slots: Vec<PruneSlot>,
}

impl PrunePlan {
    #[must_use]
    #[inline]
    pub fn bytes(&self) -> u64 {
        self.slots
            .iter()
            .map(|slot| slot.bytes)
            .chain(self.releases.iter().map(|release| release.bytes))
            .chain(self.externals.iter().map(|external| external.bytes))
            .chain(self.bases.iter().map(|base| base.bytes))
            .chain(self.caches.iter().map(|cache| cache.bytes))
            .chain(self.downloads.iter().map(|downloads| downloads.bytes))
            .fold(0u64, u64::saturating_add)
    }

    #[must_use]
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.slots.is_empty()
            && self.releases.is_empty()
            && self.externals.is_empty()
            && self.bases.is_empty()
            && self.caches.is_empty()
            && self.downloads.is_empty()
    }
}

enum Hold {
    Alive,
    Free,
    Reclaimable,
    Waiting(&'static str),
}

struct SurplusLimit {
    keep: u32,
    low_disk: bool,
    total: usize,
}

enum Missed {
    Failed(WorktreeError),
    Unclean {
        error: WorktreeError,
        slot: u32,
        warnings: Vec<Warning>,
    },
}

impl From<WorktreeError> for Missed {
    fn from(error: WorktreeError) -> Self {
        Self::Failed(error)
    }
}

struct Choice<'life_a> {
    guard: Option<File>,
    reclaimed: bool,
    record: Option<&'life_a Record>,
}

enum Teardown {
    Done { gone: bool, stuck: Vec<OutputBase> },
    InUse,
    Kept(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Trigger {
    LowDisk,
    OnDemand,
}

#[derive(Debug, Default)]
struct Leftover {
    bases: Vec<OutputBase>,
    slot: Option<&'static str>,
}

pub(crate) fn holder_alive(host: &dyn Host, record: &Record) -> bool {
    holder_running(host, record) || holder_recent(host, record)
}

pub(crate) fn holder_running(host: &dyn Host, record: &Record) -> bool {
    let Some(pid) = record.pid.filter(|pid| host.process_alive(*pid)) else {
        return false;
    };
    let differs = |recorded: &Option<String>, current: Option<String>| {
        recorded
            .as_deref()
            .zip(current.as_deref())
            .is_some_and(|(old, new)| old != new)
    };
    !record.health.gone
        && !differs(&record.boot_id, host.boot_id())
        && !differs(&record.pid_start, host.process_start(pid))
}

fn stamp(host: &dyn Host, record: &mut Record) {
    record.pid_start = record.pid.and_then(|pid| host.process_start(pid));
    record.boot_id = host.boot_id();
}

fn holder_recent(host: &dyn Host, record: &Record) -> bool {
    let last = record.stopped_at.unwrap_or(0).max(record.last_used);
    host.now().saturating_sub(last) < STOP_GRACE_SECS
}

fn hold(pool: &Pool, host: &dyn Host, record: &Record, procs: &Snapshot<'_>) -> Hold {
    hold_known(
        pool,
        host,
        record,
        record.held && pool.busy(record.slot),
        procs,
    )
}

fn hold_known(
    pool: &Pool,
    host: &dyn Host,
    record: &Record,
    busy: bool,
    procs: &Snapshot<'_>,
) -> Hold {
    hold_without_git(pool, host, record, busy, procs)
        .unwrap_or_else(|| hold_by_git(pool, host, record))
}

fn hold_without_git(
    pool: &Pool,
    host: &dyn Host,
    record: &Record,
    busy: bool,
    procs: &Snapshot<'_>,
) -> Option<Hold> {
    if !record.held {
        return Some(Hold::Free);
    }
    let path = pool.slot_path(record.slot);
    if busy || holder_alive(host, record) || procs.inside(&path) == Some(true) {
        return Some(Hold::Alive);
    }
    None
}

fn hold_by_git(pool: &Pool, host: &dyn Host, record: &Record) -> Hold {
    keep(host, &pool.main, &pool.slot_path(record.slot))
        .map_or(Hold::Reclaimable, |kept| Hold::Waiting(kept.holder_gone()))
}

fn holds_of(
    pool: &Pool,
    host: &dyn Host,
    records: &[Record],
    busy_flags: &[bool],
    procs: &Snapshot<'_>,
) -> Vec<Hold> {
    let cheap: Vec<Option<Hold>> = records
        .iter()
        .zip(busy_flags)
        .map(|(record, busy)| hold_without_git(pool, host, record, record.held && *busy, procs))
        .collect();
    thread::scope(|scope| {
        let mut workers = Vec::with_capacity(records.len());
        for (record, found) in records.iter().zip(cheap) {
            workers.push(found.ok_or_else(|| scope.spawn(move || hold_by_git(pool, host, record))));
        }
        workers
            .into_iter()
            .map(|slot| match slot {
                Ok(hold) => hold,
                Err(worker) => worker.join().unwrap_or_else(|panic| resume_unwind(panic)),
            })
            .collect()
    })
}

fn surplus_slots(
    pool: &Pool,
    host: &dyn Host,
    records: &[Record],
    limit: &SurplusLimit,
    procs: &Snapshot<'_>,
) -> Vec<u32> {
    let max = host.max_slots();
    if max == 0 {
        return Vec::new();
    }
    let mut want = limit.total.saturating_sub(max);
    if want == 0 && limit.low_disk {
        want = 1;
    }
    if want == 0 {
        return Vec::new();
    }
    let mut candidates: Vec<&Record> = records
        .iter()
        .filter(|record| record.slot != limit.keep && !record.held && !record.health.broken)
        .collect();
    candidates.sort_by_key(|record| (record.last_used, record.slot));
    let mut picked = Vec::new();
    for record in candidates.into_iter().take(want.saturating_add(SCAN_EXTRA)) {
        if picked.len() == want || host.interrupted().is_some() {
            break;
        }
        if deletable(pool, host, record, procs) {
            picked.push(record.slot);
        }
    }
    picked
}

fn deletable(pool: &Pool, host: &dyn Host, record: &Record, procs: &Snapshot<'_>) -> bool {
    if record.held || record.health.broken {
        return false;
    }
    let path = pool.slot_path(record.slot);
    if pool.busy(record.slot) || procs.inside(&path) != Some(false) {
        return false;
    }
    keep_on_reuse(host, &pool.main, &path).is_none()
}

fn delete_surplus(pool: &Pool, host: &dyn Host, keep: u32, low_disk: bool) {
    let records = pool.records();
    let total = records
        .iter()
        .filter(|record| !record.health.broken)
        .count();
    let picked = surplus_slots(
        pool,
        host,
        &records,
        &SurplusLimit {
            keep,
            low_disk,
            total,
        },
        &Snapshot::new(host),
    );
    if picked.is_empty() {
        return;
    }
    let Ok(_lock) = pool.lock() else {
        return;
    };
    let bases = scan_output_bases(&host.output_roots(&host.servers()));
    let procs = Snapshot::new(host);
    for slot in picked {
        let Some(record) = pool.record(slot) else {
            continue;
        };
        if slot != keep && deletable(pool, host, &record, &procs) {
            drop(delete_slot(pool, host, slot, &bases));
        }
    }
}

fn reclaimable(pool: &Pool, host: &dyn Host, record: &Record, procs: &Snapshot<'_>) -> bool {
    matches!(hold(pool, host, record, procs), Hold::Reclaimable)
}

fn describe_holder(pool: &Pool, host: &dyn Host, record: &Record) -> String {
    record
        .holder(pool.busy(record.slot) || holder_alive(host, record))
        .unwrap_or_else(|| "nobody".to_owned())
}

fn resolve_start(pool: &Pool, branch: &str, create: Option<&str>) -> Result<Start, WorktreeError> {
    let main = &pool.main;
    if let Some(requested) = create {
        if git::branch_exists(main, branch) {
            return Err(WorktreeError::usage(
                "branch_exists",
                &format!("branch {branch} already exists; run the command without --create"),
            ));
        }
        if !git::ref_exists(main, requested) {
            return Err(WorktreeError::usage(
                "unknown_ref",
                &format!(
                    "--create base {requested} does not name a commit; pass --create=origin/<branch> or a commit"
                ),
            ));
        }
        return Ok(Start::Create(requested.to_owned()));
    }
    if git::branch_exists(main, branch) {
        return Ok(Start::Local);
    }
    if git::ref_exists(main, &format!("origin/{branch}")) {
        return Ok(Start::Remote);
    }
    Ok(Start::Create(git::default_base(main)?))
}

fn target_ref(start: &Start, branch: &str) -> String {
    match start.clone() {
        Start::Create(base) => base,
        Start::Local => branch.to_owned(),
        Start::Remote => format!("origin/{branch}"),
    }
}

fn rank(candidates: &mut Vec<&Record>, branch: &str, digest: Option<&str>) {
    candidates.sort_by_key(|record| {
        (
            record.last_branch.as_deref() != Some(branch),
            digest.is_none() || record.lock_digest.as_deref() != digest,
            Reverse(record.last_used),
            record.slot,
        )
    });
}

fn busy_error(pool: &Pool, slot: u32) -> WorktreeError {
    WorktreeError::refused(
        "slot_busy",
        &format!(
            "slot {slot} at {} is running a dx command; wait for it to finish",
            pool.slot_path(slot).display()
        ),
    )
}

fn first_quiet<'life_a>(
    pool: &Pool,
    ranked: &[&'life_a Record],
    quiet: &mut Option<File>,
    usable: &dyn Fn(&Record) -> bool,
) -> Result<Option<&'life_a Record>, WorktreeError> {
    for record in ranked {
        if let Some(guard) = pool.try_quiet(record.slot)?
            && usable(record)
        {
            *quiet = Some(guard);
            return Ok(Some(record));
        }
    }
    Ok(None)
}

pub(crate) fn held_on<'life_a>(
    records: &'life_a [Record],
    branch: &str,
) -> Option<&'life_a Record> {
    records
        .iter()
        .find(|record| record.held && record.branch.as_deref() == Some(branch))
}

fn renew(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    record: &Record,
    now: u64,
) -> Result<Option<Warning>, WorktreeError> {
    if holder_alive(host, record) || who.pid == 0 || !host.process_alive(who.pid) {
        return Ok(None);
    }
    let mut renewed = record.clone();
    renewed.pid = Some(who.pid);
    stamp(host, &mut renewed);
    renewed.health.gone = false;
    renewed.last_used = now;
    pool.write(&renewed)?;
    Ok(Some(Warning {
        code: "holder_renewed",
        message: format!(
            "the recorded holder of slot {} was not running; it is now pid {}",
            record.slot, who.pid
        ),
    }))
}

fn reuse_held(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    branch: &str,
) -> Result<Option<Added>, WorktreeError> {
    let _lock = pool.lock()?;
    let _unused1 = pool.forget_missing();
    let records = pool.records();
    let Some(record) = held_on(&records, branch).filter(|record| record.held_by(who)) else {
        return Ok(None);
    };
    let warnings = renew(pool, host, who, record, host.now())?
        .into_iter()
        .collect();
    let path = pool.slot_path(record.slot);
    refresh_slot_bazelrc(host, &pool.main, &path)?;
    Ok(Some(Added {
        base: None,
        path,
        reused: true,
        slot: record.slot,
        warnings,
    }))
}

#[inline]
pub fn add(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
) -> Result<Added, WorktreeError> {
    check_branch(pool, &request.branch)?;
    if let Some(added) = reuse_held(pool, host, who, &request.branch)? {
        return Ok(added);
    }
    let warnings = refresh(pool, host)?;
    lease(pool, host, who, request, &[], warnings)
}

pub(crate) fn check_branch(pool: &Pool, branch: &str) -> Result<(), WorktreeError> {
    if branch.is_empty() || !git::succeeds(&pool.main, &["check-ref-format", "--branch", branch]) {
        return Err(WorktreeError::usage(
            "invalid_branch",
            &format!(
                "{branch:?} is not a branch name; pick a name that git check-ref-format --branch accepts"
            ),
        ));
    }
    Ok(())
}

pub(crate) fn refresh(pool: &Pool, host: &dyn Host) -> Result<Vec<Warning>, WorktreeError> {
    let mut warnings = Vec::new();
    stop_check(host)?;
    let fetched = git::run_until(
        &pool.main,
        &["fetch", "--quiet", "origin"],
        Duration::from_secs(300),
        &|| host.interrupted(),
    );
    if let Err(error) = fetched {
        stop_check(host)?;
        if git::succeeds(&pool.main, &["remote", "get-url", "origin"]) {
            warnings.push(Warning {
                code: "fetch_failed",
                message: format!("cannot fetch origin, using local refs: {error}"),
            });
        }
    }
    Ok(warnings)
}

pub(crate) fn lease(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
    skip: &[u32],
    warnings: Vec<Warning>,
) -> Result<Added, WorktreeError> {
    let lock = pool.lock()?;
    lease_locked(pool, host, who, request, skip, warnings, lock)
}

fn drop_old_git_hook(main: &Path) -> Result<(), WorktreeError> {
    let hook = main.join(git::line(
        main,
        &["rev-parse", "--git-path", "hooks/reference-transaction"],
    )?);
    match fs::read(&hook) {
        Ok(bytes) if String::from_utf8_lossy(&bytes).lines().nth(1) == Some(OLD_GIT_HOOK_MARK) => {
            Ok(fs::remove_file(&hook)?)
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn lease_locked(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
    skipped: &[u32],
    mut warnings: Vec<Warning>,
    mut lock: ExclusiveLease,
) -> Result<Added, WorktreeError> {
    let mut skip = skipped.to_vec();
    loop {
        match lease_once(pool, host, who, request, &skip, warnings, lock) {
            Ok(mut added) => {
                if let Err(error) = drop_old_git_hook(&pool.main) {
                    added.warnings.push(Warning {
                        code: "git_hook_failed",
                        message: format!(
                            "cannot remove the old dx git hook of the main checkout: {}",
                            error.message
                        ),
                    });
                }
                return Ok(added);
            }
            Err(Missed::Failed(error)) => return Err(error),
            Err(Missed::Unclean {
                slot,
                error,
                warnings: kept,
            }) => {
                warnings = kept;
                warnings.push(Warning {
                    code: "slot_skipped",
                    message: format!(
                        "skipped free slot {slot}: {}; fix its permissions or run `dx worktree prune --apply`",
                        error.message
                    ),
                });
                skip.push(slot);
                lock = pool.lock()?;
            }
        }
    }
}

fn held_branch(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
    record: &Record,
    now: u64,
    warnings: &mut Vec<Warning>,
) -> Result<Option<Added>, Missed> {
    let branch = request.branch.as_str();
    let path = pool.slot_path(record.slot);
    if record.held_by(who) {
        warnings.extend(renew(pool, host, who, record, now)?);
        return Ok(Some(Added {
            base: None,
            path,
            reused: true,
            slot: record.slot,
            warnings: mem::take(warnings),
        }));
    }
    if request.force {
        return adopt(pool, host, who, record, now, warnings).map(Some);
    }
    let held = hold(pool, host, record, &Snapshot::new(host));
    stop_check(host)?;
    if !matches!(held, Hold::Reclaimable) {
        let mut message = format!(
            "branch {branch} is held by slot {} at {}, leased to {}",
            record.slot,
            path.display(),
            describe_holder(pool, host, record)
        );
        if let Hold::Waiting(reason) = held {
            message = format!("{message}; {reason}");
        }
        if who.bypass {
            warnings.push(Warning {
                code: "branch_taken_over",
                message: format!("{message}; took it over in bypass mode"),
            });
            return adopt(pool, host, who, record, now, warnings).map(Some);
        }
        message.push_str("; pick another branch or pass --force to take it over");
        return Err(WorktreeError::refused("branch_held", &message).into());
    }
    Ok(None)
}

fn adopt(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    record: &Record,
    now: u64,
    warnings: &mut Vec<Warning>,
) -> Result<Added, Missed> {
    if pool.busy(record.slot) {
        return Err(busy_error(pool, record.slot).into());
    }
    let mut adopted = record.clone();
    adopted.lease_to(who);
    stamp(host, &mut adopted);
    adopted.last_used = now;
    pool.write(&adopted)?;
    Ok(Added {
        base: None,
        path: pool.slot_path(record.slot),
        reused: true,
        slot: record.slot,
        warnings: mem::take(warnings),
    })
}

fn ensure_not_checked_out(
    pool: &Pool,
    branch: &str,
    takeover: Option<&Record>,
) -> Result<(), WorktreeError> {
    for checkout in pool.checkouts()? {
        if checkout.branch.as_deref() == Some(branch)
            && !takeover
                .is_some_and(|record| same_path(&checkout.path, &pool.slot_path(record.slot)))
        {
            return Err(WorktreeError::refused(
                "branch_held",
                &format!(
                    "branch {branch} is checked out at {p}; cd {p} or pick another branch",
                    p = checkout.path.display()
                ),
            ));
        }
    }
    Ok(())
}

fn choose<'life_a>(
    pool: &Pool,
    host: &dyn Host,
    records: &'life_a [Record],
    branch: &str,
    digest: Option<&str>,
    skip: &[u32],
    takeover: Option<&'life_a Record>,
) -> Result<Choice<'life_a>, WorktreeError> {
    let procs = Snapshot::new(host);
    let mut guard = None;
    let mut free: Vec<&Record> = records
        .iter()
        .filter(|record| !record.held && !record.health.broken && !skip.contains(&record.slot))
        .collect();
    rank(&mut free, branch, digest);
    let mut reclaimed = takeover.is_some();
    let mut chosen = takeover;
    if chosen.is_none() {
        let vacant = |record: &Record| {
            let path = pool.slot_path(record.slot);
            procs.inside_besides_ancestors(&path) != Some(true)
                && keep_on_reuse(host, &pool.main, &path).is_none()
        };
        chosen = first_quiet(pool, &free, &mut guard, &vacant)?;
    }
    if chosen.is_none() {
        let mut candidates: Vec<&Record> = records
            .iter()
            .filter(|record| {
                !skip.contains(&record.slot) && reclaimable(pool, host, record, &procs)
            })
            .collect();
        stop_check(host)?;
        rank(&mut candidates, branch, digest);
        chosen = first_quiet(pool, &candidates, &mut guard, &|_| true)?;
        reclaimed = chosen.is_some();
    }
    Ok(Choice {
        guard,
        record: chosen,
        reclaimed,
    })
}

fn pool_room(
    host: &dyn Host,
    who: &Who,
    records: &[Record],
) -> Result<Option<Warning>, WorktreeError> {
    let max = host.max_slots();
    let total = records.len();
    if max == 0 || total < max {
        return Ok(None);
    }
    let held = records.iter().filter(|record| record.held).count();
    let full = format!(
        "{total} slots exist, {held} of them held, and {MAX_SLOTS_ENV} is {max}; the others are in use, broken or keep work a new lease would discard"
    );
    if who.bypass {
        return Ok(Some(Warning {
            code: "pool_full",
            message: format!("{full}; added a slot anyway in bypass mode"),
        }));
    }
    Err(WorktreeError::refused(
        "pool_full",
        &format!("{full}; release a slot with `dx worktree release`, or raise {MAX_SLOTS_ENV}"),
    ))
}

fn stale_slots(records: &[Record], chosen: Option<&Record>, now: u64) -> Vec<u32> {
    records
        .iter()
        .filter(|record| {
            !record.held
                && Some(record.slot) != chosen.map(|picked| picked.slot)
                && (record.health.broken
                    || now.saturating_sub(record.last_used) >= STALE_AFTER_SECS)
        })
        .map(|record| record.slot)
        .collect()
}

fn delete_stale(pool: &Pool, host: &dyn Host, stale: &[u32]) {
    let bases = if stale.is_empty() {
        Vec::new()
    } else {
        scan_output_bases(&host.output_roots(&host.servers()))
    };
    for slot in stale {
        drop(delete_slot(pool, host, *slot, &bases));
    }
}

fn disk_pressure(
    pool: &Pool,
    host: &dyn Host,
    branch: &str,
    slot: u32,
    reuse: Option<u32>,
    lock: &ExclusiveLease,
) -> Result<(bool, Option<Warning>), WorktreeError> {
    let low = low_disk(host, &pool.base);
    let low_now = low.is_some();
    let mut warning = low.map(|found| reclaim_locked(pool, host, Some(slot), found, lock).warning);
    if let Some(dropped) = make_room(pool, host, branch, reuse)? {
        match warning.as_mut() {
            Some(found) => {
                found.message = format!("{}; {dropped}", found.message);
            }
            None => {
                warning = Some(Warning {
                    code: "disk_low",
                    message: dropped,
                });
            }
        }
    }
    Ok((low_now, warning))
}

fn holder_gone(host: &dyn Host, who: &Who) -> Option<Warning> {
    if host.process_alive(who.pid) {
        return None;
    }
    Some(Warning {
        code: "holder_gone",
        message: format!(
            "holder pid {} is not running, so the slot can be reclaimed once its tree is clean and pushed; run add from the long-lived agent shell",
            who.pid
        ),
    })
}

fn new_placeholder(
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
    slot: u32,
    chosen: Option<&Record>,
    now: u64,
) -> Record {
    let mut placeholder = Record {
        agent: who.agent.clone(),
        boot_id: None,
        branch: Some(request.branch.clone()),
        health: Health::default(),
        held: true,
        last_branch: chosen
            .and_then(|record| record.branch.clone().or_else(|| record.last_branch.clone())),
        last_used: now,
        leased_at: now,
        lock_digest: chosen.and_then(|record| record.lock_digest.clone()),
        pid: Some(who.pid),
        pid_start: None,
        session: who.session.clone(),
        slot,
        stopped_at: None,
        unclaimed: request.unclaimed,
    };
    stamp(host, &mut placeholder);
    placeholder
}

fn free_failed_slot(pool: &Pool, slot: u32, placeholder: &Record) {
    let path = pool.slot_path(slot);
    let mut freed = placeholder.clone();
    freed.free();
    drop(pool.write(&freed));
    drop(git::run(
        &pool.main,
        &[
            OsStr::new("worktree"),
            OsStr::new("lock"),
            OsStr::new("--reason"),
            OsStr::new(FREE_LOCK_REASON),
            path.as_os_str(),
        ],
    ));
}

fn remove_fresh_slot(pool: &Pool, host: &dyn Host, slot: u32) {
    let path = pool.slot_path(slot);
    pool.remove(slot);
    drop(git::run(
        &pool.main,
        &[
            OsStr::new("worktree"),
            OsStr::new("remove"),
            OsStr::new("--force"),
            path.as_os_str(),
        ],
    ));
    let _removed = host.remove_tree(&path);
    drop(git::run(&pool.main, &["worktree", "prune"]));
}

fn lease_once(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
    skip: &[u32],
    mut warnings: Vec<Warning>,
    lock: ExclusiveLease,
) -> Result<Added, Missed> {
    let branch = request.branch.as_str();
    let _unused2 = pool.forget_missing();
    let now = host.now();
    let records = pool.records();
    let takeover = match held_on(&records, branch) {
        Some(record) => {
            if let Some(added) = held_branch(pool, host, who, request, record, now, &mut warnings)?
            {
                return Ok(added);
            }
            Some(record)
        }
        None => None,
    };
    let mut quiet: Option<File> = None;
    if let Some(record) = takeover {
        match pool.try_quiet(record.slot)? {
            Some(guard) => quiet = Some(guard),
            None => return Err(busy_error(pool, record.slot).into()),
        }
    }
    ensure_not_checked_out(pool, branch, takeover)?;
    let start = resolve_start(pool, branch, request.create.as_deref())?;
    let target = target_ref(&start, branch);
    let digest = git::lock_digest(&pool.main, &target);
    let choice = choose(
        pool,
        host,
        &records,
        branch,
        digest.as_deref(),
        skip,
        takeover,
    )?;
    if let Some(guard) = choice.guard {
        quiet = Some(guard);
    }
    let chosen = choice.record;
    let reclaimed = choice.reclaimed;
    delete_stale(pool, host, &stale_slots(&records, chosen, now));
    if chosen.is_none() {
        warnings.extend(pool_room(host, who, &pool.records())?);
    }
    let slot = chosen.map_or_else(|| pool.next_slot(&records), |record| record.slot);
    let fresh = chosen.is_none();
    if fresh {
        quiet = pool.try_quiet(slot)?;
    }
    let _quiet = quiet;
    let reuse = chosen
        .filter(|record| !record.held)
        .map(|record| record.slot);
    let (low_now, disk_warning) = disk_pressure(pool, host, branch, slot, reuse, &lock)?;
    warnings.extend(disk_warning);
    warnings.extend(holder_gone(host, who));
    let placeholder = new_placeholder(host, who, request, slot, chosen, now);
    stop_check(host)?;
    if fresh {
        fs::create_dir_all(pool.slot_path(slot)).map_err(WorktreeError::from)?;
    }
    pool.write(&placeholder)?;
    drop(lock);
    let outcome = switch_slot(
        pool,
        host,
        &SlotSwitch {
            branch,
            fresh,
            reclaimed,
            slot,
            start: &start,
            target: &target,
        },
    );
    let path = pool.slot_path(slot);
    if let Err(error) = outcome {
        if fresh {
            remove_fresh_slot(pool, host, slot);
        } else {
            free_failed_slot(pool, slot, &placeholder);
            if takeover.is_none() && error.code == SLOT_UNCLEAN {
                return Err(Missed::Unclean {
                    error,
                    slot,
                    warnings,
                });
            }
        }
        return Err(error.into());
    }
    let mut record = placeholder;
    record.lock_digest = git::lock_digest(&path, "HEAD");
    pool.write(&record)?;
    delete_surplus(pool, host, slot, low_now);
    Ok(Added {
        base: match start {
            Start::Create(base) => Some(base),
            Start::Local | Start::Remote => None,
        },
        path,
        reused: false,
        slot,
        warnings,
    })
}

fn clean_slot(host: &dyn Host, path: &Path) -> Result<(), WorktreeError> {
    const CLEAN: [&str; 4] = ["clean", "-ffdxq", "-e", "/bazel-*"];
    let unclean = |reason: String| {
        WorktreeError::refused(
            SLOT_UNCLEAN,
            &format!("cannot clean {}: {reason}", path.display()),
        )
    };
    if git::run(path, &CLEAN).is_ok() {
        return Ok(());
    }
    let listing = git::run(path, &["ls-files", "-z", "--others", "--directory"])
        .map_err(|error| unclean(error.message))?;
    for entry in listing
        .split('\0')
        .filter(|entry| !entry.is_empty() && !entry.starts_with("bazel-"))
    {
        let full = path.join(entry.trim_end_matches('/'));
        dx_os_sys::fs::make_writable(&full);
        if entry.ends_with('/') && !host.remove_tree(&full) {
            return Err(unclean(format!("{entry} cannot be deleted")));
        }
    }
    let _unused3 = git::run(path, &CLEAN).map_err(|error| unclean(error.message))?;
    Ok(())
}

fn make_room(
    pool: &Pool,
    host: &dyn Host,
    branch: &str,
    reuse: Option<u32>,
) -> Result<Option<String>, WorktreeError> {
    let full = |space: Option<DiskSpace>| space.filter(|found| super::disk::is_full(found.free));
    let Some(mut space) = full(host.disk_space(&pool.base)) else {
        return Ok(None);
    };
    if let Some(slot) = reuse {
        let path = pool.slot_path(slot);
        let bases = scan_output_bases(&host.output_roots(&host.servers()));
        let owned: Vec<&OutputBase> = bases_of(&bases, &path)
            .into_iter()
            .filter(|base| disk_low(host, &base.dir))
            .collect();
        if !owned.is_empty() && !stop_server(host, &path) {
            let _dropped = drop_bases(host, &owned);
            let after = host.disk_space(&pool.base);
            if let Some(still) = full(after) {
                space = still;
            } else {
                let free = after.map_or_else(|| "unknown".to_owned(), |found| size(found.free));
                return Ok(Some(format!(
                    "disk full: {} free; removed the output bases of slot {slot}, which this lease reuses; {free} free now",
                    size(space.free)
                )));
            }
        }
    }
    Err(WorktreeError::refused(
        "disk_full",
        &format!(
            "disk full: {} free at {}; cannot check out {branch}; free disk space with `dx worktree prune --apply --bases`",
            size(space.free),
            pool.base.display()
        ),
    ))
}

struct SlotSwitch<'input> {
    branch: &'input str,
    fresh: bool,
    reclaimed: bool,
    slot: u32,
    start: &'input Start,
    target: &'input str,
}

fn switch_slot(pool: &Pool, host: &dyn Host, switch: &SlotSwitch<'_>) -> Result<(), WorktreeError> {
    let SlotSwitch {
        branch,
        fresh,
        reclaimed,
        slot,
        start,
        target,
    } = *switch;
    let path = pool.slot_path(slot);
    stop_check(host)?;
    if fresh {
        fs::create_dir_all(&pool.base).map_err(WorktreeError::from)?;
        let _unused4 = git::run(
            &pool.main,
            &[
                OsStr::new("worktree"),
                OsStr::new("add"),
                OsStr::new("--detach"),
                OsStr::new("--quiet"),
                path.as_os_str(),
                OsStr::new(target),
            ],
        )?;
    } else {
        if reclaimed {
            let _unused5 = stop_server(host, &path);
            stop_check(host)?;
        }
        drop(git::run(
            &pool.main,
            &[
                OsStr::new("worktree"),
                OsStr::new("unlock"),
                path.as_os_str(),
            ],
        ));
        let _unused6 = git::run(&path, &["reset", "--hard", "--quiet"])?;
        clean_slot(host, &path)?;
    }
    let _unused7 = match start.clone() {
        Start::Create(base) => git::run(
            &path,
            &[
                "switch",
                "--quiet",
                "-c",
                branch,
                "--no-track",
                base.as_str(),
            ],
        )?,
        Start::Local => git::run(&path, &["switch", "--quiet", branch])?,
        Start::Remote => git::run(
            &path,
            &[
                "switch",
                "--quiet",
                "-c",
                branch,
                "--track",
                &format!("origin/{branch}"),
            ],
        )?,
    };
    let _unused8 = copy_includes(host, &pool.main, &path)?;
    Ok(())
}

pub(crate) fn copy_includes(
    host: &dyn Host,
    main: &Path,
    dest: &Path,
) -> Result<usize, WorktreeError> {
    let patterns = main.join(WORKTREE_INCLUDE);
    if !patterns.is_file() {
        return Ok(0);
    }
    let matched = git::run(
        main,
        &[
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-from=.worktreeinclude",
        ],
    )?;
    let ignored = if matched.is_empty() {
        String::new()
    } else {
        git::run_with_input(main, &["check-ignore", "-z", "--stdin"], matched.as_bytes())?
    };
    let mut copied = 0usize;
    for relative in ignored.split('\0').filter(|name| !name.is_empty()) {
        let from = main.join(relative);
        if !from.is_file() {
            continue;
        }
        let to = dest.join(relative);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(WorktreeError::from)?;
        }
        if relative == USER_BAZELRC {
            let user = user_bazelrc(&from).map_err(WorktreeError::from)?;
            let _written = write_slot_bazelrc(host, dest, &user)?;
        } else {
            let _unused9 = fs::copy(&from, &to).map_err(WorktreeError::from)?;
        }
        copied = copied.saturating_add(1);
    }
    let main_rc_absent = fs::symlink_metadata(main.join(USER_BAZELRC))
        .is_err_and(|error| error.kind() == ErrorKind::NotFound);
    if main_rc_absent && write_only_slot_settings(host, dest, &patterns)? {
        copied = copied.saturating_add(1);
    }
    Ok(copied)
}

fn refresh_slot_bazelrc(host: &dyn Host, main: &Path, dest: &Path) -> Result<(), WorktreeError> {
    let patterns = main.join(WORKTREE_INCLUDE);
    if !patterns.is_file() {
        return Ok(());
    }
    let to = dest.join(USER_BAZELRC);
    match fs::symlink_metadata(&to) {
        Ok(meta) if meta.is_file() => {
            let text = read_bounded(&to, SLOT_BAZELRC_LIMIT).map_err(WorktreeError::from)?;
            let user = without_slot_block(&to, &text).map_err(WorktreeError::from)?;
            if slot_takes_user_bazelrc(dest, &patterns) {
                let _written = write_slot_bazelrc(host, dest, &user)?;
            }
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let _written = write_only_slot_settings(host, dest, &patterns)?;
            Ok(())
        }
        Ok(_) => Ok(()),
        Err(error) => Err(WorktreeError::from(error)),
    }
}

fn write_only_slot_settings(
    host: &dyn Host,
    dest: &Path,
    patterns: &Path,
) -> Result<bool, WorktreeError> {
    let to = dest.join(USER_BAZELRC);
    dx_atomic_fs::write_scratch(&to, b"").map_err(WorktreeError::from)?;
    if slot_takes_user_bazelrc(dest, patterns) && write_slot_bazelrc(host, dest, "")? {
        return Ok(true);
    }
    fs::remove_file(&to).map_err(WorktreeError::from)?;
    Ok(false)
}

fn write_slot_bazelrc(host: &dyn Host, dest: &Path, user: &str) -> Result<bool, WorktreeError> {
    let to = dest.join(USER_BAZELRC);
    dx_atomic_fs::write_scratch(&to, user.as_bytes()).map_err(WorktreeError::from)?;
    let block = host.slot_rc(dest);
    if block.is_empty() {
        return Ok(false);
    }
    dx_atomic_fs::write_scratch(&to, with_slot_block(&block, user).as_bytes())
        .map_err(WorktreeError::from)?;
    Ok(true)
}

fn slot_takes_user_bazelrc(dest: &Path, patterns: &Path) -> bool {
    git::included(dest, patterns).is_ok_and(|names| names.iter().any(|name| name == USER_BAZELRC))
        && git::run(dest, &["check-ignore", "--quiet", USER_BAZELRC]).is_ok()
}

fn with_slot_block(block: &[String], user: &str) -> String {
    let mut text = format!("{SLOT_RC_BEGIN}\n");
    for line in block {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(SLOT_RC_END);
    text.push('\n');
    text.push_str(user);
    text
}

pub(crate) fn without_slot_block(path: &Path, text: &str) -> io::Result<String> {
    let mut inside = false;
    let mut kept = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        match line.trim_end() {
            SLOT_RC_BEGIN => inside = true,
            SLOT_RC_END if inside => inside = false,
            _ if !inside => kept.push_str(line),
            _ => {}
        }
    }
    if inside {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!(
                "{} has a {SLOT_RC_BEGIN:?} line without a {SLOT_RC_END:?} line; delete the begin line or add the end line after dx's settings",
                path.display()
            ),
        ));
    }
    Ok(kept)
}

pub(crate) fn open_regular(path: &Path) -> io::Result<(File, u64)> {
    let not_regular = || {
        io::Error::new(
            ErrorKind::InvalidInput,
            format!("{} is not a regular file", path.display()),
        )
    };
    if !fs::metadata(path)?.is_file() {
        return Err(not_regular());
    }
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(not_regular());
    }
    Ok((file, meta.len()))
}

pub(crate) fn user_bazelrc(from: &Path) -> io::Result<String> {
    let text = read_bounded(from, USER_BAZELRC_LIMIT)?;
    Ok(without_output_base(&without_slot_block(from, &text)?))
}

pub(crate) fn read_bounded(path: &Path, limit: u64) -> io::Result<String> {
    let too_large = || {
        io::Error::new(
            ErrorKind::InvalidData,
            format!("{} is larger than {limit} bytes", path.display()),
        )
    };
    let (file, len) = open_regular(path)?;
    if len > limit {
        return Err(too_large());
    }
    let mut text = String::new();
    let _read = file
        .take(limit.saturating_add(1))
        .read_to_string(&mut text)?;
    if u64::try_from(text.len()).map_or(true, |read| read > limit) {
        return Err(too_large());
    }
    Ok(text)
}

fn without_output_base(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|line| {
            let mut words = line.split_whitespace();
            let startup = words
                .next()
                .is_some_and(|command| command == "startup" || command.starts_with("startup:"));
            !(startup
                && words.any(|word| word == "--output_base" || word.starts_with("--output_base=")))
        })
        .collect()
}

#[inline]
pub fn claim(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    workspace: &Path,
) -> Result<Option<u32>, WorktreeError> {
    let Some(slot) = pool.slot_of(workspace) else {
        return Ok(None);
    };
    if !pool
        .record(slot)
        .is_some_and(|record| record.claimable_by(who))
    {
        return Ok(None);
    }
    let _lock = pool.lock()?;
    let Some(mut record) = pool.record(slot).filter(|record| record.claimable_by(who)) else {
        return Ok(None);
    };
    record.lease_to(who);
    stamp(host, &mut record);
    pool.write(&record)?;
    Ok(Some(slot))
}

#[inline]
pub fn release(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    path: &Path,
    force: bool,
) -> Result<Released, WorktreeError> {
    let mut released = match pool.slot_of(path) {
        Some(slot) => {
            let _lock = pool.lock()?;
            release_locked(pool, host, who, slot, None, force)?
        }
        None => release_external(pool, host, path, force)?,
    };
    released
        .warnings
        .extend(reclaim(pool, host, None).map(|reclaimed| reclaimed.warning));
    Ok(released)
}

pub(crate) fn release_lease(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    lease: &Record,
) -> Result<Released, WorktreeError> {
    let _lock = pool.lock()?;
    release_locked(pool, host, who, lease.slot, Some(lease), false)
}

fn orphan_record(pool: &Pool, slot: u32) -> Option<Record> {
    let path = pool.slot_path(slot);
    let checkout = pool
        .checkouts()
        .ok()?
        .into_iter()
        .find(|checkout| same_path(&checkout.path, &path))?;
    Some(Record {
        agent: None,
        boot_id: None,
        branch: checkout.branch,
        health: Health::default(),
        held: true,
        last_branch: None,
        last_used: 0,
        leased_at: 0,
        lock_digest: None,
        pid: None,
        pid_start: None,
        session: None,
        slot,
        stopped_at: None,
        unclaimed: false,
    })
}

fn gone_slot(pool: &Pool, slot: u32, path: PathBuf, branch: Option<String>) -> Released {
    pool.remove(slot);
    drop(git::run(
        &pool.main,
        &[
            OsStr::new("worktree"),
            OsStr::new("unlock"),
            path.as_os_str(),
        ],
    ));
    drop(git::run(&pool.main, &["worktree", "prune"]));
    Released {
        already_free: true,
        branch,
        path,
        removed: false,
        slot: Some(slot),
        warnings: Vec::new(),
    }
}

fn ensure_pushed(
    pool: &Pool,
    host: &dyn Host,
    slot: u32,
    slot_path: &Path,
) -> Result<(), WorktreeError> {
    keep(host, &pool.main, slot_path).map_or(Ok(()), |kept| {
        Err(WorktreeError::refused(
            kept.code(),
            &format!(
                "slot {slot} at {} {}",
                slot_path.display(),
                kept.next_step()
            ),
        ))
    })
}

fn release_locked(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    slot: u32,
    expected: Option<&Record>,
    force: bool,
) -> Result<Released, WorktreeError> {
    let slot_path = pool.slot_path(slot);
    let Some(record) = pool.record(slot).or_else(|| orphan_record(pool, slot)) else {
        if !slot_path.exists() {
            return Ok(gone_slot(pool, slot, slot_path, None));
        }
        return Err(WorktreeError::usage(
            "not_a_slot",
            &format!("slot {slot} has no lease record; pass a path from dx worktree list"),
        ));
    };
    if expected.is_some_and(|lease| !same_lease(&record, lease)) {
        return Err(WorktreeError::refused(
            "lease_changed",
            &format!("slot {slot} was leased again; run dx worktree list to see its holder"),
        ));
    }
    if !slot_path.exists() {
        return Ok(gone_slot(pool, slot, slot_path, record.branch));
    }
    if !record.held {
        return Ok(Released {
            already_free: true,
            branch: None,
            path: slot_path,
            removed: false,
            slot: Some(slot),
            warnings: Vec::new(),
        });
    }
    let Some(_quiet) = pool.try_quiet(slot)? else {
        return Err(busy_error(pool, slot));
    };
    let reclaimable = force
        || record.held_by(who)
        || matches!(
            hold_known(pool, host, &record, false, &Snapshot::new(host)),
            Hold::Reclaimable
        );
    stop_check(host)?;
    let mut warnings = Vec::new();
    if !reclaimable && who.bypass {
        warnings.push(Warning {
            code: "slot_leased",
            message: format!(
                "slot {slot} is leased to {}; released it anyway in bypass mode",
                record
                    .holder(holder_alive(host, &record))
                    .unwrap_or_else(|| "nobody".to_owned())
            ),
        });
    } else if !reclaimable {
        return Err(WorktreeError::usage(
            "slot_leased",
            &format!(
                "slot {slot} is leased to {}; only that holder can release it unless it is reclaimable, or pass --force",
                record
                    .holder(holder_alive(host, &record))
                    .unwrap_or_else(|| "nobody".to_owned())
            ),
        ));
    }
    if !force {
        ensure_pushed(pool, host, slot, &slot_path)?;
    }
    free_held(pool, host, &record)?;
    Ok(Released {
        already_free: false,
        branch: record.branch,
        path: slot_path,
        removed: false,
        slot: Some(slot),
        warnings,
    })
}

fn same_lease(record: &Record, lease: &Record) -> bool {
    record.held == lease.held
        && record.branch == lease.branch
        && record.session == lease.session
        && record.agent == lease.agent
        && record.leased_at == lease.leased_at
}

fn free_held(pool: &Pool, host: &dyn Host, record: &Record) -> Result<(), WorktreeError> {
    let slot_path = pool.slot_path(record.slot);
    let server_left = stop_server(host, &slot_path);
    stop_check(host)?;
    if !server_left {
        drop_slot_bases(host, &slot_path);
    }
    let _unused11 = git::run(&slot_path, &["switch", "--quiet", "--detach"])?;
    drop(git::run(
        &pool.main,
        &[
            OsStr::new("worktree"),
            OsStr::new("lock"),
            OsStr::new("--reason"),
            OsStr::new(FREE_LOCK_REASON),
            slot_path.as_os_str(),
        ],
    ));
    let mut freed = record.clone();
    freed.last_branch = record.branch.clone().or_else(|| record.last_branch.clone());
    freed.free();
    freed.last_used = host.now();
    pool.write(&freed)
}

fn external_checkout(pool: &Pool, path: &Path) -> Option<git::Checkout> {
    pool.checkouts().ok()?.into_iter().find(|checkout| {
        !same_path(&checkout.path, &pool.main)
            && pool.slot_of(&checkout.path).is_none()
            && same_path(&checkout.path, path)
    })
}

fn bases_of<'life_a>(bases: &'life_a [OutputBase], path: &Path) -> Vec<&'life_a OutputBase> {
    bases
        .iter()
        .filter(|base| same_path(&base.workspace, path))
        .collect()
}

fn drop_slot_bases(host: &dyn Host, path: &Path) {
    let servers = host.servers();
    let bases = scan_output_bases(&host.output_roots(&servers));
    let idle: Vec<&OutputBase> = bases_of(&bases, path)
        .into_iter()
        .filter(|base| !base_in_use(&servers, base))
        .collect();
    let _removed = drop_bases(host, &idle);
}

fn teardown(
    pool: &Pool,
    host: &dyn Host,
    path: &Path,
    owned: Vec<&OutputBase>,
    guard: &dyn Fn() -> Option<&'static str>,
) -> Result<Teardown, WorktreeError> {
    let held = || {
        if Snapshot::new(host).inside(path) != Some(false) {
            return Some(Teardown::InUse);
        }
        guard().map(Teardown::Kept)
    };
    stop_check(host)?;
    if let Some(found) = held() {
        return Ok(found);
    }
    let _unused12 = stop_server(host, path);
    stop_check(host)?;
    if let Some(found) = held() {
        return Ok(found);
    }
    let arg = path.as_os_str();
    drop(git::run(
        &pool.main,
        &[OsStr::new("worktree"), OsStr::new("unlock"), arg],
    ));
    drop(git::run(
        &pool.main,
        &[
            OsStr::new("worktree"),
            OsStr::new("remove"),
            OsStr::new("--force"),
            arg,
        ],
    ));
    let gone = host.remove_tree(path);
    drop(git::run(&pool.main, &["worktree", "prune"]));
    let stuck = owned
        .into_iter()
        .filter(|base| !host.remove_tree(&base.dir))
        .cloned()
        .collect();
    Ok(Teardown::Done { gone, stuck })
}

fn remove_external(
    pool: &Pool,
    host: &dyn Host,
    path: &Path,
    bases: &[OutputBase],
    guard: &dyn Fn() -> Option<&'static str>,
) -> Result<Option<&'static str>, WorktreeError> {
    Ok(
        match teardown(pool, host, path, bases_of(bases, path), guard)? {
            Teardown::InUse => Some(IN_USE),
            Teardown::Kept(reason) => Some(reason),
            Teardown::Done { gone, stuck } => (!gone || !stuck.is_empty()).then_some("busy"),
        },
    )
}

fn release_external(
    pool: &Pool,
    host: &dyn Host,
    path: &Path,
    force: bool,
) -> Result<Released, WorktreeError> {
    let checkout = external_checkout(pool, path).ok_or_else(|| {
        WorktreeError::usage(
            "not_a_slot",
            &format!(
                "{} is not a dx worktree slot or a worktree of this repository; pass a path from dx worktree list",
                path.display()
            ),
        )
    })?;
    let _lock = pool.lock()?;
    let bases = scan_output_bases(&host.output_roots(&host.servers()));
    let kept = Cell::new(None);
    let guard = || {
        if force {
            return None;
        }
        let found = keep(host, &pool.main, &checkout.path);
        kept.set(found);
        found.map(Keep::reason)
    };
    if let Some(reason) = remove_external(pool, host, &checkout.path, &bases, &guard)? {
        if let Some(found) = kept.get() {
            return Err(WorktreeError::refused(
                found.code(),
                &format!("worktree {} {}", checkout.path.display(), found.next_step()),
            ));
        }
        if reason == IN_USE {
            return Err(WorktreeError::refused(
                "busy",
                &format!(
                    "worktree {} may be in use by a running process; close what works in it and run release again",
                    checkout.path.display()
                ),
            ));
        }
        return Err(WorktreeError::refused(
            "busy",
            &format!(
                "worktree {} could not be fully removed and is still on disk; its servers and git registration may already be gone, so close what holds it and run release again",
                checkout.path.display()
            ),
        ));
    }
    Ok(Released {
        already_free: false,
        branch: checkout.branch,
        path: checkout.path,
        removed: true,
        slot: None,
        warnings: Vec::new(),
    })
}

fn external_plan_reason(
    pool: &Pool,
    host: &dyn Host,
    checkout: &git::Checkout,
    base: Option<&str>,
) -> Option<&'static str> {
    let path = &checkout.path;
    let merged = || base.is_some_and(|reference| git::is_ancestor(path, "HEAD", reference));
    external_hold(pool, host, checkout)
        .or_else(|| match checkout.branch.as_deref() {
            Some(branch) if !git::tracks_own_remote(&pool.main, branch) => Some("local"),
            Some(branch) if merged() || git::upstream_gone(&pool.main, branch) => None,
            None if merged() => None,
            Some(_) | None => Some("unmerged"),
        })
        .or_else(|| external_recent(host, path))
}

fn external_keep_reason(
    pool: &Pool,
    host: &dyn Host,
    checkout: &git::Checkout,
) -> Option<&'static str> {
    external_hold(pool, host, checkout).or_else(|| external_recent(host, &checkout.path))
}

fn external_hold(pool: &Pool, host: &dyn Host, checkout: &git::Checkout) -> Option<&'static str> {
    let path = &checkout.path;
    if checkout.locked {
        Some("locked")
    } else if server_in(&host.servers(), path) {
        Some("server")
    } else {
        keep(host, &pool.main, path).map(Keep::reason)
    }
}

fn external_recent(host: &dyn Host, path: &Path) -> Option<&'static str> {
    touched_within(host, path, EXTERNAL_GRACE_SECS).then_some("recent")
}

fn server_in(servers: &[Server], path: &Path) -> bool {
    servers.iter().any(|server| {
        server
            .workspace
            .as_deref()
            .is_some_and(|workspace| same_path(workspace, path))
    })
}

pub(crate) fn stop_server(host: &dyn Host, path: &Path) -> bool {
    if !host.servers_known() {
        return !host.bazel_shutdown(path);
    }
    if !server_in(&host.servers(), path) {
        return false;
    }
    let _unused13 = host.bazel_shutdown(path);
    server_in(&host.servers(), path)
}

#[inline]
fn prunable_slots(pool: &Pool, host: &dyn Host, records: &[Record], disk: bool) -> Vec<u32> {
    let now = host.now();
    let mut prunable: Vec<u32> = records
        .iter()
        .filter(|record| !record.held && now.saturating_sub(record.last_used) >= STALE_AFTER_SECS)
        .map(|record| record.slot)
        .collect();
    if disk {
        let surplus = surplus_slots(
            pool,
            host,
            records,
            &SurplusLimit {
                keep: 0,
                low_disk: false,
                total: records
                    .iter()
                    .filter(|record| !record.health.broken && !prunable.contains(&record.slot))
                    .count(),
            },
            &Snapshot::new(host),
        );
        for number in surplus {
            if !prunable.contains(&number) {
                prunable.push(number);
            }
        }
    }
    prunable
}

fn slot_rows(
    pool: &Pool,
    host: &dyn Host,
    records: Vec<Record>,
    prunable: &[u32],
    servers: &[Server],
    bases: &[OutputBase],
    disk: bool,
) -> Result<(Vec<Row>, u64), WorktreeError> {
    let mut rows = Vec::new();
    let mut slot_disk = 0u64;
    let procs = Snapshot::new(host);
    let busy_flags: Vec<bool> = records
        .iter()
        .map(|record| pool.busy(record.slot))
        .collect();
    let holds = holds_of(pool, host, &records, &busy_flags, &procs);
    for ((record, busy), held) in records.into_iter().zip(busy_flags).zip(holds) {
        let path = pool.slot_path(record.slot);
        stop_check(host)?;
        let state = match held {
            Hold::Free => State::Free,
            Hold::Reclaimable => State::Reclaimable,
            Hold::Alive | Hold::Waiting(_) => State::Held,
        };
        let disk_bytes = if disk {
            let mut bytes = measure(host, &path)?;
            for base in bases
                .iter()
                .filter(|base| same_path(&base.workspace, &path))
            {
                bytes = bytes.saturating_add(measure(host, &base.dir)?);
            }
            Some(bytes)
        } else {
            None
        };
        slot_disk = slot_disk.saturating_add(disk_bytes.unwrap_or(0));
        let branch = git::current_branch(&path).or_else(|| record.branch.clone());
        let server = server_in(servers, &path);
        let is_prunable = prunable.contains(&record.slot);
        rows.push(Row {
            branch,
            busy,
            disk_bytes,
            holder: record.holder(matches!(held, Hold::Alive)),
            path,
            prunable: is_prunable,
            reason: match held {
                Hold::Waiting(reason) => Some(reason),
                Hold::Free | Hold::Alive | Hold::Reclaimable => None,
            },
            server,
            slot: Some(record.slot),
            state,
        });
    }
    Ok((rows, slot_disk))
}

fn external_rows(
    pool: &Pool,
    host: &dyn Host,
    servers: &[Server],
    disk: bool,
) -> Result<Vec<Row>, WorktreeError> {
    let mut rows = Vec::new();
    for checkout in pool.checkouts()? {
        if same_path(&checkout.path, &pool.main) || pool.slot_of(&checkout.path).is_some() {
            continue;
        }
        let disk_bytes = if disk {
            Some(measure(host, &checkout.path)?)
        } else {
            None
        };
        let server = server_in(servers, &checkout.path);
        rows.push(Row {
            branch: checkout.branch.clone(),
            busy: false,
            disk_bytes,
            holder: None,
            path: checkout.path,
            prunable: false,
            reason: None,
            server,
            slot: None,
            state: State::External,
        });
    }
    Ok(rows)
}

#[inline]
pub fn list(pool: &Pool, host: &dyn Host, disk: bool) -> Result<Listing, WorktreeError> {
    let _unused14 = pool.forget_missing();
    let servers = host.servers();
    let bases = if disk {
        scan_output_bases(&host.output_roots(&servers))
    } else {
        Vec::new()
    };
    let records = pool.records();
    let prunable = prunable_slots(pool, host, &records, disk);
    let (mut rows, slot_disk) = slot_rows(pool, host, records, &prunable, &servers, &bases, disk)?;
    rows.extend(external_rows(pool, host, &servers, disk)?);
    let disk_cache_bytes = if disk {
        Some(disk_cache_bytes(host)?)
    } else {
        None
    };
    Ok(Listing {
        capacity: capacity(pool, host, servers),
        disk_bytes: disk.then_some(slot_disk),
        disk_cache_bytes,
        rows,
    })
}

#[inline]
pub fn capacity(pool: &Pool, host: &dyn Host, servers: Vec<Server>) -> Capacity {
    Capacity {
        cache_free_bytes: host.disk_space(&pool.base).map(|space| space.free),
        memory_available_bytes: host.memory_available(),
        memory_total_bytes: host.memory_total(),
        servers,
    }
}

#[inline]
pub fn disk_cache_bytes(host: &dyn Host) -> Result<u64, WorktreeError> {
    host.disk_cache()
        .filter(|dir| dir.is_dir())
        .map_or(Ok(0), |dir| measure(host, &dir))
}

fn stop_check(host: &dyn Host) -> Result<(), WorktreeError> {
    host.interrupted()
        .map_or(Ok(()), |signo| Err(WorktreeError::stopped(signo)))
}

fn measure(host: &dyn Host, path: &Path) -> Result<u64, WorktreeError> {
    stop_check(host)?;
    let bytes = host.disk_bytes(path);
    stop_check(host)?;
    Ok(bytes)
}

#[inline]
pub fn path_of(pool: &Pool, branch: &str) -> Result<PathBuf, WorktreeError> {
    let _unused15 = pool.forget_missing();
    if let Some(record) = pool
        .records()
        .iter()
        .find(|record| record.held && record.branch.as_deref() == Some(branch))
    {
        return Ok(pool.slot_path(record.slot));
    }
    for checkout in pool.checkouts()? {
        if checkout.branch.as_deref() == Some(branch) {
            return Ok(checkout.path);
        }
    }
    Err(WorktreeError::refused(
        "branch_not_held",
        &format!("no checkout holds branch {branch}; run dx worktree add {branch}"),
    ))
}

#[inline]
pub fn prune(
    pool: &Pool,
    host: &dyn Host,
    apply: bool,
    bases: bool,
    download_days: Option<u32>,
) -> Result<Pruned, WorktreeError> {
    let download_age = download_days.map_or(STALE_AFTER_SECS, |days| {
        u64::from(days).saturating_mul(DAY_SECS)
    });
    let trigger = if bases {
        Trigger::OnDemand
    } else {
        Trigger::LowDisk
    };
    if !apply {
        return Ok(Pruned {
            plan: plan_with_age(pool, host, trigger, download_age)?,
            ..Pruned::default()
        });
    }
    let lock = pool.lock()?;
    let mut plan = plan_with_age(pool, host, trigger, download_age)?;
    let Applied {
        kept,
        skipped_slots,
        skipped_bases,
        skipped_caches,
        used_downloads,
    } = prune_apply(pool, host, &plan, &lock)?;
    plan.caches
        .retain(|cache| !skipped_caches.iter().any(|item| item.path == cache.path));
    plan.externals
        .retain(|external| !kept.iter().any(|item| item.path == external.path));
    plan.slots
        .retain(|slot| !skipped_slots.iter().any(|item| item.slot == slot.slot));
    plan.releases
        .retain(|slot| !skipped_slots.iter().any(|item| item.slot == slot.slot));
    plan.bases
        .retain(|base| !skipped_bases.iter().any(|item| item.dir == base.dir));
    if !used_downloads.is_empty() {
        for downloads in &mut plan.downloads {
            downloads
                .entries
                .retain(|entry| !used_downloads.contains(&entry.dir));
            downloads.bytes = downloads.entries.iter().map(|entry| entry.bytes).sum();
        }
        plan.downloads
            .retain(|downloads| !downloads.entries.is_empty());
    }
    for slot in &mut plan.slots {
        for base in skipped_bases
            .iter()
            .filter(|base| same_path(&base.workspace, &slot.path))
        {
            slot.bytes = slot.bytes.saturating_sub(measure(host, &base.dir)?);
        }
    }
    Ok(Pruned {
        kept,
        plan,
        skipped_bases,
        skipped_caches,
        skipped_slots,
    })
}

fn free_slot_bases<'life_a>(
    pool: &Pool,
    host: &dyn Host,
    bases: &'life_a [OutputBase],
    scratch: &'life_a [(u32, OutputBase)],
    trigger: Trigger,
    skip: impl Fn(&Record) -> bool,
) -> Vec<(u32, Vec<&'life_a OutputBase>)> {
    let mut free: Vec<Record> = pool
        .records()
        .into_iter()
        .filter(|record| !record.held && !skip(record))
        .collect();
    free.sort_by_key(|record| (record.last_used, record.slot));
    free.into_iter()
        .filter_map(|record| {
            let owned: Vec<&OutputBase> = bases_of(bases, &pool.slot_path(record.slot))
                .into_iter()
                .chain(
                    scratch
                        .iter()
                        .filter(|(slot, _)| *slot == record.slot)
                        .map(|(_, base)| base),
                )
                .filter(|base| trigger == Trigger::OnDemand || disk_low(host, &base.dir))
                .collect();
            (!owned.is_empty()).then_some((record.slot, owned))
        })
        .collect()
}

fn plan_slots(
    pool: &Pool,
    host: &dyn Host,
    bases: &[OutputBase],
    now: u64,
) -> Result<Vec<PruneSlot>, WorktreeError> {
    let mut slots = Vec::new();
    for record in pool.records() {
        let idle = now.saturating_sub(record.last_used);
        if record.held || (!record.health.broken && idle < STALE_AFTER_SECS) {
            continue;
        }
        slots.push(prune_slot(pool, host, bases, record.slot, idle)?);
    }
    Ok(slots)
}

fn prune_slot(
    pool: &Pool,
    host: &dyn Host,
    bases: &[OutputBase],
    slot: u32,
    idle: u64,
) -> Result<PruneSlot, WorktreeError> {
    let path = pool.slot_path(slot);
    let mut bytes = measure(host, &path)?;
    for base in bases_of(bases, &path) {
        bytes = bytes.saturating_add(measure(host, &base.dir)?);
    }
    Ok(PruneSlot {
        bytes,
        idle_days: idle.div_euclid(86_400),
        path,
        slot,
    })
}

fn last_activity(
    host: &dyn Host,
    servers: &[Server],
    bases: &[OutputBase],
    record: &Record,
    path: &Path,
) -> u64 {
    servers
        .iter()
        .filter(|server| {
            server
                .workspace
                .as_deref()
                .is_some_and(|workspace| same_path(workspace, path))
        })
        .filter_map(|server| host.server_last_used(server))
        .chain(
            bases_of(bases, path)
                .into_iter()
                .filter_map(|base| host.base_last_used(&base.dir)),
        )
        .chain([
            record.last_used,
            record.leased_at,
            record.stopped_at.unwrap_or(0),
        ])
        .max()
        .unwrap_or(0)
}

fn release_idle_secs(host: &dyn Host, record: &Record) -> u64 {
    if holder_running(host, record) {
        RELEASE_LIVE_IDLE_SECS
    } else {
        RELEASE_IDLE_SECS
    }
}

fn idle_releasable(
    pool: &Pool,
    host: &dyn Host,
    servers: &[Server],
    bases: &[OutputBase],
    record: &Record,
    procs: &Snapshot<'_>,
) -> bool {
    let path = pool.slot_path(record.slot);
    let idle = host
        .now()
        .saturating_sub(last_activity(host, servers, bases, record, &path));
    record.held
        && idle >= release_idle_secs(host, record)
        && procs.inside(&path) == Some(false)
        && keep(host, &pool.main, &path).is_none()
}

fn plan_releases(
    pool: &Pool,
    host: &dyn Host,
    servers: &[Server],
    bases: &[OutputBase],
) -> Result<Vec<PruneRelease>, WorktreeError> {
    let mut releases = Vec::new();
    let procs = Snapshot::new(host);
    for record in pool.records() {
        if !record.held
            || pool.busy(record.slot)
            || !idle_releasable(pool, host, servers, bases, &record, &procs)
        {
            continue;
        }
        let path = pool.slot_path(record.slot);
        let mut bytes = 0;
        for base in bases_of(bases, &path) {
            bytes = measure(host, &base.dir)?.saturating_add(bytes);
        }
        releases.push(PruneRelease {
            bytes,
            idle_hours: release_idle_secs(host, &record).div_euclid(3600),
            path,
            slot: record.slot,
            record,
        });
    }
    Ok(releases)
}

fn plan_externals(
    pool: &Pool,
    host: &dyn Host,
    bases: &[OutputBase],
    default: Option<&str>,
) -> Result<(Vec<PruneExternal>, Vec<PruneKept>), WorktreeError> {
    let mut externals = Vec::new();
    let mut kept = Vec::new();
    for checkout in pool.checkouts().unwrap_or_default() {
        if same_path(&checkout.path, &pool.main) || pool.slot_of(&checkout.path).is_some() {
            continue;
        }
        if let Some(reason) = external_plan_reason(pool, host, &checkout, default) {
            kept.push(PruneKept {
                branch: checkout.branch,
                path: checkout.path,
                reason,
            });
            continue;
        }
        let mut bytes = measure(host, &checkout.path)?;
        for base in bases
            .iter()
            .filter(|base| same_path(&base.workspace, &checkout.path))
        {
            bytes = bytes.saturating_add(measure(host, &base.dir)?);
        }
        externals.push(PruneExternal {
            branch: checkout.branch,
            bytes,
            path: checkout.path,
        });
    }
    Ok((externals, kept))
}

fn plan_orphans(
    host: &dyn Host,
    servers: &[Server],
    bases: &[OutputBase],
) -> Result<(Vec<PruneBase>, Vec<PruneKeptBase>), WorktreeError> {
    let mut orphans = Vec::new();
    let mut kept = Vec::new();
    for base in bases {
        if base.workspace.exists() {
            continue;
        }
        if base_in_use(servers, base) {
            kept.push(PruneKeptBase {
                dir: base.dir.clone(),
                owner: BaseOwner::Orphan,
                reason: "server",
                workspace: base.workspace.clone(),
            });
            continue;
        }
        orphans.push(PruneBase {
            bytes: measure(host, &base.dir)?,
            dir: base.dir.clone(),
            owner: BaseOwner::Orphan,
            workspace: base.workspace.clone(),
        });
    }
    Ok((orphans, kept))
}

fn plan_installs(
    host: &dyn Host,
    servers: &[Server],
    roots: &[PathBuf],
) -> Result<Vec<PruneBase>, WorktreeError> {
    let mut installs = Vec::new();
    for dir in unused_install_bases(servers, roots) {
        installs.push(PruneBase {
            bytes: measure(host, &dir)?,
            workspace: dir.clone(),
            dir,
            owner: BaseOwner::Install,
        });
    }
    Ok(installs)
}

fn plan_bazel(pool: &Pool, host: &dyn Host) -> Result<Vec<PruneBase>, WorktreeError> {
    let mut rows = Vec::new();
    for binary in unpinned_bazel(pool, host) {
        rows.push(PruneBase {
            bytes: measure(host, &binary.dir)?,
            workspace: binary.metadata.first().cloned().unwrap_or_default(),
            dir: binary.dir,
            owner: BaseOwner::Bazel,
        });
    }
    Ok(rows)
}

fn unpinned_bazel(pool: &Pool, host: &dyn Host) -> Vec<Binary> {
    let Some(tool) = host.bazelisk() else {
        return Vec::new();
    };
    bazel_pins(pool, tool.pinned.as_deref())
        .map(|pins| bazelisk::unpinned(&tool.home, &pins, host.now()))
        .unwrap_or_default()
}

fn bazel_pins(pool: &Pool, pinned: Option<&str>) -> Option<Vec<Pin>> {
    let mut pins = Vec::new();
    if let Some(value) = pinned {
        pins.push(bazelisk::pin(value)?);
    }
    for each in pool.pools() {
        for checkout in each.checkouts().ok()? {
            if !checkout.bare && checkout.path.is_dir() {
                pins.push(bazelisk::checkout_pin(&checkout.path)?);
            }
        }
    }
    (!pins.is_empty()).then_some(pins)
}

fn drop_binary(host: &dyn Host, binary: &Binary) -> bool {
    for file in &binary.metadata {
        if fs::remove_file(file).is_err() && file.exists() {
            return false;
        }
    }
    host.remove_tree(&binary.dir)
}

fn plan_sources(
    pool: &Pool,
    host: &dyn Host,
    servers: &[Server],
    bases: &[OutputBase],
    trigger: Trigger,
) -> Result<(Vec<PruneBase>, Vec<PruneKeptBase>), WorktreeError> {
    let mut rows = Vec::new();
    let mut kept = Vec::new();
    for (dir, checkout) in source_builds(pool) {
        let live = checkout.is_absolute() && checkout.join(".git").is_dir();
        if live && trigger == Trigger::LowDisk {
            continue;
        }
        let src = dir.join("src");
        let owned: Vec<&OutputBase> = bases
            .iter()
            .filter(|base| same_path(&base.workspace, &src))
            .collect();
        if owned.iter().any(|base| base_in_use(servers, base)) {
            kept.extend(owned.iter().map(|base| PruneKeptBase {
                dir: base.dir.clone(),
                owner: BaseOwner::Source,
                reason: "server",
                workspace: checkout.clone(),
            }));
            continue;
        }
        for base in owned {
            rows.push(PruneBase {
                bytes: measure(host, &base.dir)?,
                dir: base.dir.clone(),
                owner: BaseOwner::Source,
                workspace: checkout.clone(),
            });
        }
        if !live {
            rows.push(PruneBase {
                bytes: measure(host, &dir)?,
                dir,
                owner: BaseOwner::Source,
                workspace: checkout,
            });
        }
    }
    Ok((rows, kept))
}

fn source_builds(pool: &Pool) -> Vec<(PathBuf, PathBuf)> {
    let Some(root) = pool.base.parent().and_then(Path::parent) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(root.join(SOURCE_DIR)) else {
        return Vec::new();
    };
    let mut builds: Vec<(PathBuf, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|dir| dir.is_dir() && !source_build_running(dir))
        .map(|dir| {
            let checkout = fs::read_to_string(dir.join(SOURCE_CHECKOUT_FILE))
                .map(PathBuf::from)
                .unwrap_or_default();
            (dir, checkout)
        })
        .collect();
    builds.sort();
    builds
}

fn source_build_running(dir: &Path) -> bool {
    File::open(dir.join(SOURCE_LOCK_FILE))
        .is_ok_and(|lock| matches!(lock.try_lock(), Err(fs::TryLockError::WouldBlock)))
}

fn plan_listed(
    pool: &Pool,
    host: &dyn Host,
    bases: &[OutputBase],
    trigger: Trigger,
    slots: &[PruneSlot],
) -> Result<Vec<PruneBase>, WorktreeError> {
    let mut listed_bases = Vec::new();
    for (slot, owned) in free_slot_bases(pool, host, bases, &[], trigger, |record| {
        slots.iter().any(|planned| planned.slot == record.slot)
    }) {
        for base in owned {
            listed_bases.push(PruneBase {
                bytes: measure(host, &base.dir)?,
                dir: base.dir.clone(),
                owner: BaseOwner::Slot(slot),
                workspace: base.workspace.clone(),
            });
        }
    }
    Ok(listed_bases)
}

fn plan_caches(
    pool: &Pool,
    host: &dyn Host,
    trigger: Trigger,
    slots: &[PruneSlot],
) -> Result<Vec<PruneCache>, WorktreeError> {
    let mut caches = Vec::new();
    let mut free: Vec<Record> = pool
        .records()
        .into_iter()
        .filter(|record| !record.held && !slots.iter().any(|slot| slot.slot == record.slot))
        .collect();
    free.sort_by_key(|record| (record.last_used, record.slot));
    for record in free {
        for path in cache::slot_caches(&pool.slot_path(record.slot)) {
            if trigger == Trigger::LowDisk && !disk_low(host, &path) {
                continue;
            }
            caches.push(PruneCache {
                bytes: measure(host, &path)?,
                path,
                slot: record.slot,
            });
        }
    }
    Ok(caches)
}

#[cfg(test)]
pub(crate) fn prune_plan(
    pool: &Pool,
    host: &dyn Host,
    trigger: Trigger,
) -> Result<PrunePlan, WorktreeError> {
    plan_with_age(pool, host, trigger, STALE_AFTER_SECS)
}

fn plan_with_age(
    pool: &Pool,
    host: &dyn Host,
    trigger: Trigger,
    download_age: u64,
) -> Result<PrunePlan, WorktreeError> {
    let _unused16 = pool.forget_missing();
    let now = host.now();
    let servers = host.servers();
    let roots = host.output_roots(&servers);
    let bases = scan_output_bases(&roots);
    let slots = plan_slots(pool, host, &bases, now)?;
    let releases = plan_releases(pool, host, &servers, &bases)?;
    let default = git::default_base(&pool.main).ok();
    let (externals, kept_externals) = plan_externals(pool, host, &bases, default.as_deref())?;
    let (mut base_rows, mut kept_bases) = plan_orphans(host, &servers, &bases)?;
    base_rows.extend(plan_installs(host, &servers, &roots)?);
    let (sources, kept_sources) = plan_sources(pool, host, &servers, &bases, trigger)?;
    base_rows.extend(sources);
    kept_bases.extend(kept_sources);
    let downloads = stale_downloads(host, &roots, now, download_age)?;
    base_rows.extend(plan_listed(pool, host, &bases, trigger, &slots)?);
    let configs = plan_configs(pool, host, &bases, &base_rows, &slots, &releases)?;
    base_rows.extend(configs);
    base_rows.extend(plan_bazel(pool, host)?);
    let caches = plan_caches(pool, host, trigger, &slots)?;
    Ok(PrunePlan {
        bases: base_rows,
        caches,
        downloads,
        externals,
        kept_bases,
        kept_externals,
        releases,
        slots,
    })
}

fn plan_configs(
    pool: &Pool,
    host: &dyn Host,
    bases: &[OutputBase],
    listed: &[PruneBase],
    slots: &[PruneSlot],
    releases: &[PruneRelease],
) -> Result<Vec<PruneBase>, WorktreeError> {
    let Some(servers) = host.servers_checked() else {
        return Ok(Vec::new());
    };
    let now = host.now();
    let mut rows = Vec::new();
    for record in pool.records() {
        let gone = slots.iter().any(|slot| slot.slot == record.slot)
            || releases.iter().any(|slot| slot.slot == record.slot);
        let path = pool.slot_path(record.slot);
        if gone || server_in(&servers, &path) {
            continue;
        }
        for base in bases_of(bases, &path) {
            if base_in_use(&servers, base) || listed.iter().any(|row| row.dir == base.dir) {
                continue;
            }
            for dir in stale_configs(base, now) {
                rows.push(PruneBase {
                    bytes: measure(host, &dir)?,
                    dir,
                    owner: BaseOwner::Config(record.slot),
                    workspace: base.workspace.clone(),
                });
            }
        }
    }
    Ok(rows)
}

/// Deletes the stale config dir `dir` of `base` in `slot` and returns why it stays, if it does.
fn drop_config(
    pool: &Pool,
    host: &dyn Host,
    slot: u32,
    base: &OutputBase,
    dir: &Path,
) -> Option<&'static str> {
    pool.while_quiet(slot, || {
        let path = pool.slot_path(slot);
        if host
            .servers_checked()
            .is_none_or(|servers| server_in(&servers, &path) || base_in_use(&servers, base))
        {
            Some("server")
        } else if !still_stale(base, dir, host.now()) {
            Some("recent")
        } else {
            (!host.remove_tree(dir)).then_some("busy")
        }
    })
    .unwrap_or(Some("busy"))
}

fn unused_install_bases(servers: &[Server], roots: &[PathBuf]) -> Vec<PathBuf> {
    if servers.iter().any(|server| server.install_base.is_none()) {
        return Vec::new();
    }
    scan_install_bases(roots)
        .into_iter()
        .filter(|dir| {
            !servers.iter().any(|server| {
                server
                    .install_base
                    .as_deref()
                    .is_some_and(|used| same_path(used, dir))
            })
        })
        .collect()
}

fn base_in_use(servers: &[Server], base: &OutputBase) -> bool {
    servers.iter().any(|server| {
        server
            .output_base
            .as_deref()
            .is_some_and(|dir| same_path(dir, &base.dir))
    })
}

fn apply_releases(
    pool: &Pool,
    host: &dyn Host,
    plan: &PrunePlan,
) -> Result<Vec<PruneSkippedSlot>, WorktreeError> {
    let mut skipped = Vec::new();
    for planned in &plan.releases {
        stop_check(host)?;
        if let Some(reason) = release_idle(pool, host, planned).unwrap_or(Some("release failed")) {
            skipped.push(PruneSkippedSlot {
                path: planned.path.clone(),
                reason,
                slot: planned.slot,
            });
        }
    }
    Ok(skipped)
}

fn release_idle(
    pool: &Pool,
    host: &dyn Host,
    planned: &PruneRelease,
) -> Result<Option<&'static str>, WorktreeError> {
    let Some(_quiet) = pool.try_quiet(planned.slot)? else {
        return Ok(Some("busy"));
    };
    let Some(record) = pool
        .record(planned.slot)
        .filter(|record| same_lease(record, &planned.record))
    else {
        return Ok(Some("leased again"));
    };
    let servers = host.servers();
    let bases = scan_output_bases(&host.output_roots(&servers));
    if !idle_releasable(pool, host, &servers, &bases, &record, &Snapshot::new(host)) {
        return Ok(Some(IN_USE));
    }
    free_held(pool, host, &record)?;
    Ok(None)
}

fn apply_slots(
    pool: &Pool,
    host: &dyn Host,
    plan: &PrunePlan,
    bases: &[OutputBase],
    skipped: &mut Vec<PruneKeptBase>,
) -> Result<Vec<PruneSkippedSlot>, WorktreeError> {
    let mut skipped_slots = Vec::new();
    for slot in &plan.slots {
        stop_check(host)?;
        let Some(record) = pool.record(slot.slot) else {
            continue;
        };
        let left = if record.held {
            Leftover {
                bases: Vec::new(),
                slot: Some("held"),
            }
        } else {
            delete_slot(pool, host, slot.slot, bases)?
        };
        if let Some(reason) = left.slot {
            skipped_slots.push(PruneSkippedSlot {
                path: slot.path.clone(),
                reason,
                slot: slot.slot,
            });
        }
        skipped.extend(left.bases.into_iter().map(|base| PruneKeptBase {
            dir: base.dir,
            owner: BaseOwner::Orphan,
            reason: "busy",
            workspace: base.workspace,
        }));
    }
    Ok(skipped_slots)
}

fn apply_externals(
    pool: &Pool,
    host: &dyn Host,
    plan: &PrunePlan,
    bases: &[OutputBase],
) -> Result<Vec<PruneKept>, WorktreeError> {
    let mut kept = Vec::new();
    for external in &plan.externals {
        let Some(checkout) = external_checkout(pool, &external.path) else {
            continue;
        };
        stop_check(host)?;
        let guard = || external_keep_reason(pool, host, &checkout);
        if let Some(reason) = remove_external(pool, host, &external.path, bases, &guard)? {
            kept.push(PruneKept {
                branch: checkout.branch,
                path: checkout.path,
                reason,
            });
        }
    }
    Ok(kept)
}

fn apply_bases(
    pool: &Pool,
    host: &dyn Host,
    plan: &PrunePlan,
    skipped: &mut Vec<PruneKeptBase>,
) -> Result<(), WorktreeError> {
    let binaries = if plan.bases.iter().any(|base| base.owner == BaseOwner::Bazel) {
        unpinned_bazel(pool, host)
    } else {
        Vec::new()
    };
    for base in &plan.bases {
        stop_check(host)?;
        let skip = |reason| PruneKeptBase {
            dir: base.dir.clone(),
            owner: base.owner,
            reason,
            workspace: base.workspace.clone(),
        };
        if let BaseOwner::Config(slot) = base.owner {
            let reason = base_of(&base.dir, &base.workspace).map_or(Some("busy"), |owner| {
                drop_config(pool, host, slot, &owner, &base.dir)
            });
            skipped.extend(reason.map(skip));
            continue;
        }
        if let Some(slot) = base.owner.slot() {
            let reason = if leased_or_gone(pool, slot) {
                Some("held")
            } else {
                pool.while_quiet(slot, || {
                    if leased_or_gone(pool, slot) {
                        Some("held")
                    } else if stop_server(host, &pool.slot_path(slot)) {
                        Some("server")
                    } else {
                        (!host.remove_tree(&base.dir)).then_some("busy")
                    }
                })
                .unwrap_or_else(|| Some(gate_busy_reason(pool, slot)))
            };
            skipped.extend(reason.map(skip));
            continue;
        }
        if base.owner == BaseOwner::Bazel {
            match binaries.iter().find(|binary| binary.dir == base.dir) {
                None => skipped.push(skip("pinned")),
                Some(binary) if !drop_binary(host, binary) => skipped.push(skip("busy")),
                Some(_) => {}
            }
            continue;
        }
        if base.owner == BaseOwner::Install
            && !unused_install_bases(&host.servers(), &host.output_roots(&host.servers()))
                .contains(&base.dir)
        {
            skipped.push(skip("server"));
            continue;
        }
        if !host.remove_tree(&base.dir) {
            skipped.push(skip("busy"));
        }
    }
    Ok(())
}

fn leased_or_gone(pool: &Pool, slot: u32) -> bool {
    pool.record(slot).is_none_or(|record| record.held)
}

fn gate_busy_reason(pool: &Pool, slot: u32) -> &'static str {
    if leased_or_gone(pool, slot) {
        "held"
    } else {
        "busy"
    }
}

fn apply_caches(
    pool: &Pool,
    host: &dyn Host,
    plan: &PrunePlan,
) -> Result<Vec<PruneSkippedCache>, WorktreeError> {
    let mut skipped_caches = Vec::new();
    for cache in &plan.caches {
        stop_check(host)?;
        let outcome = if leased_or_gone(pool, cache.slot) {
            Some("held")
        } else {
            pool.while_quiet(cache.slot, || {
                if leased_or_gone(pool, cache.slot) {
                    Some("held")
                } else {
                    (!host.remove_tree(&cache.path)).then_some("busy")
                }
            })
            .unwrap_or_else(|| Some(gate_busy_reason(pool, cache.slot)))
        };
        if let Some(reason) = outcome {
            skipped_caches.push(PruneSkippedCache {
                path: cache.path.clone(),
                reason,
                slot: cache.slot,
            });
        }
    }
    Ok(skipped_caches)
}

fn apply_downloads(host: &dyn Host, plan: &PrunePlan) -> Result<Vec<PathBuf>, WorktreeError> {
    let mut used_downloads = Vec::new();
    for entry in plan
        .downloads
        .iter()
        .flat_map(|downloads| &downloads.entries)
    {
        stop_check(host)?;
        if !drop_download(host, entry) {
            used_downloads.push(entry.dir.clone());
        }
    }
    Ok(used_downloads)
}

pub(crate) fn prune_apply(
    pool: &Pool,
    host: &dyn Host,
    plan: &PrunePlan,
    _lock: &ExclusiveLease,
) -> Result<Applied, WorktreeError> {
    let mut skipped_slots = apply_releases(pool, host, plan)?;
    let bases = scan_output_bases(&host.output_roots(&host.servers()));
    let mut skipped = Vec::new();
    skipped_slots.extend(apply_slots(pool, host, plan, &bases, &mut skipped)?);
    let kept = apply_externals(pool, host, plan, &bases)?;
    apply_bases(pool, host, plan, &mut skipped)?;
    let skipped_caches = apply_caches(pool, host, plan)?;
    let used_downloads = apply_downloads(host, plan)?;
    Ok(Applied {
        kept,
        skipped_bases: skipped,
        skipped_caches,
        skipped_slots,
        used_downloads,
    })
}

fn stale_downloads(
    host: &dyn Host,
    roots: &[PathBuf],
    now: u64,
    age: u64,
) -> Result<Vec<PruneDownloads>, WorktreeError> {
    stop_check(host)?;
    let found = scan_downloads(roots, &|| host.interrupted());
    stop_check(host)?;
    let mut groups: Vec<PruneDownloads> = Vec::new();
    for entry in found
        .into_iter()
        .filter(|entry| now.saturating_sub(entry.used) >= age)
    {
        match groups.iter_mut().find(|group| group.cache == entry.cache) {
            Some(group) => {
                group.bytes = group.bytes.saturating_add(entry.bytes);
                group.entries.push(entry);
            }
            None => groups.push(PruneDownloads {
                bytes: entry.bytes,
                cache: entry.cache.clone(),
                entries: vec![entry],
            }),
        }
    }
    Ok(groups)
}

fn drop_download(host: &dyn Host, entry: &Download) -> bool {
    let Some(used) = download_used(&entry.dir) else {
        return false;
    };
    if used != entry.used {
        return false;
    }
    host.remove_tree(&entry.dir)
}

fn is_low(space: DiskSpace) -> bool {
    super::disk::is_low(space.free, space.total)
}

pub(crate) fn disk_low(host: &dyn Host, path: &Path) -> bool {
    host.disk_space(path).is_some_and(is_low)
}

pub(crate) fn low_disk(host: &dyn Host, base: &Path) -> Option<(PathBuf, DiskSpace)> {
    low_disk_reading(host, base).1
}

fn low_disk_reading(
    host: &dyn Host,
    base: &Path,
) -> (Option<DiskSpace>, Option<(PathBuf, DiskSpace)>) {
    let Some(space) = host.disk_space(base) else {
        return (None, None);
    };
    if is_low(space) {
        return (Some(space), Some((base.to_path_buf(), space)));
    }
    let lowest = |roots: Vec<PathBuf>| {
        roots
            .into_iter()
            .filter(|root| root.is_dir())
            .filter_map(|root| {
                host.disk_space(&root)
                    .filter(|reading| is_low(*reading))
                    .map(|reading| (root, reading))
            })
            .min_by_key(|found| found.1.free)
    };
    if lowest(host.config_output_roots()).is_none() {
        return (Some(space), None);
    }
    (Some(space), lowest(host.output_roots(&host.servers())))
}

fn drop_bases(host: &dyn Host, owned: &[&OutputBase]) -> bool {
    let mut gone = true;
    for base in owned {
        gone &= host.remove_tree(&base.dir);
    }
    gone
}

pub(crate) fn reclaim(pool: &Pool, host: &dyn Host, keep: Option<u32>) -> Option<Reclaim> {
    match reclaim_if_low(pool, host, keep) {
        Ok(reclaimed) => reclaimed,
        Err(error) => Some(Reclaim {
            removed: false,
            skipped: false,
            warning: reclaim_failed(&error),
        }),
    }
}

pub(crate) fn reclaim_failed(error: &WorktreeError) -> Warning {
    Warning {
        code: "disk_low",
        message: format!("low disk, cannot reclaim output bases: {error}"),
    }
}

pub(crate) fn reclaim_if_low(
    pool: &Pool,
    host: &dyn Host,
    keep: Option<u32>,
) -> Result<Option<Reclaim>, WorktreeError> {
    let Some(low) = low_disk(host, &pool.base) else {
        return Ok(None);
    };
    let lock = pool.lock()?;
    let _unused17 = pool.forget_missing();
    Ok(Some(reclaim_locked(pool, host, keep, low, &lock)))
}

fn reclaim_locked(
    pool: &Pool,
    host: &dyn Host,
    keep: Option<u32>,
    low: (PathBuf, DiskSpace),
    _lock: &ExclusiveLease,
) -> Reclaim {
    reclaim_host_wide(Some((pool, keep)), host, low)
}

pub(crate) fn reclaim_unpooled(host: &dyn Host, low: (PathBuf, DiskSpace)) -> Reclaim {
    reclaim_host_wide(None, host, low)
}

fn reclaim_host_wide(
    slots_of: Option<(&Pool, Option<u32>)>,
    host: &dyn Host,
    (disk, before): (PathBuf, DiskSpace),
) -> Reclaim {
    let servers = host.servers();
    let roots = host.output_roots(&servers);
    let mut bases = scan_output_bases(&roots);
    let checked = host.servers_checked();
    let pool_of = slots_of.map(|(pool, _)| pool);
    let scratch = match (pool_of, checked.as_deref()) {
        (Some(pool), Some(listed)) => scratch_bases(pool, listed, &bases),
        _ => Vec::new(),
    };
    if let Some(listed) = checked.as_deref() {
        let hidden = hidden_bases(pool_of, listed, &roots, &bases, &scratch);
        bases.extend(hidden);
    }
    let now = host.now();
    let mut orphans = 0usize;
    let mut stale_scratch = 0usize;
    let mut slots: Vec<u32> = Vec::new();
    let mut kept: Vec<u32> = Vec::new();
    for base in bases
        .iter()
        .filter(|base| !base.workspace.exists() && !base_in_use(&servers, base))
    {
        if !disk_low(host, &base.dir) {
            continue;
        }
        if drop_bases(host, &[base]) {
            orphans = orphans.saturating_add(1);
        }
    }
    let mut installs = 0usize;
    for dir in unused_install_bases(&servers, &roots) {
        if disk_low(host, &dir) && host.remove_tree(&dir) {
            installs = installs.saturating_add(1);
        }
    }
    for (_, base) in &scratch {
        if !base_stale(host, base, now) || !disk_low(host, &base.dir) {
            continue;
        }
        if drop_scratch(host, &[base], &scratch) {
            stale_scratch = stale_scratch.saturating_add(1);
        }
    }
    let mut stale: Vec<Download> = scan_downloads(&roots, &|| host.interrupted())
        .into_iter()
        .filter(|entry| now.saturating_sub(entry.used) >= STALE_AFTER_SECS)
        .collect();
    stale.sort_by(|left, right| (left.used, &left.dir).cmp(&(right.used, &right.dir)));
    let mut downloads = 0usize;
    for entry in &stale {
        if host.interrupted().is_some() || !disk_low(host, &entry.cache) {
            continue;
        }
        if drop_download(host, entry) {
            downloads = downloads.saturating_add(1);
        }
    }
    let mut configs = 0usize;
    if let Some((pool, keep)) = slots_of {
        for record in pool.records() {
            if Some(record.slot) == keep {
                continue;
            }
            for base in bases_of(&bases, &pool.slot_path(record.slot)) {
                for dir in stale_configs(base, now) {
                    if host.interrupted().is_none()
                        && disk_low(host, &dir)
                        && drop_config(pool, host, record.slot, base, &dir).is_none()
                    {
                        configs = configs.saturating_add(1);
                    }
                }
            }
        }
    }
    let mut versions = 0usize;
    for binary in pool_of
        .map(|pool| unpinned_bazel(pool, host))
        .unwrap_or_default()
    {
        if host.interrupted().is_none() && disk_low(host, &binary.dir) && drop_binary(host, &binary)
        {
            versions = versions.saturating_add(1);
        }
    }
    if let Some((pool, keep)) = slots_of {
        let left: Vec<(u32, OutputBase)> = scratch
            .iter()
            .filter(|(_, base)| base.dir.exists())
            .cloned()
            .collect();
        let picked = free_slot_bases(pool, host, &bases, &left, Trigger::LowDisk, |record| {
            Some(record.slot) == keep
        });
        for (slot, owned) in picked {
            let dropped = pool.while_quiet(slot, || {
                if pool.record(slot).is_none_or(|record| record.held) {
                    None
                } else if stop_server(host, &pool.slot_path(slot)) {
                    Some(false)
                } else {
                    drop_scratch(host, &owned, &left).then_some(true)
                }
            });
            match dropped.flatten() {
                Some(true) => slots.push(slot),
                Some(false) => kept.push(slot),
                None => {}
            }
        }
    }
    let after = host.disk_space(&disk).unwrap_or(before);
    let mut message = format!("low disk at {}: {} free", disk.display(), size(before.free));
    let mut removed = Vec::new();
    if orphans > 0 {
        removed.push(format!("{orphans} orphaned output base(s)"));
    }
    if stale_scratch > 0 {
        removed.push(format!(
            "{stale_scratch} stale output base(s) inside a slot"
        ));
    }
    if installs > 0 {
        removed.push(format!("{installs} unused install base(s)"));
    }
    if configs > 0 {
        removed.push(format!("{configs} stale config dir(s) inside a slot"));
    }
    if downloads > 0 {
        removed.push(format!("{downloads} repository cache download(s)"));
    }
    if versions > 0 {
        removed.push(format!("{versions} Bazel version(s) no checkout names"));
    }
    if !slots.is_empty() {
        let numbers: Vec<String> = slots.iter().map(u32::to_string).collect();
        removed.push(format!(
            "the output bases of free slot(s) {}",
            numbers.join(", ")
        ));
    }
    let reclaimed = !removed.is_empty();
    if reclaimed {
        message = format!(
            "{message}; removed {}; {} free now",
            removed.join(" and "),
            size(after.free)
        );
    } else {
        message.push_str("; nothing to reclaim");
    }
    if !kept.is_empty() {
        let numbers: Vec<String> = kept.iter().map(u32::to_string).collect();
        message = format!(
            "{message}; kept the output bases of free slot(s) {} (server would not stop)",
            numbers.join(", ")
        );
    }
    if is_low(after) {
        message.push_str("; run dx worktree prune --apply");
    }
    Reclaim {
        removed: reclaimed,
        skipped: !kept.is_empty(),
        warning: Warning {
            code: "disk_low",
            message,
        },
    }
}

fn scratch_bases(
    pool: &Pool,
    servers: &[Server],
    scanned: &[OutputBase],
) -> Vec<(u32, OutputBase)> {
    let known: HashSet<String> = scanned.iter().map(|base| path_key(&base.dir)).collect();
    pool.records()
        .into_iter()
        .flat_map(|record| {
            find_output_bases(&[pool.slot_path(record.slot)], BASE_DEPTH)
                .into_iter()
                .filter(|base| !base_in_use(servers, base) && !known.contains(&path_key(&base.dir)))
                .map(move |base| (record.slot, base))
        })
        .collect()
}

fn hidden_bases(
    pool: Option<&Pool>,
    servers: &[Server],
    roots: &[PathBuf],
    scanned: &[OutputBase],
    scratch: &[(u32, OutputBase)],
) -> Vec<OutputBase> {
    let slots: Vec<PathBuf> = pool.map_or_else(Vec::new, |pool| {
        pool.records()
            .iter()
            .map(|record| pool.slot_path(record.slot))
            .collect()
    });
    let mut known: HashSet<String> = scanned
        .iter()
        .chain(scratch.iter().map(|(_, base)| base))
        .map(|base| path_key(&base.dir))
        .collect();
    find_output_bases(roots, BASE_DEPTH)
        .into_iter()
        .chain(linked_output_bases(&slots))
        .filter(|base| !base_in_use(servers, base) && known.insert(path_key(&base.dir)))
        .collect()
}

fn base_stale(host: &dyn Host, base: &OutputBase, now: u64) -> bool {
    host.base_last_used(&base.dir)
        .is_some_and(|used| now.saturating_sub(used) >= STALE_AFTER_SECS)
}

fn drop_scratch(host: &dyn Host, owned: &[&OutputBase], scratch: &[(u32, OutputBase)]) -> bool {
    let mut gone = true;
    for base in owned {
        let in_scratch = scratch.iter().any(|(_, known)| known == *base);
        if in_scratch
            && host
                .servers_checked()
                .is_none_or(|servers| base_in_use(&servers, base))
        {
            gone = false;
            continue;
        }
        gone &= host.remove_tree(&base.dir);
    }
    gone
}

#[must_use]
#[inline]
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let shift_of = |index: usize| u32::try_from(index).unwrap_or(0).saturating_mul(10);
    let unit = UNITS
        .iter()
        .enumerate()
        .skip(1)
        .take_while(|&(index, _)| bytes.checked_shr(shift_of(index)).unwrap_or(0) > 0)
        .count();
    if unit == 0 {
        return format!("{bytes} B");
    }
    let unit_size = 1u128.checked_shl(shift_of(unit)).unwrap_or(1);
    let scaled = u128::from(bytes).saturating_mul(10);
    let whole = scaled.div_euclid(unit_size);
    let twice = scaled.rem_euclid(unit_size).saturating_mul(2);
    let round_up = twice > unit_size || (twice == unit_size && whole.rem_euclid(2) == 1);
    let tenths = whole.saturating_add(u128::from(round_up));
    format!(
        "{}.{} {}",
        tenths.div_euclid(10),
        tenths.rem_euclid(10),
        UNITS.get(unit).copied().unwrap_or_default()
    )
}

fn delete_slot(
    pool: &Pool,
    host: &dyn Host,
    slot: u32,
    bases: &[OutputBase],
) -> Result<Leftover, WorktreeError> {
    let Ok(Some(_quiet)) = pool.try_quiet(slot) else {
        return Ok(Leftover {
            bases: Vec::new(),
            slot: Some("busy"),
        });
    };
    let path = pool.slot_path(slot);
    let broken = pool.record(slot).is_some_and(|record| record.health.broken);
    let guard = || {
        keep_on_reuse(host, &pool.main, &path)
            .filter(|kept| !(broken && *kept == Keep::NoCheckout))
            .map(Keep::reason)
    };
    let (gone, stuck) = match teardown(pool, host, &path, bases_of(bases, &path), &guard)? {
        Teardown::Done { gone, stuck } => (gone, stuck),
        Teardown::InUse => {
            return Ok(Leftover {
                bases: Vec::new(),
                slot: Some(IN_USE),
            });
        }
        Teardown::Kept(reason) => {
            return Ok(Leftover {
                bases: Vec::new(),
                slot: Some(reason),
            });
        }
    };
    if gone {
        pool.remove(slot);
        return Ok(Leftover {
            bases: stuck,
            slot: None,
        });
    }
    mark_broken(pool, slot);
    Ok(Leftover {
        bases: Vec::new(),
        slot: Some("busy"),
    })
}

fn mark_broken(pool: &Pool, slot: u32) {
    let Some(mut record) = pool.record(slot) else {
        return;
    };
    record.health.broken = true;
    if pool.write(&record).is_err() {
        pool.remove(slot);
    }
}
