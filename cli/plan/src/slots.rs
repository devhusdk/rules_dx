/// The admit module.
pub mod admit;

/// The pressure module.
pub mod pressure;

use alloc::collections::BTreeSet;
use alloc::sync::Arc;
use core::cell::RefCell;
use core::ops::Range;
use core::time::Duration;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime};

use crate::args::Command;
use crate::args::tokenizer;
use core::cell;
use core::cell::Cell;
use core::error;
use core::fmt;
use core::iter;
use core::mem;
use core::num::NonZeroUsize;
use dx_adopt::defaults::BuildSlots;
use dx_atomic_fs::lease;
use dx_output::lifecycle;
use dx_path::nested_bazel;
use dx_process::rc;
pub use dx_process::slot_pool::{
    BYTES_PER_NESTED_BAZEL, BYTES_PER_SLOT, Lane, MAX_SLOTS, available_memory, cgroup_limit_in,
    lock_slot, parse_cgroup_limit, parse_meminfo, slot_budget, slot_count, slot_heap_gib,
    slot_path, slots_dir, usable_memory,
};
use dx_worktree::host::{self, Host, SYSTEM, Server};
use dx_worktree::pool::lease_for_dir;
use dx_worktree::reap;
use std::env;
use std::fs;
use std::thread;

use pressure::{HostPressure, NoSignal, PRESSURE_WAIT, Pressure, PressurePause};

/// The waiting for build slot code.
pub const WAITING_FOR_BUILD_SLOT_CODE: &str = "waiting_for_build_slot";
/// The build slot skipped code.
pub const BUILD_SLOT_SKIPPED_CODE: &str = "build_slot_skipped";
/// The slots busy code.
pub const SLOTS_BUSY_CODE: &str = "slots_busy";
/// The build slots disabled code.
pub const BUILD_SLOTS_DISABLED_CODE: &str = "build_slots_disabled";
/// The disk low code.
pub const DISK_LOW_CODE: &str = "disk_low";

pub(crate) const SLOT_MAX_IDLE_SECS: u64 = 900;

pub(crate) const SLOT_MEMORY_ENV: &str = "DX_BUILD_SLOT_MEMORY";

/// The slot env var.
pub const SLOT_ENV_VAR: &str = "DX_BUILD_SLOT";

pub(crate) const SHARE_ENV_VAR: &str = "DX_BUILD_SHARE";

/// The bazel test env var.
pub const BAZEL_TEST_ENV_VAR: &str = "BAZEL_TEST";

const POLL: Duration = Duration::from_millis(200);

const STALE: Duration = Duration::from_secs(30);

const REAP_MIN_IDLE: Duration = Duration::from_mins(2);

const LOW_AVAILABLE: u64 = 3 << 30;

thread_local! {
    static GATE: RefCell<Option<Gate>> = const { RefCell::new(None) };
}

#[cfg(test)]
const SETTLE_LIMIT: Duration = Duration::from_secs(5);

#[derive(Debug)]
/// The slot type.
pub struct Slot {
    _file: File,
    holder: PathBuf,
    /// The index.
    pub index: usize,
    reserve: Vec<File>,
    sizing: Option<Arc<ShareSizing>>,
    token: Option<dx_process::rc::ShareToken>,
}

#[derive(Debug)]
struct ShareSizing {
    dir: PathBuf,
    indices: Vec<usize>,
    own: usize,
    resources: Resources,
    scanned: Arc<OnceLock<Vec<Hold>>>,
    workspace: PathBuf,
}

impl ShareSizing {
    fn share(&self) -> dx_process::rc::LocalShare {
        let others = held_lanes(&self.dir, self.indices.iter().copied(), self.own);
        let Resources {
            cpus,
            lane,
            memory,
            reserved,
            scan,
            workers,
        } = self.resources;
        let scanned = self
            .scanned
            .get_or_init(|| scan(memory, reserved > 0, workers));
        local_share(
            cpus,
            usable_memory(memory, reserved),
            lane_holds(scanned, &self.workspace, &others, lane),
            others.len().saturating_add(1),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hold {
    pub bytes: u64,
    pub workspace: Option<PathBuf>,
}

impl Slot {
    #[must_use]
    /// Share.
    #[inline]
    pub fn share(&self) -> Option<dx_process::rc::LocalShare> {
        self.sizing.as_ref().map(|sizing| sizing.share())
    }
}

impl Drop for Slot {
    #[inline]
    fn drop(&mut self) {
        if let Some(token) = self.token.take() {
            dx_process::rc::clear_share_source(token);
        }
        dx_atomic_fs::discard_file(&self.holder);
    }
}

/// The slot env type.
pub struct SlotEnv<'a> {
    inner: &'a dyn dx_process::Runner,
    sizing: Option<Arc<ShareSizing>>,
}

impl SlotEnv<'_> {
    fn share_env(&self) -> Option<String> {
        self.sizing.as_ref().map(|sizing| sizing.share().to_env())
    }
}

impl Slot {
    /// Runner.
    #[inline]
    pub fn runner<'a>(&'a self, inner: &'a dyn dx_process::Runner) -> SlotEnv<'a> {
        SlotEnv {
            inner,
            sizing: self.sizing.clone(),
        }
    }
}

impl dx_process::Runner for SlotEnv<'_> {
    #[inline]
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    #[inline]
    fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
        self.inner.pinned_tool(var)
    }

    #[inline]
    fn run(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        let share = self.share_env();
        self.inner.run(argv, cwd, &slot_env(env, share.as_deref()))
    }

    #[inline]
    fn run_app(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: Option<&dyn Fn() -> bool>,
        held: &[&File],
    ) -> io::Result<Option<dx_process::ChildStatus>> {
        let share = self.share_env();
        self.inner
            .run_app(argv, cwd, &slot_env(env, share.as_deref()), withdraw, held)
    }

    #[inline]
    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        self.inner.run_hermetic(argv, cwd, env)
    }

    #[inline]
    fn run_watched(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        watch: &dyn Fn(),
    ) -> io::Result<dx_process::ChildStatus> {
        let share = self.share_env();
        self.inner
            .run_watched(argv, cwd, &slot_env(env, share.as_deref()), watch)
    }

    #[inline]
    fn run_withdrawable(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: &dyn Fn() -> bool,
    ) -> io::Result<Option<dx_process::ChildStatus>> {
        let share = self.share_env();
        self.inner
            .run_withdrawable(argv, cwd, &slot_env(env, share.as_deref()), withdraw)
    }

    #[inline]
    fn tool_version(&self, path: &Path) -> Option<String> {
        self.inner.tool_version(path)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sizing {
    pub count: usize,
    pub pool: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The share report type.
pub struct ShareReport {
    /// The count.
    pub count: usize,
    /// The held.
    pub held: usize,
    /// The next.
    pub next: dx_process::rc::LocalShare,
}

struct Ticket {
    file: Option<File>,
    number: u64,
    path: PathBuf,
}

impl Ticket {
    fn leave(&mut self, between: impl FnOnce()) {
        if let Some(file) = self.file.take() {
            dx_atomic_fs::discard_file(want_path(&self.path));
            dx_atomic_fs::discard_file(label_path(&self.path));
            between();
            dx_atomic_fs::discard_file(&self.path);
            drop(file);
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.leave(|| {});
    }
}

impl Ticket {
    fn ahead(&self, dir: &Path) -> (usize, Vec<Range<usize>>) {
        if let Some(ref file) = self.file {
            drop(file.set_modified(SystemTime::now()));
        }
        let mut count = 0;
        let mut forbidden: Vec<Range<usize>> = Vec::new();
        for (number, path) in tickets(dir) {
            if number >= self.number || !waiting(&path) {
                continue;
            }
            count += 1;
            let want = Want::read(&want_path(&path));
            forbidden.push(want.reserve.clone());
            if want.ready(dir) {
                forbidden.push(want.base.clone());
            }
        }
        (count, forbidden)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Want {
    base: Range<usize>,
    reserve: Range<usize>,
}

impl Want {
    const fn everything() -> Self {
        Self {
            base: 0..usize::MAX,
            reserve: 0..usize::MAX,
        }
    }

    fn of(layout: &Layout) -> Self {
        Self {
            base: 0..layout.count,
            reserve: layout.reserve.clone(),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let range = |value: &str| -> Option<Range<usize>> {
            let (start, end) = value.split_once("..")?;
            Some(start.parse().ok()?..end.parse().ok()?)
        };
        let (mut base, mut reserve) = (None, None);
        for field in text.split_whitespace() {
            let (key, value) = field.split_once('=')?;
            match key {
                "base" => base = range(value),
                "reserve" => reserve = range(value),
                _ => return None,
            }
        }
        Some(Self {
            base: base?,
            reserve: reserve?,
        })
    }

    fn read(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| Self::parse(&text))
            .unwrap_or_else(Self::everything)
    }

    fn ready(&self, dir: &Path) -> bool {
        self.reserve.end < usize::MAX
            && self
                .reserve
                .clone()
                .all(|index| !matches!(lock_slot(&slot_path(dir, index), true), Ok(None)))
    }

    fn render(&self) -> String {
        let range = |item: &Range<usize>| format!("{}..{}", item.start, item.end);
        format!(
            "base={} reserve={}\n",
            range(&self.base),
            range(&self.reserve)
        )
    }
}

#[derive(Clone, Debug)]
struct Layout {
    count: usize,
    reserve: Range<usize>,
}

impl Layout {
    fn counted(&self) -> impl Iterator<Item = usize> {
        0..self.count
    }

    fn named(&self) -> impl Iterator<Item = usize> {
        0..self.reserve.end.max(self.count)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The wait reason enum.
pub enum WaitReason {
    /// The held variant.
    Held,
    /// The pressure variant.
    Pressure,
}

impl WaitReason {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Held => "held",
            Self::Pressure => "pressure",
        }
    }
}

struct Admission<'a> {
    deadline: Option<Instant>,
    now: &'a dyn Fn() -> Instant,
    pause: PressurePause,
    pressure: Option<&'a dyn Pressure>,
}

impl Admission<'static> {
    fn none() -> Self {
        Admission {
            pressure: None,
            pause: PressurePause::new(PRESSURE_WAIT),
            now: &Instant::now,
            deadline: None,
        }
    }
}

struct Reading<'a> {
    pressure: Option<&'a dyn Pressure>,
    #[expect(
        clippy::option_option,
        reason = "the outer option is whether the probe ran, the inner whether it found pressure"
    )]
    value: cell::Cell<Option<Option<bool>>>,
}

impl<'a> Reading<'a> {
    fn get(&self) -> Option<bool> {
        if let Some(value) = self.value.get() {
            return value;
        }
        let value = self.pressure.and_then(Pressure::high);
        self.value.set(Some(value));
        value
    }

    fn new(pressure: Option<&'a dyn Pressure>) -> Self {
        Self {
            pressure,
            value: Cell::new(None),
        }
    }
}

#[derive(Debug)]
struct Busy(String);

impl fmt::Display for Busy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl error::Error for Busy {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The stop enum.
pub enum Stop {
    /// The busy variant.
    Busy(
        /// The busy value.
        String,
    ),
    /// The signal variant.
    Signal(
        /// The signal value.
        i32,
    ),
}

#[derive(Clone, Debug)]
/// The gate type.
pub struct Gate {
    admission: Option<(PathBuf, admit::Limits)>,
    clock: Clock,
    count: usize,
    dir: PathBuf,
    json: bool,
    label: String,
    pool: usize,
    pressure: Arc<dyn Pressure>,
    reaper: Option<Reaper>,
    reclaimer: Option<Reclaimer>,
    resources: Option<Resources>,
    scanned: Arc<OnceLock<Vec<Hold>>>,
    skipped: Arc<Mutex<BTreeSet<PathBuf>>>,
    slot_bytes: u64,
    wait: Option<Duration>,
    warm: Option<Warmth>,
}

#[derive(Clone)]
struct Clock(Arc<dyn Fn() -> Instant + Send + Sync>);

impl fmt::Debug for Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Clock")
    }
}

#[derive(Clone)]
#[expect(clippy::type_complexity, reason = "the type is spelled out once")]
struct Reaper(Arc<dyn Fn(&[PathBuf], u64) -> usize + Send + Sync>);

impl fmt::Debug for Reaper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Reaper")
    }
}

#[derive(Clone)]
struct Reclaimer(Arc<dyn Fn() -> Option<String> + Send + Sync>);

impl fmt::Debug for Reclaimer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Reclaimer")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The host resources type.
pub struct HostResources {
    /// The cpus.
    pub cpus: u64,
    /// The memory.
    pub memory: u64,
}

impl HostResources {
    #[must_use]
    /// Detect.
    #[inline]
    pub fn detect() -> Option<Self> {
        let memory = available_memory()?;
        let cpus = thread::available_parallelism().map_or(1, NonZeroUsize::get);
        Some(Self {
            memory,
            cpus: u64::try_from(cpus).unwrap_or(1),
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct Resources {
    cpus: u64,
    lane: u64,
    memory: u64,
    reserved: u64,
    scan: fn(u64, bool, u64) -> Vec<Hold>,
    workers: u64,
}

impl Gate {
    fn admit(&self, waited: Duration, err: &mut dyn Write) -> Result<(), i32> {
        let Some(admission) = self.admission.as_ref() else {
            return Ok(());
        };
        let (workspace, limits) = (&admission.0, &admission.1);
        let layout = self.layout();
        let wait = admit::Wait {
            limit: self
                .wait
                .map_or(admit::WAIT, |wait| wait.saturating_sub(waited)),
            reap: &mut || self.reap(&layout).unwrap_or(0),
        };
        admit::admit(
            &admit::SystemMachine,
            &self.dir,
            workspace,
            *limits,
            wait,
            err,
        )
    }

    fn from_args(
        workspace: &Path,
        env_get: &dyn Fn(&str) -> Option<String>,
        json: bool,
        setting: BuildSlots,
        host: HostResources,
        args: &[OsString],
    ) -> Option<Self> {
        let set = |name: &str| env_get(name).is_some_and(|value| !value.is_empty());
        if set(SLOT_ENV_VAR) || set(BAZEL_TEST_ENV_VAR) {
            return None;
        }
        if setting == BuildSlots::Off {
            return None;
        }
        let dir = slots_dir(env_get)?;
        let HostResources { memory, cpus } = host;
        let reserved = nested_reserve(workspace, env_get);
        let per_slot = slot_bytes(env_get);
        let Sizing { count, pool } = sizing(setting, memory, cpus, reserved, per_slot)?;
        let read = rc::read_file;
        let read_user_rc =
            dx_process::rc::BazelRcPolicy::from_env(env_get, workspace, &read).read_user_rc;
        let startup = own_startup_options(args);
        let paths = rc::sections::startup_output_paths(
            env_get,
            workspace,
            &read,
            read_user_rc,
            startup.as_deref().unwrap_or_default(),
        );
        let default_roots = host::default_output_roots(env_get);
        let roots = reap_roots(&default_roots, &paths);
        let warm = startup.map(|startup_options| Warmth {
            workspace: workspace.to_path_buf(),
            startup_options,
            output_user_root: paths.output_user_root.clone(),
            output_base: paths.output_base.clone(),
            default_roots,
        });
        let reclaim_in = workspace.to_path_buf();
        let admission = admit::Limits::new(setting, memory, cpus, reserved, per_slot)
            .map(|limits| (workspace.to_path_buf(), limits));
        let lane = lane_hold(memory, cpus, per_slot);
        Some(Self {
            admission,
            resources: Some(Resources {
                cpus,
                lane,
                memory,
                reserved,
                scan: live_holds,
                workers: lane_workers(memory, cpus, per_slot),
            }),
            warm,
            ..Self::new(dir, count, workspace.display().to_string(), json)
                .reserving(pool)
                .slot_memory(lane)
                .with_pressure(Arc::new(HostPressure::new(LOW_AVAILABLE)))
                .reclaiming(move || dx_worktree::reclaim_for_build(&reclaim_in))
                .reaping(move |workspaces, target| {
                    let keep = reap::Keep::new(roots.clone(), workspaces.to_vec());
                    reap::idle(&SYSTEM, &keep, target, REAP_MIN_IDLE.as_secs()).servers
                })
        })
    }

    /// Builds from env.
    #[inline]
    pub fn from_env(
        workspace: &Path,
        env_get: &dyn Fn(&str) -> Option<String>,
        json: bool,
        setting: BuildSlots,
    ) -> Option<Self> {
        let args: Vec<OsString> = env::args_os().skip(1).collect();
        let host = HostResources::detect()?;
        Self::from_args(workspace, env_get, json, setting, host, &args)
    }

    /// Hold.
    #[inline]
    pub fn hold(
        &self,
        command: Command,
        err: &mut dyn Write,
        events: &mut dyn Write,
    ) -> Result<Option<Slot>, Stop> {
        if !needs_slot(command) {
            return Ok(None);
        }
        self.take(command, err, events)
    }

    const fn layout(&self) -> Layout {
        Layout {
            count: self.count,
            reserve: self.count..self.pool,
        }
    }

    /// Creates a new value.
    #[inline]
    pub fn new(dir: PathBuf, count: usize, label: String, json: bool) -> Self {
        Self {
            dir,
            count,
            pool: count,
            pressure: Arc::new(NoSignal),
            clock: Clock(Arc::new(Instant::now)),
            label,
            json,
            warm: None,
            skipped: Arc::default(),
            resources: None,
            scanned: Arc::default(),
            reclaimer: None,
            reaper: None,
            wait: None,
            slot_bytes: BYTES_PER_SLOT,
            admission: None,
        }
    }

    fn reap(&self, layout: &Layout) -> Option<usize> {
        let reaper = self.reaper.as_ref()?;
        if fs::create_dir_all(&self.dir).is_err() {
            return Some(0);
        }
        let Ok(Some(_lock)) = lease::try_lock_file(&self.dir.join("reap.lock"), true) else {
            return Some(0);
        };
        let keep = kept_workspaces(&self.dir, layout.named(), &self.label);
        Some((reaper.0)(&keep, self.slot_bytes))
    }

    #[must_use]
    /// Reaping.
    #[inline]
    pub fn reaping(self, reap: impl Fn(&[PathBuf], u64) -> usize + Send + Sync + 'static) -> Self {
        Self {
            reaper: Some(Reaper(Arc::new(reap))),
            ..self
        }
    }

    fn reclaim(&self, command: Command, err: &mut dyn Write, events: &mut dyn Write) {
        let Some(message) = self
            .reclaimer
            .as_ref()
            .and_then(|reclaimer| (reclaimer.0)())
        else {
            return;
        };
        dx_output::write_stderr(err, format_args!("dx: {message}\n"));
        if self.json {
            notice(
                events,
                command,
                dx_output::NoticeEvent::warning(DISK_LOW_CODE, message),
            );
        }
    }

    #[must_use]
    /// Reclaiming.
    #[inline]
    pub fn reclaiming(self, reclaim: impl Fn() -> Option<String> + Send + Sync + 'static) -> Self {
        Self {
            reclaimer: Some(Reclaimer(Arc::new(reclaim))),
            ..self
        }
    }

    #[must_use]
    /// Reserving.
    #[inline]
    pub fn reserving(self, pool: usize) -> Self {
        Self {
            pool: pool.max(self.count),
            ..self
        }
    }

    #[must_use]
    /// Sharing.
    #[inline]
    pub fn sharing(self, cpus: u64, memory: u64, reserved: u64) -> Self {
        Self {
            resources: Some(Resources {
                cpus,
                lane: 0,
                memory,
                reserved,
                scan: |_, _, _| Vec::new(),
                workers: 0,
            }),
            ..self
        }
    }

    #[must_use]
    /// Slot memory.
    #[inline]
    pub fn slot_memory(self, bytes: u64) -> Self {
        Self {
            slot_bytes: bytes,
            ..self
        }
    }

    /// Take.
    #[inline]
    pub fn take(
        &self,
        command: Command,
        err: &mut dyn Write,
        events: &mut dyn Write,
    ) -> Result<Option<Slot>, Stop> {
        self.take_warming(command, err, events, self.warm.clone())
    }

    fn take_warming<W: Warm>(
        &self,
        command: Command,
        err: &mut dyn Write,
        events: &mut dyn Write,
        warm: Option<W>,
    ) -> Result<Option<Slot>, Stop> {
        let json = self.json;
        let started = (self.clock.0)();
        let mut keep = warm.map(KeepWarm::new);
        let out = RefCell::new((err, events));
        let layout = self.layout();
        let admission = Admission {
            pressure: Some(&*self.pressure),
            pause: PressurePause::new(PRESSURE_WAIT),
            now: &*self.clock.0,
            deadline: self
                .wait
                .and_then(|wait| (self.clock.0)().checked_add(wait)),
        };
        let result = acquire_reserving(
            &self.dir,
            &layout,
            admission,
            &self.label,
            &mut |holder: &str, reason: WaitReason| {
                let reaped = self.reap(&layout);
                let &mut (ref mut err, ref mut events) = &mut *out.borrow_mut();
                let message = format!(
                    "{}{}",
                    wait_message(holder),
                    reaped_suffix(reaped.unwrap_or(0))
                );
                dx_output::write_stderr(&mut **err, format_args!("dx: {message}\n"));
                if json {
                    let mut event = notice_event(
                        command,
                        dx_output::NoticeEvent::info(WAITING_FOR_BUILD_SLOT_CODE, message),
                    );
                    if let Some(map) = event.as_object_mut() {
                        if let Some(reaped) = reaped {
                            map.insert("reaped_servers".to_owned(), reaped.into());
                        }
                        map.insert("reason".to_owned(), reason.as_str().into());
                    }
                    write_notice(&mut **events, &event);
                }
            },
            &mut || {
                if let Some(keep) = keep.as_mut() {
                    keep.tick(Instant::now());
                }
            },
            &mut |path: &Path, error: &io::Error| {
                let first = self
                    .skipped
                    .lock()
                    .is_ok_and(|mut seen| seen.insert(path.to_path_buf()));
                if !first {
                    return;
                }
                let &mut (ref mut err, ref mut events) = &mut *out.borrow_mut();
                let message = format!("skipped build slot {}: {error}", path.display());
                dx_output::write_stderr(&mut **err, format_args!("dx: {message}\n"));
                if json {
                    notice(
                        &mut **events,
                        command,
                        dx_output::NoticeEvent::warning(BUILD_SLOT_SKIPPED_CODE, message),
                    );
                }
            },
        );
        drop(keep);
        let (err, events) = out.into_inner();
        match result {
            Ok(mut slot) => {
                if let Some(resources) = self.resources {
                    let sizing = Arc::new(ShareSizing {
                        dir: self.dir.clone(),
                        indices: layout.counted().collect(),
                        own: slot.index,
                        resources,
                        scanned: Arc::clone(&self.scanned),
                        workspace: PathBuf::from(&self.label),
                    });
                    let live = Arc::clone(&sizing);
                    slot.token = Some(dx_process::rc::set_share_source(move || live.share()));
                    slot.sizing = Some(sizing);
                }
                let waited = (self.clock.0)().saturating_duration_since(started);
                if let Err(signo) = self.admit(waited, err) {
                    return Err(Stop::Signal(signo));
                }
                self.reclaim(command, err, events);
                Ok(Some(slot))
            }
            Err(error) => {
                if let Some(signo) = dx_process_core::interrupted() {
                    return Err(Stop::Signal(signo));
                }
                if let Some(holder) = error
                    .get_ref()
                    .and_then(|inner| inner.downcast_ref::<Busy>())
                    .map(|busy| &busy.0)
                {
                    return Err(Stop::Busy(holder.clone()));
                }
                let message = format!("build slots disabled: {error}");
                dx_output::write_stderr(err, format_args!("dx: {message}\n"));
                if json {
                    notice(
                        &mut *events,
                        command,
                        dx_output::NoticeEvent::warning(BUILD_SLOTS_DISABLED_CODE, message),
                    );
                }
                self.reclaim(command, err, events);
                Ok(None)
            }
        }
    }

    #[must_use]
    /// Waiting at most.
    #[inline]
    pub fn waiting_at_most(self, wait: Option<Duration>) -> Self {
        Self { wait, ..self }
    }

    #[cfg(test)]
    fn with_clock(self, clock: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        Self {
            clock: Clock(Arc::new(clock)),
            ..self
        }
    }

    #[must_use]
    /// Sets pressure.
    #[inline]
    pub fn with_pressure(self, pressure: Arc<dyn Pressure>) -> Self {
        Self { pressure, ..self }
    }
}

#[derive(Clone, Debug)]
struct Warmth {
    default_roots: Vec<PathBuf>,
    output_base: Option<PathBuf>,
    output_user_root: Option<PathBuf>,
    startup_options: Vec<String>,
    workspace: PathBuf,
}

trait Warm {
    type Ping;

    fn alive(&self, pid: u32) -> bool;

    fn finished(&self, ping: &mut Self::Ping) -> bool;

    fn own_server(&self) -> Option<(u32, Option<u64>)>;

    fn ping(&self) -> Option<Self::Ping>;

    fn stop(&self, ping: Self::Ping);
}

impl Warmth {
    #[expect(
        clippy::disallowed_methods,
        reason = "the argv carries no build settings"
    )]
    fn ping_argv(&self) -> Vec<String> {
        let mut argv = dx_process::startup_argv(&self.startup_options);
        argv.extend(["--noblock_for_lock", "info", "server_pid"].map(str::to_owned));
        argv
    }
}

impl Warm for Warmth {
    type Ping = Child;

    fn alive(&self, pid: u32) -> bool {
        SYSTEM.process_alive(pid)
    }

    fn finished(&self, ping: &mut Child) -> bool {
        !matches!(ping.try_wait(), Ok(None))
    }

    fn own_server(&self) -> Option<(u32, Option<u64>)> {
        let servers = SYSTEM.servers();
        let server = own_server(
            &servers,
            &self.workspace,
            self.output_user_root.as_deref(),
            self.output_base.as_deref(),
            &self.default_roots,
        )?;
        let idle = server
            .output_base
            .as_ref()
            .and_then(|base| fs::read(base.join("server").join("cmdline")).ok())
            .and_then(|bytes| idle_limit(&String::from_utf8_lossy(&bytes)));
        Some((server.pid, idle))
    }

    fn ping(&self) -> Option<Child> {
        let argv = self.ping_argv();
        let (program, rest) = argv.split_first()?;
        let mut command = std::process::Command::new(program);
        command
            .args(rest)
            .current_dir(&self.workspace)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        dx_process_core::apply_bazel_env(&mut command);
        command.spawn().ok()
    }

    fn stop(&self, mut ping: Child) {
        drop(ping.kill());
        drop(ping.wait());
    }
}

enum Warming<P> {
    Off,
    On {
        pid: u32,
        every: Duration,
        due: Instant,
        ping: Option<P>,
    },
    Unknown,
}

struct KeepWarm<W: Warm> {
    state: Warming<W::Ping>,
    warm: W,
}

impl<W: Warm> KeepWarm<W> {
    const fn new(warm: W) -> Self {
        Self {
            warm,
            state: Warming::Unknown,
        }
    }

    fn tick(&mut self, now: Instant) {
        if matches!(self.state, Warming::Unknown) {
            self.state = match self.warm.own_server() {
                Some((pid, idle)) => match ping_interval(idle) {
                    Some(every) => Warming::On {
                        pid,
                        every,
                        due: now,
                        ping: None,
                    },
                    None => Warming::Off,
                },
                None => Warming::Off,
            };
        }
        let &mut Warming::On {
            ref pid,
            ref every,
            ref mut due,
            ref mut ping,
        } = &mut self.state
        else {
            return;
        };
        if let Some(running) = ping.as_mut() {
            if !self.warm.finished(running) {
                return;
            }
            *ping = None;
        }
        if now < *due {
            return;
        }
        if !self.warm.alive(*pid) {
            self.state = Warming::Off;
            return;
        }
        match self.warm.ping() {
            Some(child) => {
                *ping = Some(child);
                *due = now + *every;
            }
            None => self.state = Warming::Off,
        }
    }
}

impl<W: Warm> Drop for KeepWarm<W> {
    fn drop(&mut self) {
        if let &mut Warming::On {
            ref mut ping,
            pid: _pid,
            every: _every,
            due: _due,
        } = &mut self.state
            && let Some(child) = ping.take()
        {
            self.warm.stop(child);
        }
    }
}

struct Restore(Option<Gate>);

impl Drop for Restore {
    fn drop(&mut self) {
        let previous = self.0.take();
        GATE.with(|cell| cell.replace(previous));
    }
}

/// The phase type.
pub struct Phase {
    asked: bool,
    command: Command,
    slot: Option<Slot>,
}

impl Phase {
    /// Need.
    #[inline]
    pub fn need(
        &mut self,
        needed: bool,
        err: &mut dyn Write,
        events: &mut dyn Write,
    ) -> Result<Option<&Slot>, Stop> {
        if needed && !self.asked {
            self.asked = true;
            self.slot = take(self.command, err, events)?;
        }
        Ok(self.slot.as_ref())
    }

    #[must_use]
    /// Creates a new value.
    #[inline]
    pub const fn new(command: Command) -> Self {
        Self {
            command,
            asked: false,
            slot: None,
        }
    }

    /// Release.
    #[inline]
    pub fn release(&mut self) {
        self.slot = None;
    }

    #[must_use]
    /// Slot.
    #[inline]
    pub const fn slot(&self) -> Option<&Slot> {
        self.slot.as_ref()
    }
}

/// The after first line type.
pub struct AfterFirstLine<W: Write> {
    inner: W,
    pending: Vec<u8>,
}

impl<W: Write> AfterFirstLine<W> {
    /// Creates a new value.
    #[inline]
    pub const fn new(inner: W, pending: Vec<u8>) -> Self {
        Self { inner, pending }
    }
}

impl<W: Write> Write for AfterFirstLine<W> {
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }

    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.pending.is_empty() {
            return self.inner.write(buf);
        }
        match buf.iter().position(|byte| *byte == b'\n') {
            None => self.inner.write(buf),
            Some(end) => {
                let (line, rest) = buf.split_at(end + 1);
                self.inner.write_all(line)?;
                let pending = mem::take(&mut self.pending);
                self.inner.write_all(&pending)?;
                self.inner.write_all(rest)?;
                Ok(buf.len())
            }
        }
    }
}

#[must_use]
/// Slot lane.
#[inline]
pub fn slot_lane(workspace: &Path, env_get: &dyn Fn(&str) -> Option<String>) -> Option<Lane> {
    let cpus = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    lease_for_dir(workspace).map(|_| {
        Lane::new(
            SLOT_MAX_IDLE_SECS,
            u64::try_from(cpus).unwrap_or(1),
            slot_bytes(env_get),
        )
    })
}

pub(crate) fn lane_heap(memory: u64, cpus: u64, lane_bytes: u64) -> u64 {
    slot_heap_gib(Some(memory), cpus, lane_bytes).saturating_mul(1 << 30)
}

pub(crate) fn lane_workers(memory: u64, cpus: u64, lane_bytes: u64) -> u64 {
    slot_budget(Some(memory), cpus, lane_bytes).worker_bytes()
}

pub(crate) fn lane_hold(memory: u64, cpus: u64, lane_bytes: u64) -> u64 {
    lane_heap(memory, cpus, lane_bytes).saturating_add(lane_workers(memory, cpus, lane_bytes))
}

#[must_use]
pub(crate) fn parse_slot_memory(value: &str) -> Option<u64> {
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

pub(crate) fn slot_bytes(env_get: &dyn Fn(&str) -> Option<String>) -> u64 {
    env_get(SLOT_MEMORY_ENV)
        .and_then(|value| parse_slot_memory(&value))
        .unwrap_or(BYTES_PER_SLOT)
}

fn slot_env<'e>(env: &[(&'e str, &'e str)], share: Option<&'e str>) -> Vec<(&'e str, &'e str)> {
    let mut env = env.to_vec();
    env.push((SLOT_ENV_VAR, "1"));
    if let Some(share) = share {
        env.push((SHARE_ENV_VAR, share));
    }
    env
}

/// Inherit share.
#[inline]
pub fn inherit_share(env_get: &dyn Fn(&str) -> Option<String>) {
    if env_get(SLOT_ENV_VAR).is_none_or(|value| value.is_empty()) {
        return;
    }
    if let Some(share) =
        env_get(SHARE_ENV_VAR).and_then(|value| dx_process::rc::LocalShare::parse(&value))
    {
        dx_process::rc::set_share(Some(share));
    }
}

#[must_use]
/// Needs slot.
#[inline]
pub const fn needs_slot(command: Command) -> bool {
    matches!(
        command,
        Command::Build
            | Command::Test
            | Command::Coverage
            | Command::Bench
            | Command::Lint
            | Command::Typecheck
            | Command::Format
            | Command::Check
            | Command::Deploy
            | Command::Generate
            | Command::Sync
            | Command::Security
            | Command::License
            | Command::Docs
            | Command::Fetch
    )
}

pub(crate) fn nested_reserve(workspace: &Path, env_get: &dyn Fn(&str) -> Option<String>) -> u64 {
    if !workspace.join("cli/cli/BUILD.bazel").is_file() {
        return 0;
    }
    let is_rules_dx = fs::read_to_string(workspace.join("MODULE.bazel")).is_ok_and(|text| {
        text.lines()
            .any(|line| line.trim_end_matches('\r') == "    name = \"rules_dx\",")
    });
    if !is_rules_dx {
        return 0;
    }
    let read = rc::read_file;
    let read_user_rc =
        dx_process::rc::BazelRcPolicy::from_env(env_get, workspace, &read).read_user_rc;
    if !rc::sections::nested_bazel_selected(env_get, workspace, &read, read_user_rc, &[], &[]) {
        return 0;
    }
    u64::from(nested_bazel::SERVERS).saturating_mul(BYTES_PER_NESTED_BAZEL)
}

#[must_use]
pub(crate) fn sizing(
    setting: BuildSlots,
    memory: u64,
    cpus: u64,
    reserved: u64,
    lane_bytes: u64,
) -> Option<Sizing> {
    let lanes = |nested| slot_count(memory, cpus, nested, lane_bytes);
    match setting {
        BuildSlots::Off => None,
        BuildSlots::Auto => {
            let count = lanes(reserved);
            Some(Sizing {
                count,
                pool: lanes(0).max(count),
            })
        }
        BuildSlots::Count(count) => {
            let count = count.get();
            let width = lanes(0).saturating_sub(lanes(reserved));
            Some(Sizing {
                count,
                pool: count.saturating_add(width),
            })
        }
    }
}

#[must_use]
/// Effective setting.
#[inline]
pub fn effective_setting(set: Option<BuildSlots>, workspace: &Path) -> BuildSlots {
    set.unwrap_or_else(|| {
        if lease_for_dir(workspace).is_some() {
            BuildSlots::Auto
        } else {
            BuildSlots::Off
        }
    })
}

fn live_holds(total: u64, skip_nested: bool, workers: u64) -> Vec<Hold> {
    let machine = admit::SystemMachine;
    admit::Machine::servers(&machine)
        .into_iter()
        .filter(|server| !(skip_nested && host::nested(server)))
        .map(|server| Hold {
            bytes: admit::server_hold(&machine, &server, total, workers),
            workspace: server.workspace,
        })
        .collect()
}

#[must_use]
pub(crate) fn lane_holds(
    scanned: &[Hold],
    own: &Path,
    others: &[Option<PathBuf>],
    per_lane: u64,
) -> u64 {
    let has_server = |lane: &Path| {
        scanned.iter().any(|hold| {
            hold.workspace
                .as_deref()
                .is_some_and(|dir| host::same_path(dir, lane))
        })
    };
    let servers = scanned
        .iter()
        .filter(|hold| {
            !hold
                .workspace
                .as_deref()
                .is_some_and(|dir| host::same_path(dir, own))
        })
        .map(|hold| hold.bytes);
    let cold = others
        .iter()
        .filter(|lane| !lane.as_deref().is_some_and(has_server))
        .map(|_| per_lane);
    iter::once(per_lane)
        .chain(servers)
        .chain(cold)
        .fold(0, u64::saturating_add)
}

#[must_use]
pub(crate) fn local_share(
    cpus: u64,
    usable: u64,
    holds: u64,
    held: usize,
) -> dx_process::rc::LocalShare {
    let held = u64::try_from(held.max(1)).unwrap_or(u64::MAX);
    dx_process::rc::LocalShare::new(
        (cpus / held).max(2),
        (usable.saturating_sub(holds) / held / (1 << 20)).max(1 << 10),
    )
}

/// Share report.
#[inline]
pub fn share_report(
    workspace: &Path,
    env_get: &dyn Fn(&str) -> Option<String>,
    setting: BuildSlots,
) -> Option<ShareReport> {
    let dir = slots_dir(env_get)?;
    let memory = available_memory()?;
    let reserved = nested_reserve(workspace, env_get);
    let cpus = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let cpus = u64::try_from(cpus).unwrap_or(1);
    let lane_bytes = slot_bytes(env_get);
    let size = sizing(setting, memory, cpus, reserved, lane_bytes)?;
    let others = held_lanes(&dir, 0..size.count, usize::MAX);
    let holds = lane_holds(
        &live_holds(memory, reserved > 0, lane_workers(memory, cpus, lane_bytes)),
        workspace,
        &others,
        lane_hold(memory, cpus, lane_bytes),
    );
    Some(ShareReport {
        held: others.len(),
        count: size.count,
        next: local_share(
            cpus,
            usable_memory(memory, reserved),
            holds,
            others.len().saturating_add(1),
        ),
    })
}

#[must_use]
/// Unusable slot files.
#[inline]
pub fn unusable_slot_files(dir: &Path) -> Vec<(PathBuf, io::Error)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(PathBuf, io::Error)> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            name.to_str()
                .and_then(|n| n.strip_prefix("slot-")?.strip_suffix(".lock"))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|item| item.is_ascii_digit()))
        })
        .filter_map(|entry| {
            let path = entry.path();
            match OpenOptions::new().read(true).open(&path) {
                Err(error) => Some((path, error)),
                Ok(file) if !file.metadata().is_ok_and(|meta| meta.is_file()) => {
                    Some((path, io::Error::other("not a regular file")))
                }
                Ok(_) => None,
            }
        })
        .collect();
    found.sort_by(|item, right| item.0.cmp(&right.0));
    found
}

fn holder_path(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("slot-{index}.holder"))
}

fn held(dir: &Path, indices: impl Iterator<Item = usize>, own: usize) -> usize {
    held_lanes(dir, indices, own).len().saturating_add(1)
}

fn held_lanes(
    dir: &Path,
    indices: impl Iterator<Item = usize>,
    own: usize,
) -> Vec<Option<PathBuf>> {
    indices
        .filter(|&index| index != own && slot_path(dir, index).exists())
        .filter(|&index| matches!(lock_slot(&slot_path(dir, index), true), Ok(None)))
        .map(|index| {
            fs::read_to_string(holder_path(dir, index))
                .ok()
                .map(|label| PathBuf::from(label.trim()))
                .filter(|label| !label.as_os_str().is_empty())
        })
        .collect()
}

fn holder(dir: &Path, indices: impl Iterator<Item = usize>, ahead: usize) -> String {
    let names: Vec<String> = indices
        .filter(|&index| slot_path(dir, index).exists())
        .filter(|&index| matches!(lock_slot(&slot_path(dir, index), true), Ok(None)))
        .filter_map(|index| fs::read_to_string(holder_path(dir, index)).ok())
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .collect();
    let first = names.first().map_or("another build", String::as_str);
    let others = match names.len() {
        0 | 1 => String::new(),
        n => format!(" and {} more", n - 1),
    };
    let line = match ahead {
        0 => String::new(),
        n => format!(", {n} ahead in line"),
    };
    format!("{first}{others}{line}")
}

fn kept_workspaces(dir: &Path, indices: impl Iterator<Item = usize>, own: &str) -> Vec<PathBuf> {
    let read = |path: &Path| fs::read_to_string(path).ok();
    let holders = indices
        .map(|index| holder_path(dir, index))
        .filter(|path| path.exists())
        .filter_map(|path| read(&path));
    let waiters = tickets(dir)
        .into_iter()
        .filter(|entry| waiting(&entry.1))
        .filter_map(|(_, path)| read(&label_path(&path)).or_else(|| read(&path)));
    let mut kept: Vec<PathBuf> = Vec::new();
    for label in iter::once(own.to_owned()).chain(holders).chain(waiters) {
        let label = label.trim();
        if !label.is_empty() && !kept.iter().any(|seen| seen == Path::new(label)) {
            kept.push(PathBuf::from(label));
        }
    }
    kept
}

fn queue_dir(dir: &Path) -> PathBuf {
    dir.join("queue")
}

fn tickets(dir: &Path) -> Vec<(u64, PathBuf)> {
    fs::read_dir(queue_dir(dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            let number = name.strip_prefix("ticket-")?.strip_suffix(".lock")?;
            Some((number.parse().ok()?, path))
        })
        .collect()
}

fn want_path(ticket: &Path) -> PathBuf {
    ticket.with_extension("want")
}

fn label_path(ticket: &Path) -> PathBuf {
    ticket.with_extension("label")
}

fn is_forbidden(forbidden: &[Range<usize>], index: usize) -> bool {
    forbidden.iter().any(|range| range.contains(&index))
}

fn age(time: SystemTime) -> Duration {
    time.elapsed().unwrap_or(Duration::MAX)
}

fn waiting(path: &Path) -> bool {
    let fresh = fs::metadata(path)
        .and_then(|meta| meta.modified())
        .is_ok_and(|time| age(time) < STALE);
    fresh && matches!(lease::try_lock_file(path, false), Ok(None))
}

#[cfg(test)]
fn enqueue(dir: &Path, label: &str) -> io::Result<Ticket> {
    enqueue_wanting(dir, label, &Want::everything())
}

fn enqueue_wanting(dir: &Path, label: &str, want: &Want) -> io::Result<Ticket> {
    let _lock = lease::acquire_exclusive_at(&queue_dir(dir).join("lock"), Duration::from_secs(5))?;
    let mut next = 0;
    for (number, path) in tickets(dir) {
        match lease::try_lock_file(&path, false) {
            Ok(Some(_dead)) => {
                dx_atomic_fs::discard_file(&path);
                dx_atomic_fs::discard_file(want_path(&path));
            }
            _ => next = next.max(number + 1),
        }
    }
    sweep_orphan_wants(dir);
    let path = queue_dir(dir).join(format!("ticket-{next:020}.lock"));
    dx_atomic_fs::write_hint(want_path(&path), want.render());
    dx_atomic_fs::write_hint(label_path(&path), label);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;
    drop((&file).write_all(label.as_bytes()));
    let locked = dx_atomic_fs::lock_exclusive(&file, Duration::from_secs(1));
    let ticket = Ticket {
        number: next,
        file: Some(file),
        path,
    };
    locked.map_err(|error| io::Error::new(io::ErrorKind::WouldBlock, error))?;
    Ok(ticket)
}

fn sweep_orphan_wants(dir: &Path) {
    let Ok(entries) = fs::read_dir(queue_dir(dir)) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext == "want" || ext == "label")
            && !path.with_extension("lock").exists()
        {
            dx_atomic_fs::discard_file(&path);
        }
    }
}

/// Try take.
#[inline]
pub fn try_take(dir: &Path, count: usize, label: &str) -> io::Result<Option<Slot>> {
    scan(dir, 0..count, label, &|_| true).0
}

fn scan(
    dir: &Path,
    indices: Range<usize>,
    label: &str,
    allowed: &dyn Fn(usize) -> bool,
) -> (io::Result<Option<Slot>>, Vec<(PathBuf, io::Error)>) {
    let mut skipped: Vec<(PathBuf, io::Error)> = Vec::new();
    let mut opened = false;
    for index in indices.filter(|&index| allowed(index)) {
        let path = slot_path(dir, index);
        match lock_slot(&path, false) {
            Ok(Some(file)) => {
                let holder = holder_path(dir, index);
                dx_atomic_fs::write_hint(&holder, label);
                let slot = Slot {
                    _file: file,
                    reserve: Vec::new(),
                    holder,
                    index,
                    sizing: None,
                    token: None,
                };
                return (Ok(Some(slot)), skipped);
            }
            Ok(None) => opened = true,
            Err(error) => skipped.push((path, error)),
        }
    }
    if opened {
        return (Ok(None), skipped);
    }
    match skipped.pop() {
        Some((_, error)) => (Err(error), skipped),
        None => (Ok(None), skipped),
    }
}

/// Acquire.
#[inline]
pub fn acquire(
    dir: &Path,
    count: usize,
    label: &str,
    on_wait: &mut dyn FnMut(&str),
) -> io::Result<Slot> {
    acquire_with(
        dir,
        count,
        label,
        &mut |holder, _| on_wait(holder),
        &mut || {},
        &mut |_, _| {},
    )
}

fn acquire_with(
    dir: &Path,
    count: usize,
    label: &str,
    on_wait: &mut dyn FnMut(&str, WaitReason),
    on_poll: &mut dyn FnMut(),
    on_skip: &mut dyn FnMut(&Path, &io::Error),
) -> io::Result<Slot> {
    let layout = Layout {
        count,
        reserve: count..count,
    };
    acquire_reserving(
        dir,
        &layout,
        Admission::none(),
        label,
        on_wait,
        on_poll,
        on_skip,
    )
}

fn base_held_back(
    dir: &Path,
    layout: &Layout,
    admission: &mut Admission<'_>,
    reading: &Reading<'_>,
    allowed: &dyn Fn(usize) -> bool,
) -> bool {
    if admission.pressure.is_none() || admission.pause.expired() || reading.get() != Some(true) {
        return false;
    }
    let free = (0..layout.count).any(|index| {
        allowed(index) && matches!(lock_slot(&slot_path(dir, index), true), Ok(Some(_)))
    });
    if !free || held(dir, layout.counted(), usize::MAX) <= 1 {
        return false;
    }
    let now = (admission.now)();
    admission.pause.hold_back(reading.get(), now)
}

fn pass_ahead(
    dir: &Path,
    layout: &Layout,
    admission: &mut Admission<'_>,
    reading: &Reading<'_>,
    label: &str,
    allowed: &dyn Fn(usize) -> bool,
    on_skip: &mut dyn FnMut(&Path, &io::Error),
) -> Option<Slot> {
    let mut held: Vec<File> = Vec::new();
    for index in layout.reserve.clone() {
        if !allowed(index) {
            return None;
        }
        let path = slot_path(dir, index);
        match lock_slot(&path, true) {
            Ok(Some(file)) => held.push(file),
            Ok(None) => return None,
            Err(error) => on_skip(&path, &error),
        }
    }
    if base_held_back(dir, layout, admission, reading, allowed) {
        return None;
    }
    let (taken, skipped) = scan(dir, 0..layout.count, label, allowed);
    for skip in &skipped {
        on_skip(&skip.0, &skip.1);
    }
    let mut slot = taken.ok().flatten()?;
    slot.reserve = held;
    Some(slot)
}

fn acquire_reserving(
    dir: &Path,
    layout: &Layout,
    mut admission: Admission<'_>,
    label: &str,
    on_wait: &mut dyn FnMut(&str, WaitReason),
    on_poll: &mut dyn FnMut(),
    on_skip: &mut dyn FnMut(&Path, &io::Error),
) -> io::Result<Slot> {
    let ticket = match enqueue_wanting(dir, label, &Want::of(layout)) {
        Ok(ticket) => Some(ticket),
        Err(error) => {
            if dir.is_dir() {
                on_skip(&queue_dir(dir), &error);
            }
            None
        }
    };
    let mut pending: Vec<usize> = layout.reserve.clone().collect();
    let mut held: Vec<File> = Vec::new();
    let mut announced = false;
    loop {
        let reading = Reading::new(admission.pressure);
        let mut held_back = false;
        let (ahead, forbidden) = ticket
            .as_ref()
            .map_or((0, Vec::new()), |ticket| ticket.ahead(dir));
        if ahead > 0 {
            let allowed = |index: usize| !is_forbidden(&forbidden, index);
            let passed = pass_ahead(
                dir,
                layout,
                &mut admission,
                &reading,
                label,
                &allowed,
                on_skip,
            );
            if let Some(slot) = passed {
                return Ok(slot);
            }
        } else {
            pending.retain(|&index| {
                let path = slot_path(dir, index);
                match lock_slot(&path, true) {
                    Ok(Some(file)) => {
                        held.push(file);
                        false
                    }
                    Ok(None) => true,
                    Err(error) => {
                        on_skip(&path, &error);
                        false
                    }
                }
            });
            held_back = pending.is_empty()
                && base_held_back(dir, layout, &mut admission, &reading, &|_| true);
            if pending.is_empty() && !held_back {
                let (taken, skipped) = scan(dir, 0..layout.count, label, &|_| true);
                let taken = taken?;
                for skip in &skipped {
                    on_skip(&skip.0, &skip.1);
                }
                if let Some(mut slot) = taken {
                    slot.reserve = held;
                    return Ok(slot);
                }
            }
        }
        if admission
            .deadline
            .is_some_and(|limit| (admission.now)() >= limit)
        {
            let names = holder(dir, layout.named(), ahead);
            return Err(io::Error::new(io::ErrorKind::TimedOut, Busy(names)));
        }
        if !announced {
            announced = true;
            let names = holder(dir, layout.named(), ahead);
            let (message, reason) = if held_back {
                (
                    format!("{names}; paused under memory pressure"),
                    WaitReason::Pressure,
                )
            } else {
                (names, WaitReason::Held)
            };
            on_wait(&message, reason);
        }
        if let Some(signo) = dx_process_core::interrupted() {
            return Err(stopped(signo));
        }
        on_poll();
        thread::sleep(POLL);
    }
}

fn stopped(signo: i32) -> io::Error {
    io::Error::new(
        io::ErrorKind::Interrupted,
        format!("stopped by signal {signo}"),
    )
}

#[must_use]
pub(crate) fn wait_message(holder: &str) -> String {
    format!(
        "waiting for a build slot (held by {holder}); see dx status, or set --build-slots or DX_BUILD_SLOTS"
    )
}

#[must_use]
pub(crate) fn parse_mem_available(text: &str) -> Option<u64> {
    let line = text
        .lines()
        .find(|line| line.starts_with("MemAvailable:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    kib.checked_mul(1024)
}

fn reap_roots(defaults: &[PathBuf], paths: &rc::sections::StartupPaths) -> Vec<PathBuf> {
    let mut roots = defaults.to_vec();
    roots.extend(paths.output_user_root.clone());
    roots
}

fn own_startup_options(args: &[OsString]) -> Option<Vec<String>> {
    let (_, tokens) = tokenizer::selected_identity(args)?;
    tokens
        .iter()
        .map(|token| dx_process::validate_startup_option(token).ok())
        .collect()
}

fn ping_interval(max_idle_secs: Option<u64>) -> Option<Duration> {
    let idle = max_idle_secs.unwrap_or(10_800);
    if idle == 0 {
        return None;
    }
    Some(Duration::from_secs(idle / 3).clamp(Duration::from_secs(1), Duration::from_secs(60)))
}

fn idle_limit(cmdline: &str) -> Option<u64> {
    cmdline
        .split(['\0', '\n'])
        .find_map(|arg| arg.strip_prefix("--max_idle_secs="))
        .and_then(|value| value.trim().parse().ok())
}

fn default_output_base(dir: &Path, root: &Path) -> bool {
    dir.parent()
        .is_some_and(|parent| host::same_path(parent, root))
        && dir
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                name.len() == 32 && name.bytes().all(|item| item.is_ascii_hexdigit())
            })
}

fn own_server<'a>(
    servers: &'a [Server],
    workspace: &Path,
    root: Option<&Path>,
    base: Option<&Path>,
    default_roots: &[PathBuf],
) -> Option<&'a Server> {
    let mut found = servers.iter().filter(|server| {
        let (Some(dir), Some(output_base), Some(user_root)) = (
            server.workspace.as_deref(),
            server.output_base.as_deref(),
            server.output_user_root.as_deref(),
        ) else {
            return false;
        };
        let root_matches = match root {
            Some(root) => host::same_path(user_root, root),
            None => default_roots
                .iter()
                .any(|default| host::same_path(user_root, default)),
        };
        let base_matches = match base {
            Some(base) => host::same_path(output_base, base),
            None => default_output_base(output_base, user_root),
        };
        host::same_path(dir, workspace) && root_matches && base_matches
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

fn notice(events: &mut dyn Write, command: Command, notice: dx_output::NoticeEvent) {
    write_notice(events, &notice_event(command, notice));
}

fn notice_event(command: Command, notice: dx_output::NoticeEvent) -> serde_json::Value {
    dx_output::notice_value(&dx_output::NoticeEvent {
        related_command: Some(command.name().to_owned()),
        ..notice
    })
}

fn write_notice(events: &mut dyn Write, event: &serde_json::Value) {
    drop(lifecycle::write_event(&mut *events, event));
    drop(events.flush());
}

fn reaped_suffix(reaped: usize) -> String {
    match reaped {
        0 => String::new(),
        1 => "; stopped 1 idle Bazel server".to_owned(),
        n => format!("; stopped {n} idle Bazel servers"),
    }
}

/// Sets gate.
#[inline]
pub fn with_gate<R>(gate: Option<Gate>, body: impl FnOnce() -> R) -> R {
    let _restore = Restore(GATE.with(|cell| cell.replace(gate)));
    body()
}

fn take(
    command: Command,
    err: &mut dyn Write,
    events: &mut dyn Write,
) -> Result<Option<Slot>, Stop> {
    match GATE.with(|cell| cell.borrow().clone()) {
        Some(gate) => gate.take(command, err, events),
        None => Ok(None),
    }
}

#[cfg(test)]
fn slot_settles_free(dir: &Path, count: usize) -> bool {
    (0..count).all(|index| {
        let path = slot_path(dir, index);
        !path.exists() || dx_test_wait::lock_free(&path, SETTLE_LIMIT).is_ok()
    })
}

#[cfg(test)]
#[path = "slots_tests.rs"]
mod tests;
