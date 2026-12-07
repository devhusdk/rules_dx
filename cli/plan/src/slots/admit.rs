use core::time::Duration;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use dx_adopt::defaults::BuildSlots;
use dx_worktree::host::{self, Host as _, SYSTEM, Server};
use dx_worktree::pool::lease_for_dir;

pub(crate) const HEADROOM: u64 = 2 << 30;

pub(crate) const YOUNG: Duration = Duration::from_secs(180);

/// How long to wait for a slot before giving up.
pub const WAIT: Duration = Duration::from_secs(60);

const POLL: Duration = Duration::from_secs(2);

/// Slot sizing for one workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Memory that must stay available after a new server grows.
    pub free: u64,
    /// The heap of a new server.
    pub heap: u64,
    /// Whether nested Bazel servers are already in the reserve.
    pub nested: bool,
    /// Busy servers allowed.
    pub servers: usize,
    /// Memory of the host.
    pub total: u64,
    /// Memory the servers and actions share.
    pub usable: u64,
    /// Persistent worker memory of each server.
    pub workers: u64,
}

impl Limits {
    const fn lane(&self) -> u64 {
        self.heap.saturating_add(self.workers)
    }

    /// Sizes the slots from the setting and the memory of the host, or None when the setting leaves no room.
    /// `user_workers` is the worker memory limit the user sets, in bytes.
    #[must_use]
    #[inline]
    pub fn new(
        setting: BuildSlots,
        memory: u64,
        reserved: u64,
        lane_bytes: u64,
        user_workers: Option<u64>,
    ) -> Option<Self> {
        let sizing = super::sizing(setting, memory, reserved, lane_bytes)?;
        let heap = super::lane_heap(memory, lane_bytes);
        let workers = user_workers.unwrap_or_else(|| super::lane_workers(memory, lane_bytes));
        Some(Self {
            free: heap.saturating_add(workers).saturating_add(HEADROOM),
            heap,
            nested: reserved > 0,
            servers: sizing.count,
            total: memory,
            usable: super::usable_memory(memory, reserved),
            workers,
        })
    }
}

/// Host view used to decide slot admission.
pub trait Machine {
    /// Returns how long ago the server started, if known.
    fn age(&self, server: &Server) -> Option<Duration>;
    /// Returns the memory the server and its child processes hold.
    fn footprint(&self, server: &Server) -> u64;
    /// Returns whether the server is idle, if known.
    fn idle(&self, server: &Server) -> Option<bool>;
    /// Returns the memory available on the host, if known.
    fn mem_available(&self) -> Option<u64>;
    /// Returns the current time.
    fn now(&self) -> SystemTime;
    /// Waits a moment and returns the signal number if the process was interrupted.
    fn pause(&self) -> Option<i32>;
    /// Returns whether the server works in a `dx worktree` slot, where dx sets its worker limit.
    fn pooled(&self, server: &Server) -> bool;
    /// Returns the Bazel servers that run on the host.
    fn servers(&self) -> Vec<Server>;
    /// Tries to take the lock file without blocking, returning None when another process holds it.
    fn try_lock(&self, path: &Path) -> io::Result<Option<File>>;
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SystemMachine;

impl Machine for SystemMachine {
    fn age(&self, server: &Server) -> Option<Duration> {
        let started = server
            .output_base
            .as_ref()?
            .join("server")
            .join("server.starttime");
        let modified = std::fs::metadata(started).ok()?.modified().ok()?;
        SystemTime::now().duration_since(modified).ok()
    }

    fn footprint(&self, server: &Server) -> u64 {
        SYSTEM.server_footprint(server)
    }

    fn idle(&self, server: &Server) -> Option<bool> {
        SYSTEM.server_idle(server)
    }

    fn mem_available(&self) -> Option<u64> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        super::parse_mem_available(&text)
    }

    fn now(&self) -> SystemTime {
        SystemTime::now()
    }

    fn pause(&self) -> Option<i32> {
        use std::thread;
        thread::sleep(POLL);
        dx_process_core::interrupted()
    }

    fn pooled(&self, server: &Server) -> bool {
        server
            .workspace
            .as_deref()
            .is_some_and(|dir| lease_for_dir(dir).is_some())
    }

    fn servers(&self) -> Vec<Server> {
        SYSTEM.servers()
    }

    fn try_lock(&self, path: &Path) -> io::Result<Option<File>> {
        use dx_atomic_fs::lease;
        lease::try_lock_file(path, true)
    }
}

/// How a wait for a slot behaves.
pub struct Wait<'a> {
    /// Longest time to wait for a slot.
    pub limit: Duration,
    /// Reaps stale slots and returns how many were freed.
    pub reap: &'a mut dyn FnMut() -> usize,
}

#[must_use]
pub(crate) fn wait_message(free: Option<u64>, servers: usize, max: usize) -> String {
    format!(
        "waiting for memory to start a Bazel server: {}",
        load(free, servers, max)
    )
}

#[must_use]
pub(crate) fn gave_up_message(free: Option<u64>, servers: usize, max: usize) -> String {
    format!(
        "starting a Bazel server without waiting longer for memory: {}",
        load(free, servers, max)
    )
}

fn load(free: Option<u64>, servers: usize, max: usize) -> String {
    let servers = format!("{servers}/{max} servers");
    match free {
        Some(bytes) => {
            let tenths = bytes / ((1 << 30) / 10);
            format!("{}.{} GiB free, {servers}", tenths / 10, tenths % 10)
        }
        None => servers,
    }
}

fn has_server(servers: &[Server], workspace: &Path) -> bool {
    servers.iter().any(|server| {
        server
            .workspace
            .as_deref()
            .is_some_and(|dir| host::same_path(dir, workspace))
    })
}

fn record_path(dir: &Path) -> PathBuf {
    dir.join("admitted")
}

fn pending(
    dir: &Path,
    now: SystemTime,
    servers: &[Server],
    workspace: &Path,
) -> Vec<(u64, PathBuf)> {
    let now = seconds(now);
    let text = std::fs::read_to_string(record_path(dir)).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let (at, path) = line.split_once(' ')?;
            Some((at.parse::<u64>().ok()?, PathBuf::from(path)))
        })
        .filter(|entry| {
            let (at, path) = (&entry.0, &entry.1);
            now.saturating_sub(*at) < YOUNG.as_secs()
                && !host::same_path(path, workspace)
                && !has_server(servers, path)
        })
        .collect()
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

pub(crate) fn server_hold(machine: &dyn Machine, server: &Server, total: u64, workers: u64) -> u64 {
    let idle = machine.idle(server);
    let footprint = if idle == Some(true) {
        machine.footprint(server)
    } else {
        0
    };
    let limited = idle != Some(true) && machine.pooled(server);
    host::hold(server, total, idle, footprint).saturating_add(if limited { workers } else { 0 })
}

fn free_after_growth(
    machine: &dyn Machine,
    servers: &[Server],
    pending: usize,
    heap: u64,
) -> Option<u64> {
    let growth = servers
        .iter()
        .filter(|server| machine.age(server).is_some_and(|age| age < YOUNG))
        .map(|server| heap.saturating_sub(machine.footprint(server)))
        .fold(0u64, u64::saturating_add);
    let pending = u64::try_from(pending)
        .unwrap_or(u64::MAX)
        .saturating_mul(heap);
    machine
        .mem_available()
        .map(|bytes| bytes.saturating_sub(growth).saturating_sub(pending))
}

/// Admits a build slot, waiting up to the configured limit.
#[inline]
pub fn admit(
    machine: &dyn Machine,
    dir: &Path,
    workspace: &Path,
    limits: Limits,
    wait: Wait<'_>,
    err: &mut dyn Write,
) -> Result<(), i32> {
    if has_server(&machine.servers(), workspace) || std::fs::create_dir_all(dir).is_err() {
        return Ok(());
    }
    let start = machine.now();
    let expired = || {
        machine
            .now()
            .duration_since(start)
            .is_ok_and(|waited| waited >= wait.limit)
    };
    let lock = loop {
        match machine.try_lock(&dir.join("admit.lock")) {
            Ok(Some(lock)) => break Some(lock),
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
    let mut reaped_this_poll = false;
    let mut told = false;
    loop {
        let servers = machine.servers();
        if has_server(&servers, workspace) {
            return Ok(());
        }
        let mut pending = pending(dir, machine.now(), &servers, workspace);
        let counted: Vec<Server> = servers
            .iter()
            .filter(|server| !(limits.nested && host::nested(server)))
            .cloned()
            .collect();
        let busy = counted
            .iter()
            .filter(|server| machine.idle(server) == Some(false))
            .count()
            .saturating_add(pending.len());
        let free = free_after_growth(machine, &counted, pending.len(), limits.lane());
        let held = counted
            .iter()
            .map(|server| server_hold(machine, server, limits.total, limits.workers))
            .fold(0, u64::saturating_add)
            .saturating_add(
                limits
                    .lane()
                    .saturating_mul(u64::try_from(pending.len()).unwrap_or(u64::MAX)),
            );
        let fits = busy < limits.servers
            && held.saturating_add(limits.lane()).saturating_add(HEADROOM) <= limits.usable
            && free.is_none_or(|bytes| bytes >= limits.free);
        let alone = servers.is_empty() && pending.is_empty();
        if !(alone || fits || reaped_this_poll) {
            reaped_this_poll = true;
            reaped = Some(reaped.unwrap_or(0usize).saturating_add((wait.reap)()));
            continue;
        }
        let gave_up = !(alone || fits) && expired();
        if gave_up {
            let message = gave_up_message(free, busy, limits.servers);
            let reaped = super::reaped_suffix(reaped.unwrap_or(0));
            dx_output::write_stderr(err, format_args!("dx: {message}{reaped}\n"));
        }
        if alone || fits || gave_up {
            if lock.is_some() {
                pending.push((seconds(machine.now()), workspace.to_path_buf()));
                let text: String = pending
                    .iter()
                    .map(|entry| {
                        let (at, path) = (&entry.0, &entry.1);
                        format!("{at} {}\n", path.display())
                    })
                    .collect();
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
            let reaped = super::reaped_suffix(reaped.unwrap_or(0));
            dx_output::write_stderr(err, format_args!("dx: {message}{reaped}\n"));
        }
        if let Some(signo) = machine.pause() {
            return Err(signo);
        }
        reaped_this_poll = false;
    }
}

/// Reads the slot setting from the environment, or None in CI or when it is unset or invalid.
#[must_use]
#[inline]
pub fn env_setting(env_get: &dyn Fn(&str) -> Option<String>, is_ci: bool) -> Option<BuildSlots> {
    if is_ci {
        return None;
    }
    let value = dx_adopt::defaults::env_string(env_get, dx_adopt::defaults::DX_BUILD_SLOTS_ENV)?;
    BuildSlots::parse(&value)
}

/// Admits a slot for the given workspace.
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
    let Some(gate) = super::Gate::from_args(workspace, env_get, false, setting, host, &[]) else {
        return Ok(());
    };
    let wait = dx_adopt::defaults::env_string(env_get, dx_adopt::defaults::DX_BUILD_SLOTS_WAIT_ENV)
        .and_then(|value| dx_adopt::defaults::parse_wait(&value));
    gate.waiting_at_most(wait).admit(Duration::ZERO, err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::{Cell, RefCell};

    const GIB: u64 = 1 << 30;

    const LIMITS: Limits = Limits {
        free: 5 * GIB,
        heap: 3 * GIB,
        nested: false,
        servers: 3,
        total: 32 * GIB,
        usable: 40 * GIB,
        workers: 0,
    };

    type Listed = Vec<(Server, u64)>;

    struct Fake {
        free: RefCell<Vec<Option<u64>>>,
        idle: RefCell<Vec<u32>>,
        locked: Cell<bool>,
        now: Cell<SystemTime>,
        pauses: Cell<usize>,
        pooled: RefCell<Vec<u32>>,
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
                servers: RefCell::new(servers),
                now: Cell::new(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000)),
                pauses: Cell::new(0),
                pooled: RefCell::new(Vec::new()),
                stop_after: None,
                idle: RefCell::new(Vec::new()),
                locked: Cell::new(false),
            }
        }
    }

    impl Machine for Fake {
        fn age(&self, server: &Server) -> Option<Duration> {
            Self::current(&self.servers)
                .into_iter()
                .find(|entry| {
                    let listed = &entry.0;
                    listed.pid == server.pid
                })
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
            self.pauses.set(self.pauses.get() + 1);
            self.now.set(self.now.get() + POLL);
            if self.stop_after == Some(self.pauses.get()) {
                return Some(15);
            }
            let mut free = self.free.borrow_mut();
            if free.len() > 1 {
                free.pop();
            }
            let mut servers = self.servers.borrow_mut();
            if servers.len() > 1 {
                servers.pop();
            }
            None
        }

        fn pooled(&self, server: &Server) -> bool {
            self.pooled.borrow().contains(&server.pid)
        }

        fn servers(&self) -> Vec<Server> {
            Self::current(&self.servers)
                .into_iter()
                .map(|(server, _)| server)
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
        Server::new(pid, rss, Some(PathBuf::from(workspace)), None, None)
    }

    fn run(fake: &Fake, dir: &Path, workspace: &str) -> (Result<(), i32>, String) {
        run_for(fake, dir, workspace, Duration::from_secs(3600), &mut || 0)
    }

    fn run_for(
        fake: &Fake,
        dir: &Path,
        workspace: &str,
        limit: Duration,
        reap: &mut dyn FnMut() -> usize,
    ) -> (Result<(), i32>, String) {
        run_with(fake, dir, workspace, LIMITS, limit, reap)
    }

    fn run_with(
        fake: &Fake,
        dir: &Path,
        workspace: &str,
        limits: Limits,
        limit: Duration,
        reap: &mut dyn FnMut() -> usize,
    ) -> (Result<(), i32>, String) {
        let mut err = Vec::new();
        let wait = Wait { limit, reap };
        let result = admit(fake, dir, Path::new(workspace), limits, wait, &mut err);
        (result, String::from_utf8(err).unwrap())
    }

    fn capped(pid: u32, workspace: &str, heap: u64, root: Option<&str>) -> (Server, u64) {
        let mut listed = Server::new(
            pid,
            GIB,
            Some(PathBuf::from(workspace)),
            None,
            root.map(PathBuf::from),
        );
        listed.heap_ceiling = Some(host::Heap::Bytes(heap));
        (listed, 3600)
    }

    fn old(pid: u32, workspace: &str) -> (Server, u64) {
        (server(pid, workspace, 3 * GIB), 3600)
    }

    #[test]
    fn limits_follow_the_budget_and_the_setting() {
        use core::num;
        let lane = super::super::BYTES_PER_SLOT;
        let auto = Limits::new(BuildSlots::Auto, 30 * GIB, 6 * GIB, lane, None).unwrap();
        assert_eq!(
            (auto.servers, auto.heap, auto.workers, auto.free),
            (2, 5 * GIB, 1_792u64 << 20u32, 8_960u64 << 20u32)
        );
        assert_eq!((auto.usable, auto.nested), (20 * GIB + GIB / 4, true));
        let two = num::NonZeroUsize::new(2).unwrap();
        let count = Limits::new(BuildSlots::Count(two), 64 * GIB, 0, lane, None).unwrap();
        assert_eq!(
            (count.servers, count.heap, count.usable, count.nested),
            (2, 5 * GIB, 56 * GIB, false)
        );
        assert_eq!(count.workers, 1_638u64 << 20u32);
        let one = num::NonZeroUsize::new(1).unwrap();
        let single = Limits::new(BuildSlots::Count(one), 30 * GIB, 6 * GIB, lane, None).unwrap();
        assert_eq!((single.servers, single.heap), (1, auto.heap));
        assert_eq!(Limits::new(BuildSlots::Off, 32 * GIB, 0, lane, None), None);
        let user = Limits::new(BuildSlots::Auto, 30 * GIB, 6 * GIB, lane, Some(GIB)).unwrap();
        assert_eq!(
            (user.workers, user.free),
            (GIB, auto.free - auto.workers + GIB)
        );
    }

    #[test]
    fn busy_heaps_that_fill_the_budget_wait_even_with_memory_free() {
        let scratch = dx_test_scratch::scratch("dx-admit-budget-").unwrap();
        let dir = scratch.path().join("slots");
        let full = vec![
            capped(1, "/w/b", 18 * GIB, None),
            capped(2, "/w/c", 18 * GIB, None),
        ];
        let mut fake = Fake::new(vec![(Some(30 * GIB), full)]);
        fake.stop_after = Some(1);
        let (result, err) = run(&fake, &dir, "/w/a");
        assert_eq!(result, Err(15i32));
        assert!(err.contains("30.0 GiB free, 2/3 servers"), "{err}");
        let roomy = Limits {
            usable: 41 * GIB,
            ..LIMITS
        };
        let room = Fake::new(vec![(
            Some(30 * GIB),
            vec![
                capped(1, "/w/b", 18 * GIB, None),
                capped(2, "/w/c", 18 * GIB, None),
            ],
        )]);
        let fits = run_with(&room, &dir, "/w/d", roomy, WAIT, &mut || 0);
        assert_eq!(fits, (Ok(()), String::new()));
    }

    #[test]
    fn busy_pool_servers_and_the_new_one_hold_their_workers() {
        let scratch = dx_test_scratch::scratch("dx-admit-workers-").unwrap();
        let dir = |name: &str| scratch.path().join(name);
        let servers = || {
            vec![
                capped(1, "/w/b", 16 * GIB, None),
                capped(2, "/w/c", 16 * GIB, None),
            ]
        };
        let bare = Fake::new(vec![(Some(30 * GIB), servers())]);
        let fits = run_with(&bare, &dir("bare"), "/w/a", LIMITS, WAIT, &mut || 0);
        assert_eq!(fits, (Ok(()), String::new()));
        let working = Limits {
            workers: 2 * GIB,
            ..LIMITS
        };
        let outside = Fake::new(vec![(Some(30 * GIB), servers())]);
        let unpooled = run_with(&outside, &dir("outside"), "/w/a", working, WAIT, &mut || 0);
        assert_eq!(unpooled, (Ok(()), String::new()));
        let mut full = Fake::new(vec![(Some(30 * GIB), servers())]);
        full.pooled.borrow_mut().extend([1, 2]);
        full.stop_after = Some(1);
        let waits = run_with(&full, &dir("full"), "/w/a", working, WAIT, &mut || 0);
        assert_eq!(waits.0, Err(15i32));
        let idle = Fake::new(vec![(Some(30 * GIB), servers())]);
        idle.pooled.borrow_mut().extend([1, 2]);
        idle.idle.borrow_mut().push(2);
        let resting = run_with(&idle, &dir("idle"), "/w/a", working, WAIT, &mut || 0);
        assert_eq!(resting, (Ok(()), String::new()));
    }

    #[test]
    fn a_small_host_admits_beside_an_idle_server_at_once() {
        let scratch = dx_test_scratch::scratch("dx-admit-small-").unwrap();
        let dir = scratch.path().join("slots");
        let limits = Limits::new(
            BuildSlots::Auto,
            16 * GIB,
            0,
            super::super::BYTES_PER_SLOT,
            None,
        )
        .expect("limits");
        for pooled in [false, true] {
            let resting = (server(1, "/w/b", GIB), 3600);
            let mut fake = Fake::new(vec![(Some(14 * GIB), vec![resting])]);
            fake.idle.borrow_mut().push(1);
            if pooled {
                fake.pooled.borrow_mut().push(1);
            }
            fake.stop_after = Some(1);
            let admitted = run_with(&fake, &dir, "/w/a", limits, WAIT, &mut || 0);
            assert_eq!(admitted, (Ok(()), String::new()), "pooled {pooled}");
            assert_eq!(fake.pauses.get(), 0, "pooled {pooled}");
        }
    }

    #[test]
    fn an_idle_server_holds_only_its_footprint() {
        let scratch = dx_test_scratch::scratch("dx-admit-hold-").unwrap();
        let dir = scratch.path().join("slots");
        let full = vec![
            capped(1, "/w/b", 18 * GIB, None),
            capped(2, "/w/c", 18 * GIB, None),
        ];
        let fake = Fake::new(vec![(Some(30 * GIB), full)]);
        fake.idle.borrow_mut().push(2);
        assert_eq!(run(&fake, &dir, "/w/a"), (Ok(()), String::new()));
    }

    #[test]
    fn nested_servers_count_once_in_the_reserve() {
        let scratch = dx_test_scratch::scratch("dx-admit-nested-").unwrap();
        let dir = |name: &str| scratch.path().join(name);
        let root = "/c/_bazel_u/abc/execroot/_main/_tmp/f00/nested/u";
        let servers = || {
            vec![
                capped(1, "/w/b", 18 * GIB, None),
                capped(2, "/t/x", 18 * GIB, Some(root)),
                capped(3, "/t/y", 18 * GIB, Some(root)),
            ]
        };
        let nested = Limits {
            nested: true,
            ..LIMITS
        };
        let skip = Fake::new(vec![(Some(30 * GIB), servers())]);
        let skipped = run_with(&skip, &dir("skip"), "/w/a", nested, WAIT, &mut || 0);
        assert_eq!(skipped, (Ok(()), String::new()));
        let mut count = Fake::new(vec![(Some(30 * GIB), servers())]);
        count.stop_after = Some(1);
        let counted = run_with(&count, &dir("count"), "/w/a", LIMITS, WAIT, &mut || 0);
        assert_eq!(counted.0, Err(15i32));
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
        let record = std::fs::read_to_string(record_path(&dir)).unwrap();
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
        let fake = Fake::new(vec![(Some(64 * GIB), vec![old(1, "/w/b")])]);
        fake.locked.set(true);
        let (result, err) = run_for(&fake, &dir, "/w/a", 3 * POLL, &mut || 0);
        assert_eq!((result, err.as_str()), (Ok(()), ""));
        assert_eq!(fake.pauses.get(), 3);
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
    fn idle_servers_are_reaped_before_each_wait() {
        let scratch = dx_test_scratch::scratch("dx-admit-reap-").unwrap();
        let dir = |name: &str| scratch.path().join(name);
        let tight = || vec![(Some(4 * GIB), vec![old(1, "/w/b"), old(2, "/w/c")])];
        let fake = Fake::new(tight());
        fake.idle.borrow_mut().push(2);
        let mut reaps = 0i32;
        let mut reap = || {
            reaps += 1i32;
            *fake.free.borrow_mut() = vec![Some(7 * GIB)];
            *fake.servers.borrow_mut() = vec![vec![old(1, "/w/b")]];
            1
        };
        let (result, err) = run_for(&fake, &dir("freed"), "/w/a", WAIT, &mut reap);
        assert_eq!((result, err.as_str()), (Ok(()), ""));
        assert_eq!((reaps, fake.pauses.get()), (1i32, 0));

        let mut fake = Fake::new(tight());
        fake.idle.borrow_mut().push(2);
        let mut reaps = 0i32;
        let mut reap = || {
            reaps += 1i32;
            0
        };
        fake.stop_after = Some(3);
        let (result, err) = run_for(&fake, &dir("full"), "/w/a", WAIT, &mut reap);
        assert_eq!(result, Err(15i32));
        assert_eq!(
            err,
            "dx: waiting for memory to start a Bazel server: 4.0 GiB free, 1/3 servers\n"
        );
        assert_eq!(reaps, 3i32, "one reap per poll");
    }

    #[test]
    fn a_server_that_turns_idle_while_waiting_is_reaped_then() {
        let scratch = dx_test_scratch::scratch("dx-admit-reap-later-").unwrap();
        let dir = scratch.path().join("slots");
        let fake = Fake::new(vec![(Some(4 * GIB), vec![old(1, "/w/b"), old(2, "/w/c")])]);
        let reaps = Cell::new(0usize);
        let mut reap = || {
            reaps.set(reaps.get().saturating_add(1));
            if fake.pauses.get() < 2 {
                return 0;
            }
            *fake.free.borrow_mut() = vec![Some(7 * GIB)];
            *fake.servers.borrow_mut() = vec![vec![old(1, "/w/b")]];
            1
        };
        let (result, err) = run_for(&fake, &dir, "/w/a", WAIT, &mut reap);
        assert_eq!(result, Ok(()));
        assert_eq!(
            err,
            "dx: waiting for memory to start a Bazel server: 4.0 GiB free, 2/3 servers\n"
        );
        assert_eq!((reaps.get(), fake.pauses.get()), (3usize, 2usize));
    }

    #[test]
    fn the_wait_limit_starts_the_server_anyway_with_a_warning() {
        let scratch = dx_test_scratch::scratch("dx-admit-limit-").unwrap();
        let dir = |name: &str| scratch.path().join(name);
        let low = || Fake::new(vec![(Some(GIB), vec![old(1, "/w/b")])]);
        let fake = low();
        let (result, err) = run_for(&fake, &dir("short"), "/w/a", 5 * POLL, &mut || 2);
        assert_eq!(result, Ok(()));
        assert_eq!(
            err,
            "dx: waiting for memory to start a Bazel server: 1.0 GiB free, 1/3 servers; stopped 2 idle Bazel servers\n\
             dx: starting a Bazel server without waiting longer for memory: 1.0 GiB free, 1/3 servers; stopped 12 idle Bazel servers\n"
        );
        assert_eq!(fake.pauses.get(), 5);
        let record = std::fs::read_to_string(record_path(&dir("short"))).unwrap();
        assert!(record.contains("/w/a"), "{record}");

        let fake = low();
        let (result, err) = run_for(&fake, &dir("zero"), "/w/a", Duration::ZERO, &mut || 0);
        assert_eq!(result, Ok(()));
        assert_eq!(
            err,
            "dx: starting a Bazel server without waiting longer for memory: 1.0 GiB free, 1/3 servers\n"
        );
        assert_eq!(fake.pauses.get(), 0);
    }

    #[test]
    fn the_wait_line_names_free_memory_when_known() {
        assert_eq!(
            wait_message(Some(3 * GIB / 2), 2, 4),
            "waiting for memory to start a Bazel server: 1.5 GiB free, 2/4 servers"
        );
        assert_eq!(
            wait_message(None, 4, 4),
            "waiting for memory to start a Bazel server: 4/4 servers"
        );
    }
}
