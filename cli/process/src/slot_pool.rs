#[cfg(test)]
#[path = "slot_pool_tests.rs"]
mod slot_pool_tests;
use core::ops::Range;
use dx_atomic_fs::lease;
use std::fs;
use std::fs::TryLockError;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

/// Max heap gib.
pub const MAX_HEAP_GIB: u64 = 18;

/// Unknown memory heap gib.
pub const UNKNOWN_MEMORY_HEAP_GIB: u64 = 8;

/// Growing servers.
pub const GROWING_SERVERS: u64 = 2;

/// Bytes per slot.
pub const BYTES_PER_SLOT: u64 = 3 << 30i32;

/// Bytes per nested bazel.
pub const BYTES_PER_NESTED_BAZEL: u64 = 2 << 30i32;

/// Max slots.
pub const MAX_SLOTS: usize = 16;

/// Reserve.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Reserve {
    /// Busy.
    pub busy: Vec<usize>,
    /// Held.
    pub held: Vec<File>,
}

/// Slot heap gib.
#[must_use]
#[inline]
pub fn slot_heap_gib(memory: Option<u64>) -> u64 {
    let Some(bytes) = memory else {
        return UNKNOWN_MEMORY_HEAP_GIB;
    };
    (bytes >> 30i32)
        .checked_div(GROWING_SERVERS)
        .unwrap_or(0)
        .clamp(1, MAX_HEAP_GIB)
}

/// Slot heap arg.
#[must_use]
#[inline]
pub fn slot_heap_arg(memory: Option<u64>) -> String {
    format!("--host_jvm_args=-Xmx{}g", slot_heap_gib(memory))
}

/// Slot count.
#[must_use]
#[inline]
pub fn slot_count(memory: u64, reserved: u64) -> usize {
    usize::try_from(
        memory
            .saturating_sub(reserved)
            .checked_div(BYTES_PER_SLOT)
            .unwrap_or(0),
    )
    .unwrap_or(MAX_SLOTS)
    .clamp(1, MAX_SLOTS)
}

/// Slots dir.
#[inline]
pub fn slots_dir(env_get: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let cache = crate::user_cache_dir(env_get)?;
    Some(cache.join("dx").join("slots"))
}

/// Slot path.
#[must_use]
#[inline]
pub fn slot_path(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("slot-{index}.lock"))
}

/// Lock slot.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Available memory.
#[cfg(target_os = "linux")]
#[must_use]
#[inline]
pub fn available_memory() -> Option<u64> {
    let total = fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| parse_meminfo(&text));
    tightest(total, cgroup_limit())
}

/// Available memory.
#[cfg(target_os = "macos")]
pub fn available_memory() -> Option<u64> {
    dx_os_sys::macos::memsize()
}

/// Available memory.
#[cfg(windows)]
pub fn available_memory() -> Option<u64> {
    dx_os_sys::win32::total_physical_memory().ok()
}

/// Available memory.
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn available_memory() -> Option<u64> {
    None
}

/// Parse meminfo.
#[must_use]
#[inline]
pub fn parse_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find(|line| line.starts_with("MemTotal:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    kib.checked_mul(1024)
}

/// Parse cgroup limit.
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

/// Cgroup limit in.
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

/// Reserve range.
#[must_use]
#[inline]
pub fn reserve_range(memory: u64, servers: u64) -> Range<usize> {
    let reserved = servers.saturating_mul(BYTES_PER_NESTED_BAZEL);
    slot_count(memory, reserved)..slot_count(memory, 0)
}

/// Hold reserve.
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
