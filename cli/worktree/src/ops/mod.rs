mod add;
mod apply;
mod bazelrc;
mod hold;
mod list;
mod plan;
mod reclaim;
mod release;
mod slot;
mod sweep;
mod trash;

use super::WorktreeError;
use super::git::{self, Checkout};
use dx_atomic_fs::lease::ExclusiveLease;
use dx_error::notice::NoticeCode;

use super::host::{Download, OutputBase, Server};

use super::pool::Record;
use core::time::Duration;
use std::borrow::Cow;
use std::fs::File;
use std::io;
use std::path::PathBuf;

const DAY_SECS: u64 = 24 * 60 * 60;
const STALE_AFTER_SECS: u64 = 30 * DAY_SECS;
pub(crate) const RELEASE_IDLE_SECS: u64 = 8 * 60 * 60;
pub(crate) const RELEASE_LIVE_IDLE_SECS: u64 = 24 * 60 * 60;
pub(crate) const EXTERNAL_GRACE_SECS: u64 = 24 * 60 * 60;
const FREE_LOCK_REASON: &str = "dx: free";
const BASE_DEPTH: usize = 2;

pub const STOP_GRACE_SECS: u64 = 30 * 60;

const LINGER_STEP: Duration = Duration::from_millis(50);

const HIDDEN: &str = "hidden processes";
const UNREADABLE: &str = "unreadable";
const UNDELETABLE: &str = "cannot delete";
const IN_USE: &str = "in use";
const SOURCE_DIR: &str = "source";
const SOURCE_CHECKOUT_FILE: &str = "checkout";
const SOURCE_LOCK_FILE: &str = "lock";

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

enum Start {
    Create(git::Base),
    Local(String),
    Remote(String),
}

impl Start {
    fn commit(&self) -> &str {
        match self {
            Self::Create(base) => &base.commit,
            Self::Local(commit) | Self::Remote(commit) => commit,
        }
    }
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
    pub code: NoticeCode,
    pub message: String,
}

impl Warning {
    #[must_use]
    #[inline]
    pub const fn new(code: NoticeCode, message: String) -> Self {
        Self { code, message }
    }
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
    pub warnings: Vec<Warning>,
}

impl Listing {
    #[must_use]
    #[inline]
    pub const fn new(
        capacity: Capacity,
        disk_bytes: Option<u64>,
        disk_cache_bytes: Option<u64>,
        rows: Vec<Row>,
        warnings: Vec<Warning>,
    ) -> Self {
        Self {
            capacity,
            disk_bytes,
            disk_cache_bytes,
            rows,
            warnings,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneSlot {
    pub bytes: u64,
    pub idle_days: u64,
    pub path: PathBuf,
    pub reason: Option<&'static str>,
    pub slot: u32,
}

impl PruneSlot {
    #[must_use]
    #[inline]
    pub const fn new(
        bytes: u64,
        idle_days: u64,
        path: PathBuf,
        reason: Option<&'static str>,
        slot: u32,
    ) -> Self {
        Self {
            bytes,
            idle_days,
            path,
            reason,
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
    pub reason: Cow<'static, str>,
    pub slot: u32,
}

impl PruneSkippedCache {
    #[must_use]
    #[inline]
    pub const fn new(path: PathBuf, reason: Cow<'static, str>, slot: u32) -> Self {
        Self { path, reason, slot }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneKeptBase {
    pub dir: PathBuf,
    pub owner: BaseOwner,
    pub reason: Cow<'static, str>,
    pub workspace: PathBuf,
}

impl PruneKeptBase {
    #[must_use]
    #[inline]
    pub const fn new(
        dir: PathBuf,
        owner: BaseOwner,
        reason: Cow<'static, str>,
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
    pub reason: Cow<'static, str>,
}

impl PruneKept {
    #[must_use]
    #[inline]
    pub const fn new(branch: Option<String>, path: PathBuf, reason: Cow<'static, str>) -> Self {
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
    pub age_days: u64,
    pub bytes: u64,
    pub cache: PathBuf,
    pub entries: Vec<Download>,
}

impl PruneDownloads {
    #[must_use]
    #[inline]
    pub const fn new(age_days: u64, bytes: u64, cache: PathBuf, entries: Vec<Download>) -> Self {
        Self {
            age_days,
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
    pub reason: Cow<'static, str>,
    pub slot: u32,
}

impl PruneSkippedSlot {
    #[must_use]
    #[inline]
    pub const fn new(path: PathBuf, reason: Cow<'static, str>, slot: u32) -> Self {
        Self { path, reason, slot }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PruneSkippedDownloads {
    pub cache: PathBuf,
    pub entries: usize,
    pub reason: Cow<'static, str>,
}

impl PruneSkippedDownloads {
    #[must_use]
    #[inline]
    pub const fn new(cache: PathBuf, entries: usize, reason: Cow<'static, str>) -> Self {
        Self {
            cache,
            entries,
            reason,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Applied {
    pub kept: Vec<PruneKept>,
    pub skipped_bases: Vec<PruneKeptBase>,
    pub skipped_caches: Vec<PruneSkippedCache>,
    pub skipped_downloads: Vec<PruneSkippedDownloads>,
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
    pub skipped_downloads: Vec<PruneSkippedDownloads>,
    pub skipped_slots: Vec<PruneSkippedSlot>,
    pub warnings: Vec<Warning>,
}

impl Pruned {
    #[must_use]
    #[inline]
    pub fn delete_failed(&self) -> bool {
        self.kept
            .iter()
            .map(|item| &item.reason)
            .chain(self.skipped_bases.iter().map(|item| &item.reason))
            .chain(self.skipped_caches.iter().map(|item| &item.reason))
            .chain(self.skipped_downloads.iter().map(|item| &item.reason))
            .chain(self.skipped_slots.iter().map(|item| &item.reason))
            .any(|reason| is_delete_failure(reason))
    }

    #[must_use]
    #[inline]
    pub const fn new(
        kept: Vec<PruneKept>,
        plan: PrunePlan,
        skipped_bases: Vec<PruneKeptBase>,
        skipped_caches: Vec<PruneSkippedCache>,
        skipped_downloads: Vec<PruneSkippedDownloads>,
        skipped_slots: Vec<PruneSkippedSlot>,
        warnings: Vec<Warning>,
    ) -> Self {
        Self {
            kept,
            plan,
            skipped_bases,
            skipped_caches,
            skipped_downloads,
            skipped_slots,
            warnings,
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

struct SurplusLimit<'input> {
    keep: &'input [u32],
    low_disk: bool,
    total: usize,
}

enum Missed {
    Changed {
        slot: u32,
        warnings: Vec<Warning>,
    },
    Failed(WorktreeError),
    Unclean {
        error: WorktreeError,
        slot: u32,
        stuck: bool,
        warnings: Vec<Warning>,
    },
}

impl From<WorktreeError> for Missed {
    fn from(error: WorktreeError) -> Self {
        Self::Failed(error)
    }
}

pub(crate) struct Locked {
    pub checkouts: Option<Vec<Checkout>>,
    pub lock: ExclusiveLease,
}

impl From<ExclusiveLease> for Locked {
    fn from(lock: ExclusiveLease) -> Self {
        Self {
            checkouts: None,
            lock,
        }
    }
}

struct Taken {
    _guard: File,
    record: Record,
}

enum Take {
    Busy,
    Changed,
    Ready(Box<Taken>),
}

enum Teardown {
    Done {
        gone: io::Result<()>,
        stuck: Vec<(OutputBase, Cow<'static, str>)>,
    },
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
    bases: Vec<(OutputBase, Cow<'static, str>)>,
    slot: Option<Cow<'static, str>>,
}

#[must_use]
#[inline]
pub fn is_delete_failure(reason: &str) -> bool {
    reason.starts_with(UNDELETABLE)
}

fn undeletable(error: &io::Error) -> Cow<'static, str> {
    Cow::Owned(format!("{UNDELETABLE}: {error}"))
}

fn skip_reason(removed: io::Result<bool>) -> Option<Cow<'static, str>> {
    match removed {
        Ok(true) => None,
        Ok(false) => Some(Cow::Borrowed("busy")),
        Err(error) => Some(undeletable(&error)),
    }
}

pub use self::add::add;
#[cfg(test)]
pub(crate) use self::add::{adopt, give_back, remove_fresh_slot};
pub(crate) use self::add::{check_branch, held_on, lease_locked, refresh};
#[cfg(test)]
pub(crate) use self::apply::prune_apply;
#[cfg(test)]
pub(crate) use self::bazelrc::{copy_includes, write_only_slot_settings};
pub(crate) use self::bazelrc::{
    open_regular, read_bounded, split_slot_block, user_bazelrc, without_slot_block,
};
pub(crate) use self::hold::holder_alive;
#[cfg(test)]
pub(crate) use self::hold::holder_running;
pub use self::list::{capacity, disk_cache_bytes, list, path_of};
pub use self::plan::prune;
#[cfg(test)]
pub(crate) use self::plan::prune_plan;
#[cfg(test)]
pub(crate) use self::reclaim::{low_disk, reclaim_if_low};
#[cfg(test)]
pub(crate) use self::release::release_held;
pub use self::release::{claim, release};
pub(crate) use self::release::{release_lease, stop_server};
pub use self::slot::size;
#[cfg(test)]
pub(crate) use self::sweep::sweep;
