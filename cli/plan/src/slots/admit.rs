//! Admission of one more Bazel server against the host's memory and the server cap.

use core::fmt::{self, Write as _};
use core::time::Duration;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::SystemTime;

use dx_adopt::defaults::{self, BuildSlots};
use dx_atomic_fs::lease;
use dx_worktree::host::{self, Host as _, Server, SystemHost};

/// Memory kept free on top of one slot and the nested reserve.
pub const HEADROOM: u64 = 2 << 30;

/// How long a started server keeps counting at its full slot size.
pub const YOUNG: Duration = Duration::from_secs(180);

/// How long admission waits for memory before it starts a server anyway.
pub const WAIT: Duration = Duration::from_secs(60);

const POLL: Duration = Duration::from_secs(2);

/// One tenth of a GiB, the unit the wait line reports free memory in.
const TENTH_GIB: u64 = 107_374_182;

/// The sizes admission checks a new server against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// The free memory a new server needs.
    pub free: u64,
    /// The most servers that may run at once.
    pub servers: usize,
    /// The memory one slot stands for.
    pub slot: u64,
}

/// What admission asks of the host it runs on.
pub trait Machine {
    /// Returns how old the server is, when that is known.
    fn age(&self, server: &Server) -> Option<Duration>;
    /// Returns the memory the server holds now.
    fn footprint(&self, server: &Server) -> u64;
    /// Returns whether the server is idle, when that is known.
    fn idle(&self, server: &Server) -> Option<bool>;
    /// Returns the memory the host has available, when that is known.
    fn mem_available(&self) -> Option<u64>;
    /// Returns the current time.
    fn now(&self) -> SystemTime;
    /// Sleeps one poll interval and returns the signal that interrupted it, if any.
    fn pause(&self) -> Option<i32>;
    /// Lists the Bazel servers running on the host.
    fn servers(&self) -> Vec<Server>;
    /// Takes the exclusive lock at `path`, or returns nothing when another process holds it.
    ///
    /// # Errors
    ///
    /// Returns an error when the lock file cannot be opened.
    fn try_lock(&self, path: &Path) -> io::Result<Option<File>>;
}

/// The machine this process runs on.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct SystemMachine;

/// How long admission may wait and how it frees memory meanwhile.
#[non_exhaustive]
pub struct Wait<'reap> {
    /// The longest time to wait before starting a server anyway.
    pub limit: Duration,
    /// Stops idle servers and returns how many it stopped.
    pub reap: &'reap mut dyn FnMut() -> usize,
}

impl Limits {
    /// Sizes admission for `setting`, or returns nothing when build slots are off.
    #[inline]
    #[must_use]
    pub fn new(setting: BuildSlots, memory: u64, reserved: u64, slot: u64) -> Option<Self> {
        let sizing = super::sizing(
            setting,
            super::per_slot_scaled(memory, slot),
            super::per_slot_scaled(reserved, slot),
        )?;
        Some(Self {
            free: slot.saturating_add(reserved).saturating_add(HEADROOM),
            servers: sizing.count,
            slot,
        })
    }
}

impl Machine for SystemMachine {
    #[inline]
    fn age(&self, server: &Server) -> Option<Duration> {
        let started = server
            .output_base
            .as_ref()?
            .join("server")
            .join("server.starttime");
        let modified = fs::metadata(started).ok()?.modified().ok()?;
        SystemTime::now().duration_since(modified).ok()
    }

    #[inline]
    fn footprint(&self, server: &Server) -> u64 {
        SystemHost.server_footprint(server)
    }

    #[inline]
    fn idle(&self, server: &Server) -> Option<bool> {
        SystemHost.server_idle(server)
    }

    #[inline]
    fn mem_available(&self) -> Option<u64> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let text = fs::read_to_string("/proc/meminfo").ok()?;
        super::parse_mem_available(&text)
    }

    #[inline]
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }

    #[inline]
    fn pause(&self) -> Option<i32> {
        thread::sleep(POLL);
        dx_process::interrupted()
    }

    #[inline]
    fn servers(&self) -> Vec<Server> {
        SystemHost.servers()
    }

    #[inline]
    fn try_lock(&self, path: &Path) -> io::Result<Option<File>> {
        lease::try_lock_file(path, true)
    }
}

impl fmt::Debug for Wait<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Wait")
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

/// Waits until a new Bazel server fits in memory and under the server cap, then records it.
///
/// # Errors
///
/// Returns the signal number when a signal interrupts the wait.
#[inline]
pub fn admit(
    machine: &dyn Machine,
    dir: &Path,
    workspace: &Path,
    limits: Limits,
    wait: Wait<'_>,
    err: &mut dyn Write,
) -> Result<(), i32> {
    let Wait { limit, reap } = wait;
    if has_server(&machine.servers(), workspace) || fs::create_dir_all(dir).is_err() {
        return Ok(());
    }
    let start = machine.now();
    let expired = || {
        machine
            .now()
            .duration_since(start)
            .is_ok_and(|waited| waited >= limit)
    };
    let lock = loop {
        match machine.try_lock(&dir.join("admit.lock")) {
            Ok(Some(held)) => break Some(held),
            Ok(None) if expired() => break None,
            Ok(None) => {
                if let Some(signo) = machine.pause() {
                    return Err(signo);
                }
            }
            Err(_) => return Ok(()),
        }
    };
    let mut reaped = None;
    let mut told = false;
    loop {
        let servers = machine.servers();
        if has_server(&servers, workspace) {
            return Ok(());
        }
        let mut queued = pending(dir, machine.now(), &servers, workspace);
        let busy = servers
            .iter()
            .filter(|server| machine.idle(server) == Some(false))
            .count()
            .saturating_add(queued.len());
        let free = free_after_growth(machine, &servers, queued.len(), limits.slot);
        let fits = busy < limits.servers && free.is_none_or(|bytes| bytes >= limits.free);
        let alone = servers.is_empty() && queued.is_empty();
        if !(alone || fits) && reaped.is_none() {
            reaped = Some(reap());
            continue;
        }
        let gave_up = !(alone || fits) && expired();
        if gave_up {
            let message = gave_up_message(free, busy, limits.servers);
            let suffix = super::reaped_suffix(reaped.unwrap_or(0));
            dx_output::write_stderr(err, format_args!("dx: {message}{suffix}\n"));
        }
        if alone || fits || gave_up {
            if lock.is_some() {
                queued.push((seconds(machine.now()), workspace.to_path_buf()));
                let text = queued.iter().fold(String::new(), |mut lines, &(at, ref path)| {
                    writeln!(lines, "{at} {}", path.display()).unwrap_or_default();
                    lines
                });
                drop(dx_atomic_fs::write_atomic(
                    &record_path(dir),
                    text.as_bytes(),
                ));
            }
            return Ok(());
        }
        if !told {
            told = true;
            let message = wait_message(free, busy, limits.servers);
            let suffix = super::reaped_suffix(reaped.unwrap_or(0));
            dx_output::write_stderr(err, format_args!("dx: {message}{suffix}\n"));
        }
        if let Some(signo) = machine.pause() {
            return Err(signo);
        }
    }
}

/// Waits for room for a Bazel server in `workspace` under the settings the environment gives.
///
/// # Errors
///
/// Returns the signal number when a signal interrupts the wait.
#[inline]
pub fn admit_here(
    workspace: &Path,
    setting: BuildSlots,
    env_get: &dyn Fn(&str) -> Option<String>,
    err: &mut dyn Write,
) -> Result<(), i32> {
    let Some(host) = super::HostResources::detect() else {
        return Ok(());
    };
    let Some(gate) = super::Gate::from_args(workspace, env_get, false, &[], setting, host, &[])
    else {
        return Ok(());
    };
    let wait = defaults::env_string(env_get, defaults::DX_BUILD_SLOTS_WAIT_ENV)
        .and_then(|value| defaults::parse_wait(&value));
    gate.waiting_at_most(wait).admit(Duration::ZERO, err)
}

/// Reads the build-slot setting from the environment, which a CI run never uses.
#[inline]
#[must_use]
pub fn env_setting(env_get: &dyn Fn(&str) -> Option<String>, is_ci: bool) -> Option<BuildSlots> {
    if is_ci {
        return None;
    }
    let value = defaults::env_string(env_get, defaults::DX_BUILD_SLOTS_ENV)?;
    BuildSlots::parse(&value)
}

fn free_after_growth(
    machine: &dyn Machine,
    servers: &[Server],
    pending: usize,
    slot: u64,
) -> Option<u64> {
    let growth = servers
        .iter()
        .filter(|server| machine.age(server).is_some_and(|age| age < YOUNG))
        .map(|server| slot.saturating_sub(machine.footprint(server)))
        .fold(0u64, u64::saturating_add);
    let claimed = u64::try_from(pending)
        .unwrap_or(u64::MAX)
        .saturating_mul(slot);
    machine
        .mem_available()
        .map(|bytes| bytes.saturating_sub(growth).saturating_sub(claimed))
}

/// Words the line printed when admission gives up waiting and starts a server anyway.
#[inline]
#[must_use]
pub fn gave_up_message(free: Option<u64>, servers: usize, max: usize) -> String {
    format!(
        "starting a Bazel server without waiting longer for memory: {}",
        load(free, servers, max)
    )
}

fn has_server(servers: &[Server], workspace: &Path) -> bool {
    servers.iter().any(|server| {
        server
            .workspace
            .as_deref()
            .is_some_and(|dir| host::same_path(dir, workspace))
    })
}

fn load(free: Option<u64>, servers: usize, max: usize) -> String {
    let count = format!("{servers}/{max} servers");
    match free {
        Some(bytes) => {
            let tenths = bytes.checked_div(TENTH_GIB).unwrap_or_default();
            format!(
                "{}.{} GiB free, {count}",
                tenths.div_euclid(10),
                tenths.rem_euclid(10)
            )
        }
        None => count,
    }
}

fn pending(
    dir: &Path,
    now: SystemTime,
    servers: &[Server],
    workspace: &Path,
) -> Vec<(u64, PathBuf)> {
    let now_secs = seconds(now);
    let text = fs::read_to_string(record_path(dir)).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let (at, path) = line.split_once(' ')?;
            Some((at.parse::<u64>().ok()?, PathBuf::from(path)))
        })
        .filter(|&(at, ref path)| {
            now_secs.saturating_sub(at) < YOUNG.as_secs()
                && !host::same_path(path, workspace)
                && !has_server(servers, path)
        })
        .collect()
}

fn record_path(dir: &Path) -> PathBuf {
    dir.join("admitted")
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Words the line printed while admission waits for memory.
#[inline]
#[must_use]
pub fn wait_message(free: Option<u64>, servers: usize, max: usize) -> String {
    format!(
        "waiting for memory to start a Bazel server: {}",
        load(free, servers, max)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::{Cell, RefCell};
    use core::num::NonZeroUsize;

    const GIB: u64 = 1 << 30;

    const LIMITS: Limits = Limits {
        free: 5 * GIB,
        servers: 3,
        slot: 3 * GIB,
    };

    type Listed = Vec<(Server, u64)>;

    struct Fake {
        free: RefCell<Vec<Option<u64>>>,
        idle: RefCell<Vec<u32>>,
        locked: Cell<bool>,
        now: Cell<SystemTime>,
        pauses: Cell<usize>,
        servers: RefCell<Vec<Listed>>,
        stop_after: Option<usize>,
    }

    impl Fake {
        fn current<T>(steps: &RefCell<Vec<T>>) -> T
        where
            T: Clone,
        {
            steps.borrow().last().cloned().expect("a step")
        }

        fn new(steps: Vec<(Option<u64>, Listed)>) -> Self {
            let (free, servers) = steps.into_iter().rev().unzip();
            Self {
                free: RefCell::new(free),
                idle: RefCell::new(Vec::new()),
                locked: Cell::new(false),
                now: Cell::new(SystemTime::UNIX_EPOCH
                        .checked_add(Duration::from_secs(1_000_000))
                        .unwrap_or(SystemTime::UNIX_EPOCH)),
                pauses: Cell::new(0),
                servers: RefCell::new(servers),
                stop_after: None,
            }
        }
    }

    impl Machine for Fake {
        fn age(&self, server: &Server) -> Option<Duration> {
            Self::current(&self.servers)
                .into_iter()
                .find(|entry| entry.0.pid == server.pid)
                .map(|(_, age)| Duration::from_secs(age))
        }

        fn footprint(&self, server: &Server) -> u64 {
            server.rss_bytes
        }

        fn idle(&self, server: &Server) -> Option<bool> {
            Some(self.idle.borrow().contains(&server.pid))
        }

        fn mem_available(&self) -> Option<u64> {
            Self::current(&self.free)
        }

        fn now(&self) -> SystemTime {
            self.now.get()
        }

        fn pause(&self) -> Option<i32> {
            self.pauses.set(self.pauses.get().saturating_add(1));
            self.now.set(
                self.now
                    .get()
                    .checked_add(POLL)
                    .unwrap_or_else(|| self.now.get()),
            );
            if self.stop_after == Some(self.pauses.get()) {
                return Some(15i32);
            }
            let mut free = self.free.borrow_mut();
            if free.len() > 1 {
                let keep = free.len().saturating_sub(1);
                free.truncate(keep);
            }
            let mut servers = self.servers.borrow_mut();
            if servers.len() > 1 {
                let keep = servers.len().saturating_sub(1);
                servers.truncate(keep);
            }
            None
        }

        fn servers(&self) -> Vec<Server> {
            Self::current(&self.servers)
                .into_iter()
                .map(|(listed, _)| listed)
                .collect()
        }

        fn try_lock(&self, path: &Path) -> io::Result<Option<File>> {
            if self.locked.get() {
                return Ok(None);
            }
            File::create(path).map(Some)
        }
    }

    fn server(pid: u32, workspace: &str, rss: u64) -> Server {
        Server {
            pid,
            rss_bytes: rss,
            workspace: Some(PathBuf::from(workspace)),
            output_base: None,
            output_user_root: None,
        }
    }

    fn run(fake: &Fake, dir: &Path, workspace: &str) -> (Result<(), i32>, String) {
        run_for(fake, dir, workspace, Duration::from_secs(3600), &mut || 0usize)
    }

    fn run_for(
        fake: &Fake,
        dir: &Path,
        workspace: &str,
        limit: Duration,
        reap: &mut dyn FnMut() -> usize,
    ) -> (Result<(), i32>, String) {
        let mut err = Vec::new();
        let wait = Wait { limit, reap };
        let result = admit(fake, dir, Path::new(workspace), LIMITS, wait, &mut err);
        (result, String::from_utf8(err).unwrap())
    }

    fn old(pid: u32, workspace: &str) -> (Server, u64) {
        (server(pid, workspace, 3 * GIB), 3600)
    }

    #[test]
    fn limits_need_a_slot_the_nested_reserve_and_headroom_and_cap_servers() {
        let auto = Limits::new(BuildSlots::Auto, 32 * GIB, 6 * GIB, 3 * GIB).unwrap();
        assert_eq!(auto.free, 11 * GIB);
        let scaled = |bytes| super::super::per_slot_scaled(bytes, 3 * GIB);
        assert_eq!(
            auto.servers,
            super::super::slot_count(scaled(32 * GIB), scaled(6 * GIB))
        );
        let two = NonZeroUsize::new(2).unwrap();
        let capped = Limits::new(BuildSlots::Count(two), 32 * GIB, 0, 3 * GIB).unwrap();
        assert_eq!((capped.free, capped.servers), (5 * GIB, 2));
        assert_eq!(Limits::new(BuildSlots::Off, 32 * GIB, 0, 3 * GIB), None);
    }

    #[test]
    fn a_workspace_with_a_server_or_a_host_with_room_starts_at_once() {
        let scratch = dx_test_scratch::scratch("dx-admit-room-").unwrap();
        let dir = |name: &str| scratch.path().join(name);
        let own = Fake::new(vec![(Some(0), vec![old(1, "/w/a"), old(2, "/w/b")])]);
        assert_eq!(run(&own, &dir("own"), "/w/a"), (Ok(()), String::new()));
        let room = Fake::new(vec![(Some(9 * GIB), vec![old(1, "/w/b")])]);
        assert_eq!(run(&room, &dir("room"), "/w/a"), (Ok(()), String::new()));
        let alone = Fake::new(vec![(Some(GIB), Vec::new())]);
        assert_eq!(run(&alone, &dir("alone"), "/w/c"), (Ok(()), String::new()));
        let unknown = Fake::new(vec![(None, vec![old(1, "/w/b")])]);
        assert_eq!(
            run(&unknown, &dir("unknown"), "/w/d"),
            (Ok(()), String::new())
        );
        assert_eq!(own.pauses.get() + room.pauses.get() + alone.pauses.get(), 0);
    }

    #[test]
    fn low_memory_waits_with_one_line_until_memory_frees() {
        let scratch = dx_test_scratch::scratch("dx-admit-wait-").unwrap();
        let dir = scratch.path().join("slots");
        let fake = Fake::new(vec![
            (Some(4 * GIB), vec![old(1, "/w/b")]),
            (Some(4 * GIB), vec![old(1, "/w/b")]),
            (Some(6 * GIB), vec![old(1, "/w/b")]),
        ]);
        let (result, err) = run(&fake, &dir, "/w/a");
        assert_eq!(result, Ok(()));
        assert_eq!(
            err,
            "dx: waiting for memory to start a Bazel server: 4.0 GiB free, 1/3 servers\n"
        );
        assert_eq!(fake.pauses.get(), 2);
    }

    #[test]
    fn a_full_server_count_waits_even_with_memory_free() {
        let scratch = dx_test_scratch::scratch("dx-admit-count-").unwrap();
        let dir = scratch.path().join("slots");
        let full = vec![old(1, "/w/b"), old(2, "/w/c"), old(3, "/w/d")];
        let fake = Fake::new(vec![
            (Some(64 * GIB), full),
            (Some(64 * GIB), vec![old(1, "/w/b")]),
        ]);
        let (result, err) = run(&fake, &dir, "/w/a");
        assert_eq!(result, Ok(()));
        assert!(err.contains("64.0 GiB free, 3/3 servers"), "{err}");
        assert_eq!(fake.pauses.get(), 1);
    }

    #[test]
    fn young_servers_count_at_full_size() {
        let scratch = dx_test_scratch::scratch("dx-admit-young-").unwrap();
        let dir = scratch.path().join("slots");
        let young = (server(1, "/w/b", GIB), 30);
        let grown = (server(1, "/w/b", GIB), YOUNG.as_secs());
        let fake = Fake::new(vec![
            (Some(6 * GIB), vec![young]),
            (Some(6 * GIB), vec![grown]),
        ]);
        let (result, err) = run(&fake, &dir, "/w/a");
        assert_eq!(result, Ok(()));
        assert!(err.contains("4.0 GiB free, 1/3 servers"), "{err}");
        assert_eq!(fake.pauses.get(), 1);
    }

    #[test]
    fn a_recent_admission_counts_until_its_server_shows() {
        let scratch = dx_test_scratch::scratch("dx-admit-pending-").unwrap();
        let dir = scratch.path().join("slots");
        let first = Fake::new(vec![(Some(9 * GIB), vec![old(1, "/w/b")])]);
        assert_eq!(run(&first, &dir, "/w/a"), (Ok(()), String::new()));
        let second = Fake::new(vec![
            (Some(7 * GIB), vec![old(1, "/w/b")]),
            (Some(7 * GIB), vec![old(1, "/w/b"), old(2, "/w/a")]),
        ]);
        let (result, err) = run(&second, &dir, "/w/c");
        assert_eq!(result, Ok(()));
        assert!(err.contains("4.0 GiB free, 2/3 servers"), "{err}");
        assert_eq!(second.pauses.get(), 1);
        let record = fs::read_to_string(record_path(&dir)).unwrap();
        assert!(!record.contains("/w/a"), "{record}");
        assert!(record.contains("/w/c"), "{record}");
    }

    #[test]
    fn a_stop_signal_ends_the_wait() {
        let scratch = dx_test_scratch::scratch("dx-admit-stop-").unwrap();
        let dir = scratch.path().join("slots");
        let mut fake = Fake::new(vec![(Some(GIB), vec![old(1, "/w/b")])]);
        fake.stop_after = Some(3);
        assert_eq!(run(&fake, &dir, "/w/a").0, Err(15i32));
    }

    #[test]
    fn a_held_lock_holds_admission_back_until_the_wait_limit() {
        let scratch = dx_test_scratch::scratch("dx-admit-lock-").unwrap();
        let dir = scratch.path().join("slots");
        let mut fake = Fake::new(vec![(Some(64 * GIB), vec![old(1, "/w/b")])]);
        fake.locked.set(true);
        fake.stop_after = Some(2);
        assert_eq!(run(&fake, &dir, "/w/a"), (Err(15i32), String::new()));
        let waiting = Fake::new(vec![(Some(64 * GIB), vec![old(1, "/w/b")])]);
        waiting.locked.set(true);
        let (result, err) = run_for(&waiting, &dir, "/w/a", 3 * POLL, &mut || 0usize);
        assert_eq!((result, err.as_str()), (Ok(()), ""));
        assert_eq!(waiting.pauses.get(), 3);
        assert!(!record_path(&dir).exists(), "admitted without the lock");
    }

    #[test]
    fn idle_servers_do_not_count_against_the_server_cap() {
        let scratch = dx_test_scratch::scratch("dx-admit-idle-").unwrap();
        let dir = scratch.path().join("slots");
        let full = vec![old(1, "/w/b"), old(2, "/w/c"), old(3, "/w/d")];
        let fake = Fake::new(vec![(Some(64 * GIB), full)]);
        fake.idle.borrow_mut().extend([1, 2]);
        assert_eq!(run(&fake, &dir, "/w/a"), (Ok(()), String::new()));
        assert_eq!(fake.pauses.get(), 0);
    }

    #[test]
    fn idle_servers_are_reaped_once_before_any_wait() {
        let scratch = dx_test_scratch::scratch("dx-admit-reap-").unwrap();
        let dir = |name: &str| scratch.path().join(name);
        let tight = || vec![(Some(4 * GIB), vec![old(1, "/w/b"), old(2, "/w/c")])];
        let fake = Fake::new(tight());
        fake.idle.borrow_mut().push(2);
        let mut reaps = 0u32;
        let mut reap = || {
            reaps += 1u32;
            *fake.free.borrow_mut() = vec![Some(7 * GIB)];
            *fake.servers.borrow_mut() = vec![vec![old(1, "/w/b")]];
            1usize
        };
        let (result, err) = run_for(&fake, &dir("freed"), "/w/a", WAIT, &mut reap);
        assert_eq!((result, err.as_str()), (Ok(()), ""));
        assert_eq!((reaps, fake.pauses.get()), (1u32, 0usize));

        let mut stopping = Fake::new(tight());
        stopping.idle.borrow_mut().push(2);
        let mut stopping_reaps = 0u32;
        let mut stopping_reap = || {
            stopping_reaps += 1u32;
            0usize
        };
        stopping.stop_after = Some(3);
        let (stopped, stopped_err) =
            run_for(&stopping, &dir("full"), "/w/a", WAIT, &mut stopping_reap);
        assert_eq!(stopped, Err(15i32));
        assert_eq!(
            stopped_err,
            "dx: waiting for memory to start a Bazel server: 4.0 GiB free, 1/3 servers\n"
        );
        assert_eq!(stopping_reaps, 1u32, "one reap per admission");
    }

    #[test]
    fn the_wait_limit_starts_the_server_anyway_with_a_warning() {
        let scratch = dx_test_scratch::scratch("dx-admit-limit-").unwrap();
        let dir = |name: &str| scratch.path().join(name);
        let low = || Fake::new(vec![(Some(GIB), vec![old(1, "/w/b")])]);
        let fake = low();
        let (result, err) = run_for(&fake, &dir("short"), "/w/a", 5 * POLL, &mut || 2usize);
        assert_eq!(result, Ok(()));
        assert_eq!(
            err,
            "dx: waiting for memory to start a Bazel server: 1.0 GiB free, 1/3 servers; stopped 2 idle Bazel servers\n\
             dx: starting a Bazel server without waiting longer for memory: 1.0 GiB free, 1/3 servers; stopped 2 idle Bazel servers\n"
        );
        assert_eq!(fake.pauses.get(), 5);
        let record = fs::read_to_string(record_path(&dir("short"))).unwrap();
        assert!(record.contains("/w/a"), "{record}");

        let impatient = low();
        let (zero_result, zero_err) = run_for(
            &impatient,
            &dir("zero"),
            "/w/a",
            Duration::ZERO,
            &mut || 0usize,
        );
        assert_eq!(zero_result, Ok(()));
        assert_eq!(
            zero_err,
            "dx: starting a Bazel server without waiting longer for memory: 1.0 GiB free, 1/3 servers\n"
        );
        assert_eq!(impatient.pauses.get(), 0);
    }

    #[test]
    fn the_wait_line_names_free_memory_when_known() {
        assert_eq!(
            wait_message(Some(1_610_612_736), 2, 4),
            "waiting for memory to start a Bazel server: 1.5 GiB free, 2/4 servers"
        );
        assert_eq!(
            wait_message(None, 4, 4),
            "waiting for memory to start a Bazel server: 4/4 servers"
        );
    }
}
