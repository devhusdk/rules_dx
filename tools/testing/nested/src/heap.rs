use core::cell::RefCell;
use core::time::Duration;
use std::collections::BTreeMap;
use std::fs;
use std::fs::File;
use std::io::{BufReader, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Instant;

const FULL_GC: &str = "Memory use after full GC: ";

const HISTOGRAM_ROWS: usize = 60;

const NEAR_LIMIT_PERCENT: u64 = 75;

const SCAN_EVERY: Duration = Duration::from_secs(10);

pub(crate) const HISTOGRAM_WAIT: Duration = Duration::from_secs(120);

const MIB: u64 = 1 << 20u32;

#[must_use]
pub(crate) fn heap_bytes(heap: &str) -> Option<u64> {
    let split = heap
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(heap.len());
    let (digits, unit) = heap.split_at_checked(split)?;
    let scale: u64 = match unit.to_ascii_lowercase().as_str() {
        "" => 1,
        "k" => 1 << 10u32,
        "m" => MIB,
        "g" => 1 << 30u32,
        _ => return None,
    };
    digits.parse::<u64>().ok()?.checked_mul(scale)
}

#[must_use]
pub(crate) fn full_gc_peak(log: &str) -> u64 {
    log.lines()
        .filter_map(|line| line.split_once(FULL_GC))
        .filter_map(|(_, rest)| rest.split_once(' '))
        .filter_map(|(total, _)| total.parse::<u64>().ok())
        .max()
        .unwrap_or(0)
}

#[must_use]
pub(crate) const fn near_limit(used: u64, limit: u64) -> bool {
    used > 0 && used.saturating_mul(100) >= limit.saturating_mul(NEAR_LIMIT_PERCENT)
}

#[must_use]
pub(crate) fn histogram(jvm_out: &str) -> Option<String> {
    let lines: Vec<&str> = jvm_out.lines().collect();
    let header = lines
        .iter()
        .rposition(|line| line.contains("#instances") && line.contains("#bytes"))?;
    let table = lines.get(header..)?;
    let total = table.iter().position(|line| line.starts_with("Total"))?;
    let shown = total.min(HISTOGRAM_ROWS.saturating_add(2));
    let mut rows: Vec<&str> = table.get(..shown)?.to_vec();
    rows.push(table.get(total)?);
    Some(rows.join("\n"))
}

fn mib(bytes: u64) -> u64 {
    bytes / MIB
}

fn read_lines_from(path: &Path, from: u64) -> (String, u64) {
    let Ok(file) = File::open(path) else {
        return (String::new(), from);
    };
    let len = file.metadata().map_or(0, |meta| meta.len());
    let start = if len < from { 0 } else { from };
    let mut reader = BufReader::new(file);
    let mut bytes = Vec::new();
    if reader.seek(SeekFrom::Start(start)).is_err() || reader.read_to_end(&mut bytes).is_err() {
        return (String::new(), start);
    }
    let whole = bytes
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |at| at.saturating_add(1));
    bytes.truncate(whole);
    let read = u64::try_from(whole).unwrap_or(0);
    (
        String::from_utf8_lossy(&bytes).into_owned(),
        start.saturating_add(read),
    )
}

#[cfg(unix)]
fn quit(pid: u32, user_root: &Path) -> bool {
    crate::processes::owned_by(pid, user_root) && crate::signal::send(pid, crate::signal::SIGQUIT)
}

#[cfg(windows)]
const fn quit(_pid: u32, _user_root: &Path) -> bool {
    false
}

fn file_len(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |meta| meta.len())
}

enum Dump {
    Idle,
    Asked { pid: u32, from: u64, at: Instant },
    Done,
}

struct Base {
    log: PathBuf,
    read: u64,
    peak: u64,
    dump: Dump,
}

struct State {
    scanned: Option<Instant>,
    bases: BTreeMap<PathBuf, Base>,
}

pub(crate) struct HeapWatch {
    user_root: PathBuf,
    limit: u64,
    state: RefCell<State>,
}

impl HeapWatch {
    #[must_use]
    pub(crate) fn new(user_root: PathBuf, heap: &str) -> Option<Self> {
        let limit = heap_bytes(heap)?;
        let watch = Self {
            user_root,
            limit,
            state: RefCell::new(State {
                scanned: None,
                bases: BTreeMap::new(),
            }),
        };
        let mut state = watch.state.borrow_mut();
        for (dir, log) in watch.logs() {
            let read = file_len(&log);
            let _old = state.bases.insert(
                dir,
                Base {
                    log,
                    read,
                    peak: 0,
                    dump: Dump::Idle,
                },
            );
        }
        drop(state);
        Some(watch)
    }

    fn logs(&self) -> Vec<(PathBuf, PathBuf)> {
        let Ok(entries) = fs::read_dir(&self.user_root) else {
            return Vec::new();
        };
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter_map(|dir| {
                let log = fs::canonicalize(dir.join("java.log")).ok()?;
                Some((dir, log))
            })
            .collect()
    }

    pub(crate) fn poll(&self) -> Vec<String> {
        let due = self
            .state
            .borrow()
            .scanned
            .is_none_or(|last| last.elapsed() >= SCAN_EVERY);
        if !due {
            return Vec::new();
        }
        let mut reports = self.scan();
        reports.extend(self.collect());
        reports
    }

    pub(crate) fn finish(&self, failed: bool, wait: Duration) -> Vec<String> {
        let mut reports = self.scan();
        if failed {
            let mut state = self.state.borrow_mut();
            for (dir, base) in &mut state.bases {
                if matches!(base.dump, Dump::Idle) {
                    reports.extend(self.ask(dir, base, "the command failed"));
                }
            }
        }
        let deadline = Instant::now()
            .checked_add(wait)
            .unwrap_or_else(Instant::now);
        loop {
            reports.extend(self.collect());
            let pending = self
                .state
                .borrow()
                .bases
                .values()
                .any(|base| matches!(base.dump, Dump::Asked { .. }));
            if !pending || Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(250));
        }
        let state = self.state.borrow();
        reports.extend(
            state
                .bases
                .iter()
                .filter(|(_, base)| base.peak > 0)
                .map(|(dir, base)| {
                    format!(
                        "nested heap: {}: {} MiB of {} MiB in use after the fullest full GC",
                        dir.display(),
                        mib(base.peak),
                        mib(self.limit)
                    )
                }),
        );
        reports
    }

    fn scan(&self) -> Vec<String> {
        let mut reports = Vec::new();
        let mut state = self.state.borrow_mut();
        state.scanned = Some(Instant::now());
        for (dir, log) in self.logs() {
            let base = state.bases.entry(dir.clone()).or_insert_with(|| Base {
                log: log.clone(),
                read: 0,
                peak: 0,
                dump: Dump::Idle,
            });
            if base.log != log {
                *base = Base {
                    log,
                    read: 0,
                    peak: 0,
                    dump: Dump::Idle,
                };
            }
            let (text, read) = read_lines_from(&base.log, base.read);
            base.read = read;
            base.peak = base.peak.max(full_gc_peak(&text));
            if matches!(base.dump, Dump::Idle) && near_limit(base.peak, self.limit) {
                let why = format!(
                    "{} MiB of {} MiB stayed in use after a full GC",
                    mib(base.peak),
                    mib(self.limit)
                );
                reports.extend(self.ask(&dir, base, &why));
            }
        }
        reports
    }

    fn ask(&self, dir: &Path, base: &mut Base, why: &str) -> Option<String> {
        let server = dir.join("server");
        let pid = fs::read_to_string(server.join("server.pid.txt"))
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()?;
        if !crate::processes::alive(pid) {
            return None;
        }
        let from = file_len(&server.join("jvm.out"));
        if !quit(pid, &self.user_root) {
            base.dump = Dump::Done;
            return Some(format!(
                "nested heap: {}: {why}; no class histogram on this host",
                dir.display()
            ));
        }
        base.dump = Dump::Asked {
            pid,
            from,
            at: Instant::now(),
        };
        Some(format!(
            "nested heap: {}: {why}; asked server {pid} for a class histogram",
            dir.display()
        ))
    }

    fn collect(&self) -> Vec<String> {
        let mut reports = Vec::new();
        let mut state = self.state.borrow_mut();
        for (dir, base) in &mut state.bases {
            let Dump::Asked { pid, from, at } = base.dump else {
                continue;
            };
            let jvm_out = dir.join("server").join("jvm.out");
            let (text, _) = read_lines_from(&jvm_out, from);
            if let Some(table) = histogram(&text) {
                reports.push(format!(
                    "nested heap: {}: class histogram of server {pid} ({}):\n{table}",
                    dir.display(),
                    jvm_out.display()
                ));
                base.dump = Dump::Done;
            } else if at.elapsed() >= HISTOGRAM_WAIT || !crate::processes::alive(pid) {
                reports.push(format!(
                    "nested heap: {}: server {pid} wrote no class histogram to {}",
                    dir.display(),
                    jvm_out.display()
                ));
                base.dump = Dump::Done;
            }
        }
        reports
    }
}
