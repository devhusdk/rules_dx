#[cfg(target_os = "linux")]
use std::collections::HashSet;
#[cfg(target_os = "linux")]
use std::fs;
use std::path::Path;

#[cfg(target_os = "linux")]
pub(super) fn parse_vm_swap(status: &str) -> Option<u64> {
    status_bytes(status, "VmSwap:")
}

#[cfg(target_os = "linux")]
fn status_bytes(status: &str, field: &str) -> Option<u64> {
    let line = status.lines().find_map(|line| line.strip_prefix(field))?;
    let kib = line.split_whitespace().next()?.parse::<u64>().ok()?;
    Some(kib.saturating_mul(1024))
}

#[cfg(target_os = "linux")]
pub(super) fn descendant_bytes(proc_root: &Path, pid: u32) -> u64 {
    let mut seen = HashSet::new();
    let mut pending = child_pids(proc_root, pid);
    let mut total = 0u64;
    while let Some(child) = pending.pop() {
        if !seen.insert(child) {
            continue;
        }
        let status = fs::read_to_string(proc_root.join(child.to_string()).join("status"));
        let bytes = status.ok().map_or(0, |text| {
            status_bytes(&text, "VmRSS:")
                .unwrap_or(0)
                .saturating_add(status_bytes(&text, "VmSwap:").unwrap_or(0))
        });
        total = total.saturating_add(bytes);
        pending.extend(child_pids(proc_root, child));
    }
    total
}

#[cfg(not(target_os = "linux"))]
pub(super) const fn descendant_bytes(_proc_root: &Path, _pid: u32) -> u64 {
    0
}

#[cfg(target_os = "linux")]
fn child_pids(proc_root: &Path, pid: u32) -> Vec<u32> {
    let Ok(tasks) = fs::read_dir(proc_root.join(pid.to_string()).join("task")) else {
        return Vec::new();
    };
    tasks
        .flatten()
        .filter_map(|task| fs::read_to_string(task.path().join("children")).ok())
        .flat_map(|text| {
            text.split_whitespace()
                .filter_map(|word| word.parse::<u32>().ok())
                .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(target_os = "linux")]
pub(super) fn swap_bytes(pid: u32) -> u64 {
    fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()
        .and_then(|text| parse_vm_swap(&text))
        .unwrap_or(0)
}

#[cfg(not(target_os = "linux"))]
pub(super) fn swap_bytes(_pid: u32) -> u64 {
    0
}
