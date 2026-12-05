#[cfg(unix)]
#[path = "groups_unix.rs"]
mod sys;

#[cfg(not(unix))]
#[path = "groups_windows.rs"]
mod sys;

use core::sync::atomic::{AtomicU32, Ordering};
use core::time::Duration;
use std::fs::{self, File};
use std::io::{self, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::process;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process::Command;
use std::sync::OnceLock;
#[cfg(unix)]
use std::thread;
#[cfg(unix)]
use std::time::Instant;
use std::time::{SystemTime, UNIX_EPOCH};

use dx_atomic_fs::{discard_file, lease};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use dx_os_sys::spawn;

/// The code of the message about a stopped leftover process group.
pub const CODE_ORPHAN_PROCESS_GROUP_STOPPED: &str = "orphan_process_group_stopped";

const GROUPS_DIR_NAME: &str = "process-groups";
const LOG_CAP: u64 = 64 * 1024;
const LOG_NAME: &str = "reaped.log";
const STALE_EMPTY: Duration = Duration::from_secs(60);

static LEASE_DIR: OnceLock<PathBuf> = OnceLock::new();
static SEQUENCE: AtomicU32 = AtomicU32::new(0);

/// A leftover process group that was stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Reaped {
    /// The process group.
    pub pgid: i32,
    /// The process that held the lease.
    pub pid: u32,
}

pub(crate) struct GroupLease {
    file: File,
    path: PathBuf,
}

impl GroupLease {
    pub(crate) fn acquire_in(dir: &Path) -> Option<Self> {
        let name = format!(
            "{}-{}.lock",
            process::id(),
            SEQUENCE.fetch_add(1, Ordering::SeqCst)
        );
        let path = dir.join(name);
        let file = lease::try_lock_file(&path, true).ok().flatten()?;
        Some(Self { file, path })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn record(&self, pgid: i32) -> io::Result<()> {
        self.write_line(lease_line(pgid))
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) fn record_from_child(&self, command: &mut Command) {
        if let Ok(file) = self.file.try_clone() {
            spawn::record_start(command, file, sys::namespace(), sys::boot_id());
        }
    }

    pub(crate) fn record_unwritten(&self, pgid: i32) -> io::Result<()> {
        if self.file.metadata().is_ok_and(|meta| meta.len() == 0) {
            self.record(pgid)?;
        }
        Ok(())
    }

    fn write_line(&self, line: Option<String>) -> io::Result<()> {
        let mut file = &self.file;
        file.set_len(0)?;
        let _: u64 = file.seek(SeekFrom::Start(0))?;
        let Some(text) = line else {
            return Ok(());
        };
        writeln!(file, "{text}")?;
        file.flush()
    }
}

impl Drop for GroupLease {
    fn drop(&mut self) {
        discard_file(&self.path);
    }
}

#[cfg_attr(
    all(not(unix), not(test)),
    expect(dead_code, reason = "only unix observes a present or absent leader")
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Leader {
    Absent,
    Present(String),
    Unknown,
}

struct Recorded {
    boot: String,
    namespace: String,
    pgid: i32,
    start: String,
}

#[derive(Debug, Clone)]
struct Observed {
    boot: String,
    group_alive: bool,
    leader: Leader,
    namespace: String,
    own: Vec<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Drop,
    Keep,
    Stop,
}

/// Sets the directory that holds the process group leases under `root`.
#[inline]
pub fn set_lease_root(root: &Path) {
    drop(LEASE_DIR.set(root.join(lease::LEASES_DIR_NAME).join(GROUPS_DIR_NAME)));
}

pub(crate) fn lease_dir() -> Option<&'static Path> {
    LEASE_DIR.get().map(PathBuf::as_path)
}

pub(crate) fn lease_line(pgid: i32) -> Option<String> {
    sys::start_time(pgid).map(|start| lease_text(pgid, &start))
}

fn lease_text(pgid: i32, start: &str) -> String {
    format!("{pgid} {} {start} {}", sys::namespace(), sys::boot_id())
}

fn group_alive(pgid: i32) -> bool {
    sys::group_alive(pgid)
}

/// Stops the process groups that earlier dx runs left behind.
#[inline]
#[must_use]
pub fn reap_orphans() -> Vec<Reaped> {
    lease_dir().map_or_else(Vec::new, reap_in)
}

fn parse_lease(text: &str) -> Option<Recorded> {
    let mut parts = text.split_whitespace();
    Some(Recorded {
        pgid: parts.next()?.parse().ok()?,
        namespace: parts.next()?.to_owned(),
        start: parts.next()?.to_owned(),
        boot: parts.next()?.to_owned(),
    })
}

fn verdict(recorded: &Recorded, now: &Observed) -> Verdict {
    if recorded.namespace != now.namespace {
        return Verdict::Keep;
    }
    #[cfg(target_os = "linux")]
    {
        if recorded.namespace == "-" {
            return Verdict::Drop;
        }
    }
    if !now.group_alive || recorded.start == "-" {
        return Verdict::Drop;
    }
    if recorded.boot != "-" && now.boot != "-" && recorded.boot != now.boot {
        return Verdict::Drop;
    }
    if now.own.contains(&recorded.pgid) {
        return Verdict::Drop;
    }
    match now.leader {
        Leader::Present(ref start) if *start == recorded.start => Verdict::Stop,
        Leader::Present(_) => Verdict::Drop,
        Leader::Unknown => Verdict::Keep,
        Leader::Absent => Verdict::Stop,
    }
}

fn observe(recorded: &Recorded) -> Observed {
    Observed {
        boot: sys::boot_id(),
        group_alive: group_alive(recorded.pgid),
        leader: sys::leader(recorded.pgid),
        namespace: sys::namespace(),
        own: sys::own_groups(),
    }
}

fn log_decision(dir: &Path, what: &str, pid: u32, recorded: &Recorded, now: &Observed) {
    let log = dir.join(LOG_NAME);
    if fs::metadata(&log).is_ok_and(|meta| meta.len() > LOG_CAP)
        && fs::rename(&log, dir.join(format!("{LOG_NAME}.1"))).is_err()
    {
        return;
    }
    let cmdline = sys::cmdline(recorded.pgid);
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let line = format!(
        "{secs} {what} reaper={} lease_pid={pid} pgid={} recorded_start={} leader={:?} cmdline={:?}\n",
        process::id(),
        recorded.pgid,
        recorded.start,
        now.leader,
        cmdline
    );
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&log) {
        drop(file.write_all(line.as_bytes()));
    }
}

fn reap_in(dir: &Path) -> Vec<Reaped> {
    reap_with(dir, observe, stop_group)
}

fn reap_with(dir: &Path, observe: fn(&Recorded) -> Observed, stop: fn(&Recorded)) -> Vec<Reaped> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut reaped = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(pid) = lease_pid(&path) else {
            continue;
        };
        let Ok(Some(mut file)) = lease::try_lock_file(&path, false) else {
            continue;
        };
        let text = io::read_to_string(&mut file).unwrap_or_default();
        if let Some(recorded) = parse_lease(&text) {
            let now = observe(&recorded);
            match verdict(&recorded, &now) {
                Verdict::Keep => {
                    if now.leader == Leader::Unknown {
                        log_decision(dir, "keep-unknown", pid, &recorded, &now);
                    }
                    continue;
                }
                Verdict::Drop => {}
                Verdict::Stop => {
                    log_decision(dir, "stop", pid, &recorded, &now);
                    stop(&recorded);
                    reaped.push(Reaped {
                        pgid: recorded.pgid,
                        pid,
                    });
                }
            }
            discard_file(&path);
        } else {
            let old = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.elapsed().ok())
                .is_some_and(|age| age >= STALE_EMPTY);
            if old {
                discard_file(&path);
            }
        }
    }
    reaped.sort_by_key(|group| group.pgid);
    reaped
}

fn lease_pid(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_suffix(lease::LEASE_FILE_SUFFIX)?;
    stem.split_once('-')?.0.parse().ok()
}

#[cfg(unix)]
fn still_recorded(recorded: &Recorded) -> bool {
    leader_matches(&sys::leader(recorded.pgid), &recorded.start)
}

#[cfg(unix)]
fn leader_matches(leader: &Leader, start: &str) -> bool {
    match *leader {
        Leader::Present(ref now) => now == start,
        Leader::Absent => true,
        Leader::Unknown => false,
    }
}

#[cfg(unix)]
fn stop_group(recorded: &Recorded) {
    const SIGTERM: i32 = 15;
    const SIGKILL: i32 = 9;
    const REAP_GRACE: Duration = Duration::from_secs(2);
    let pgid = recorded.pgid;
    sys::signal_group(pgid, SIGTERM);
    let started = Instant::now();
    let deadline = started.checked_add(REAP_GRACE).unwrap_or(started);
    while group_alive(pgid) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    if group_alive(pgid) && still_recorded(recorded) {
        sys::signal_group(pgid, SIGKILL);
    }
}

#[cfg(not(unix))]
fn stop_group(_recorded: &Recorded) {}

/// The message for a stopped leftover process group.
#[inline]
#[must_use]
pub fn reaped_message(group: &Reaped) -> String {
    format!(
        "stopped leftover process group {} from dx run {}, which is gone",
        group.pgid, group.pid
    )
}

#[cfg(test)]
#[path = "groups_tests.rs"]
mod groups_tests;
