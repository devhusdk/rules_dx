use core::time::Duration;
use dx_process_core::lifecycle::{
    CapturePolicy, ChildOutcome, CleanupBudget, Descendants, EnvPolicy, SpawnSpec, run_within_until,
};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn walk_bytes(path: &Path, stop: &dyn Fn() -> Option<i32>) -> u64 {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !metadata.is_dir() {
        return metadata.len();
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        if stop().is_some() {
            break;
        }
        total = total.saturating_add(walk_bytes(&entry.path(), stop));
    }
    total
}

pub(super) fn du_bytes(path: &Path, stop: &dyn Fn() -> Option<i32>) -> Option<u64> {
    let spec = SpawnSpec::new(
        vec!["du".into(), "-sk".into(), path.as_os_str().to_owned()],
        CapturePolicy::new(1 << 20i32),
        env::current_dir().unwrap_or_else(|_| PathBuf::from("/")),
        Descendants::Owned,
        EnvPolicy::Inherited { extra: Vec::new() },
        Duration::from_secs(3600),
    );
    let ChildOutcome::Finished {
        stdout,
        exit: _exit,
        stderr: _stderr,
    } = run_within_until(&spec, CleanupBudget::STANDARD, stop).ok()?
    else {
        return None;
    };
    String::from_utf8_lossy(&stdout)
        .split_whitespace()
        .next()
        .and_then(|first| first.parse::<u64>().ok())
        .map(|kib| kib.saturating_mul(1024))
}
