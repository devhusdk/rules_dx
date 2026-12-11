#[cfg(test)]
#[path = "slot_pool_tests.rs"]
mod slot_pool_tests;
use core::num::NonZeroUsize;
use core::ops::Range;
use dx_atomic_fs::lease;
use std::fs;
use std::fs::TryLockError;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

pub const MAX_HEAP_GIB: u64 = 18;

pub const MIN_HEAP_GIB: u64 = 5;

pub const UNKNOWN_MEMORY_HEAP_GIB: u64 = 8;

pub const BYTES_PER_SLOT: u64 = 8 << 30i32;

pub const BYTES_PER_NESTED_BAZEL: u64 = 2 << 30i32;

pub const MAX_SLOTS: usize = 16;

const MIN_OS_RESERVE: u64 = 2 << 30i32;

const MAX_OS_RESERVE: u64 = 8 << 30i32;

pub const SLOT_MAX_IDLE_SECS: u64 = 1800;

pub const SLOT_MEMORY_ENV: &str = "DX_BUILD_SLOT_MEMORY";

pub const HEAP_RETURN_ARGS: [&str; 3] = [
    "--host_jvm_args=-XX:MinHeapFreeRatio=10",
    "--host_jvm_args=-XX:MaxHeapFreeRatio=15",
    "--host_jvm_args=-XX:G1PeriodicGCInterval=30000",
];

#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Reserve {
    pub busy: Vec<usize>,
    pub held: Vec<File>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Budget {
    pub heap_gib: u64,
    pub lanes: usize,
    pub usable: u64,
    pub worker_mb: u64,
}

impl Budget {
    #[must_use]
    #[inline]
    pub const fn heap_bytes(&self) -> u64 {
        self.heap_gib.saturating_mul(1 << 30i32)
    }

    #[must_use]
    #[inline]
    pub fn new(
        total: Option<u64>,
        nested: u64,
        lane_bytes: u64,
        setting: Option<NonZeroUsize>,
    ) -> Self {
        let Some(memory) = total else {
            return Self {
                heap_gib: UNKNOWN_MEMORY_HEAP_GIB,
                lanes: setting.map_or(1, NonZeroUsize::get),
                usable: 0,
                worker_mb: 0,
            };
        };
        let usable = usable_memory(memory, nested);
        let lanes = setting.map_or_else(
            || {
                usize::try_from(usable.checked_div(lane_bytes).unwrap_or(0))
                    .unwrap_or(MAX_SLOTS)
                    .clamp(1, MAX_SLOTS)
            },
            NonZeroUsize::get,
        );
        let fifths = |parts: u64| {
            usable
                .saturating_mul(parts)
                .checked_div(5)
                .and_then(|share| share.checked_div(u64::try_from(lanes).unwrap_or(u64::MAX)))
                .unwrap_or(0)
        };
        Self {
            heap_gib: (fifths(3) >> 30i32).clamp(MIN_HEAP_GIB, MAX_HEAP_GIB),
            lanes,
            usable,
            worker_mb: fifths(1) >> 20i32,
        }
    }
    #[must_use]
    #[inline]
    pub const fn worker_bytes(&self) -> u64 {
        self.worker_mb.saturating_mul(1 << 20i32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Lane {
    pub idle_secs: u64,
    pub lane_bytes: u64,
}

impl Lane {
    #[must_use]
    #[inline]
    pub fn heap_args(&self, memory: Option<u64>) -> Vec<String> {
        let mut args = vec![slot_heap_arg(memory, self.lane_bytes)];
        args.extend(HEAP_RETURN_ARGS.map(str::to_owned));
        args
    }

    #[must_use]
    #[inline]
    pub const fn new(idle_secs: u64, lane_bytes: u64) -> Self {
        Self {
            idle_secs,
            lane_bytes,
        }
    }
    #[must_use]
    #[inline]
    pub fn worker_mb(&self, total: u64) -> u64 {
        slot_budget(Some(total), self.lane_bytes).worker_mb
    }
}

#[must_use]
#[inline]
pub fn parse_slot_memory(value: &str) -> Option<u64> {
    let value = value.trim().to_ascii_lowercase();
    let (digits, unit) = if let Some(digits) = value.strip_suffix('g') {
        (digits, 30i32)
    } else if let Some(digits) = value.strip_suffix('m') {
        (digits, 20i32)
    } else {
        (value.as_str(), 20i32)
    };
    if digits.is_empty() || !digits.bytes().all(|item| item.is_ascii_digit()) {
        return None;
    }
    let bytes = digits.parse::<u64>().ok()?.checked_mul(1 << unit)?;
    (bytes > 0).then_some(bytes)
}

#[must_use]
#[inline]
pub fn slot_bytes(env_get: &dyn Fn(&str) -> Option<String>) -> u64 {
    env_get(SLOT_MEMORY_ENV)
        .and_then(|value| parse_slot_memory(&value))
        .unwrap_or(BYTES_PER_SLOT)
}

#[must_use]
#[inline]
pub fn worktree_lane(env_get: &dyn Fn(&str) -> Option<String>) -> Lane {
    Lane::new(SLOT_MAX_IDLE_SECS, slot_bytes(env_get))
}

#[must_use]
#[inline]
pub fn usable_memory(total: u64, nested: u64) -> u64 {
    let reserve = total
        .checked_div(8)
        .unwrap_or(0)
        .clamp(MIN_OS_RESERVE, MAX_OS_RESERVE);
    total.saturating_sub(reserve).saturating_sub(nested)
}

#[must_use]
#[inline]
pub fn slot_budget(memory: Option<u64>, lane_bytes: u64) -> Budget {
    Budget::new(memory, 0, lane_bytes, None)
}

#[must_use]
#[inline]
pub fn slot_heap_gib(memory: Option<u64>, lane_bytes: u64) -> u64 {
    slot_budget(memory, lane_bytes).heap_gib
}

#[must_use]
#[inline]
pub fn slot_heap_arg(memory: Option<u64>, lane_bytes: u64) -> String {
    format!("--host_jvm_args=-Xmx{}g", slot_heap_gib(memory, lane_bytes))
}

#[must_use]
#[inline]
pub fn slot_count(memory: u64, nested: u64, lane_bytes: u64) -> usize {
    Budget::new(Some(memory), nested, lane_bytes, None).lanes
}

#[inline]
pub fn slots_dir(env_get: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let cache = crate::user_cache_dir(env_get)?;
    Some(cache.join("dx").join("slots"))
}

#[must_use]
#[inline]
pub fn slot_path(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("slot-{index}.lock"))
}

#[inline]
pub fn lock_slot(path: &Path, shared: bool) -> io::Result<Option<File>> {
    let first = if shared {
        lease::try_lock_file_shared(path, true)
    } else {
        lease::try_lock_file(path, true)
    };
    let error = match first {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => error,
        other => return other,
    };
    let Ok(file) = OpenOptions::new().read(true).open(path) else {
        return Err(error);
    };
    if !file.metadata().is_ok_and(|meta| meta.is_file()) {
        return Err(error); // LCOV_EXCL_LINE - reason: a write-protected non-file slot cannot be built portably, issue: 8104
    }
    let locked = if shared {
        file.try_lock_shared()
    } else {
        file.try_lock()
    };
    match locked {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(_)) => Err(error), // LCOV_EXCL_LINE - reason: non-contention lock error, issue: 8104
    }
}

#[cfg(target_os = "linux")]
fn tightest(total: Option<u64>, limit: Option<u64>) -> Option<u64> {
    match (total, limit) {
        (Some(have), Some(cap)) => Some(have.min(cap)),
        (have, cap) => have.or(cap),
    }
}

#[cfg(target_os = "linux")]
#[must_use]
#[inline]
pub fn available_memory() -> Option<u64> {
    let total = fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| parse_meminfo(&text));
    tightest(total, cgroup_limit())
}

#[cfg(target_os = "macos")]
#[must_use]
pub fn available_memory() -> Option<u64> {
    dx_os_sys::macos::memsize()
}

#[cfg(windows)]
#[must_use]
pub fn available_memory() -> Option<u64> {
    dx_os_sys::win32::total_physical_memory().ok()
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
#[must_use]
pub fn available_memory() -> Option<u64> {
    None
}

#[cfg(target_os = "linux")]
#[must_use]
#[inline]
pub fn memory_available() -> Option<u64> {
    parse_mem_available(&fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(not(target_os = "linux"))]
#[must_use]
#[inline]
pub const fn memory_available() -> Option<u64> {
    None
}

fn meminfo_bytes(text: &str, field: &str) -> Option<u64> {
    let line = text.lines().find(|line| line.starts_with(field))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    kib.checked_mul(1024)
}

#[must_use]
#[inline]
pub fn parse_meminfo(text: &str) -> Option<u64> {
    meminfo_bytes(text, "MemTotal:")
}

#[must_use]
#[inline]
pub fn parse_mem_available(text: &str) -> Option<u64> {
    meminfo_bytes(text, "MemAvailable:")
}

#[must_use]
#[inline]
pub fn parse_cgroup_limit(text: &str) -> Option<u64> {
    text.trim().parse().ok().filter(|value| *value < 1 << 62i32)
}

#[cfg(target_os = "linux")]
fn cgroup_limit() -> Option<u64> {
    let own = fs::read_to_string("/proc/self/cgroup").ok()?;
    cgroup_limit_in(&own, Path::new("/sys/fs/cgroup"))
}

#[must_use]
#[inline]
pub fn cgroup_limit_in(own: &str, root: &Path) -> Option<u64> {
    let v2 = own
        .lines()
        .find_map(|line| line.strip_prefix("0::"))
        .unwrap_or("/");
    let v1 = own.lines().find_map(|line| {
        let mut parts = line.splitn(3, ':');
        let controllers = parts.nth(1)?;
        let path = parts.next()?;
        controllers
            .split(',')
            .any(|controller| controller == "memory")
            .then_some(path)
    });
    let v2_limit = walk_limit(root, v2, "memory.max");
    let v1_limit =
        v1.and_then(|path| walk_limit(&root.join("memory"), path, "memory.limit_in_bytes"));
    match (v2_limit, v1_limit) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (left, right) => left.or(right),
    }
}

fn walk_limit(base: &Path, relative: &str, file: &str) -> Option<u64> {
    let mut dir = base.join(relative.trim_start_matches('/'));
    let mut limit: Option<u64> = None;
    loop {
        let found = fs::read_to_string(dir.join(file))
            .ok()
            .and_then(|text| parse_cgroup_limit(&text));
        limit = match (limit, found) {
            (Some(left), Some(right)) => Some(left.min(right)),
            (left, right) => left.or(right),
        };
        if dir == base || !dir.pop() || !dir.starts_with(base) {
            return limit;
        }
    }
}

#[must_use]
#[inline]
pub fn hold_reserve(dir: &Path, range: Range<usize>) -> Reserve {
    let mut reserve = Reserve::default();
    if range.is_empty() || fs::create_dir_all(dir).is_err() {
        reserve.busy.extend(range);
        return reserve;
    }
    for index in range {
        match lock_slot(&slot_path(dir, index), true) {
            Ok(Some(file)) => reserve.held.push(file),
            _ => reserve.busy.push(index),
        }
    }
    reserve
}
