use crate::bazelisk::Bazelisk;
use crate::git;
use crate::host::{DiskSpace, Host, Processes, Seen, Server, UnseenServers, resolved, same_path};
use crate::ops::{self, AddRequest, State};
use crate::pool::{BusyHold, Pool, Who, hold_busy_at};
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::sync::Arc;
use core::cell::Cell;
use core::iter;
use core::sync::atomic::AtomicUsize;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use core::time::Duration;
use dx_atomic_fs::lease;
use dx_atomic_fs::lease::SharedLease;
#[cfg(target_os = "linux")]
use dx_os_sys::process::{SIGKILL, signal};
use dx_path::state;
#[cfg(target_os = "linux")]
use dx_process_core::procs;
use dx_test_wait::time_left;
#[cfg(target_os = "linux")]
use std::ffi::OsString;
use std::fs;
use std::fs::File;
#[cfg(unix)]
use std::fs::Permissions;
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStringExt as _;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::process;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time;

thread_local! {
    static COMMAND_CLOCK: Cell<u64> = const { Cell::new(0) };
}

pub(crate) const DAY: u64 = 24 * 60 * 60;

pub(crate) const GIB: u64 = 1024 * 1024 * 1024;

pub(crate) const LOW: DiskSpace = DiskSpace::new(5 * GIB, 400 * GIB);

pub(crate) const OK: DiskSpace = DiskSpace::new(50 * GIB, 400 * GIB);

pub(crate) const FULL: DiskSpace = DiskSpace::new(512 * 1024 * 1024, 400 * GIB);

pub(crate) const TINY_FULL: DiskSpace = DiskSpace::new(512 * 1024 * 1024, 2 * GIB);

pub(crate) const ROOT_LOW: DiskSpace = DiskSpace::new(3 * GIB, 400 * GIB);

pub(crate) const MAIN_BAZELRC: &str = "common --config=bb-ro\nstartup --output_base=/tmp/main\nstartup:linux --host_jvm_args=-Xmx2g --output_base /tmp/main\nstartup --host_jvm_args=-Xmx2g\n# startup --output_base=/kept\n";

pub(crate) const SLOT_BAZELRC: &str =
    "common --config=bb-ro\nstartup --host_jvm_args=-Xmx2g\n# startup --output_base=/kept\n";

pub(crate) const SLOT_RC_LINE: &str = "startup --max_idle_secs=1800";

pub(crate) const STALE: u64 = 1_000_000;

pub(crate) type Work = fn(&Path);

pub(crate) type HostHook = Box<dyn FnOnce(&FakeHost) + Send>;

pub(crate) struct FakeHost {
    pub alive: Mutex<BTreeSet<u32>>,
    pub base_used: Mutex<BTreeMap<PathBuf, u64>>,
    pub bazelisk: Mutex<Option<Bazelisk>>,
    pub blind: AtomicBool,
    pub collects: AtomicBool,
    pub boot: Mutex<Option<String>>,
    pub busy_probe: Mutex<Option<PathBuf>>,
    pub clock: AtomicU64,
    pub disk_cache: Mutex<Option<PathBuf>>,
    pub disk_calls: Mutex<Vec<PathBuf>>,
    pub disks: Mutex<Vec<(PathBuf, DiskSpace)>>,
    pub doubtful: Arc<AtomicBool>,
    pub edit_on_scan: Mutex<Option<PathBuf>>,
    pub footprint: Mutex<BTreeMap<u32, u64>>,
    pub hidden: Arc<Mutex<BTreeSet<u32>>>,
    pub idle: Mutex<BTreeMap<u32, Option<bool>>>,
    pub linger: Mutex<Option<Duration>>,
    pub pauses: AtomicU64,
    pub scan_script: Mutex<VecDeque<Vec<PathBuf>>>,
    pub max_slots: AtomicUsize,
    pub memory: Mutex<(Option<u64>, Option<u64>)>,
    pub slot_rc: Mutex<Vec<String>>,
    pub slot_rc_reads: Mutex<Vec<String>>,
    pub occupied: Arc<Mutex<Vec<PathBuf>>>,
    pub on_alive_check: Mutex<Option<(u32, HostHook)>>,
    pub on_move: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    pub on_remove: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    pub on_scan: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    pub on_shutdown: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    pub on_slot_rc: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    pub probed: Mutex<Vec<bool>>,
    pub ps_missing: Arc<AtomicBool>,
    pub remembered: Mutex<Vec<PathBuf>>,
    pub root_scans: AtomicU64,
    pub roots: Mutex<Vec<PathBuf>>,
    #[cfg(target_os = "linux")]
    pub scan_as: Mutex<Option<u32>>,
    pub scans: AtomicU64,
    pub servers: Arc<Mutex<Vec<Server>>>,
    pub shutdown_fails: AtomicBool,
    pub shutdowns: Mutex<Vec<PathBuf>>,
    pub space: Mutex<Vec<DiskSpace>>,
    pub starts: Mutex<BTreeMap<u32, String>>,
    pub stop_after: Mutex<Option<(usize, i32)>>,
    pub stop_after_shutdowns: Mutex<Option<(usize, i32)>>,
    pub stopped: Mutex<Vec<u32>>,
    pub stubborn: Mutex<BTreeSet<u32>>,
    pub stuck: Arc<Mutex<BTreeSet<PathBuf>>>,
    pub unseen: Mutex<UnseenServers>,
    pub used: Mutex<BTreeMap<u32, Option<u64>>>,
}

impl FakeHost {
    pub(crate) fn advance(&self, seconds: u64) {
        let _unused6 = self.clock.fetch_add(seconds, Ordering::SeqCst);
    }

    pub(crate) fn build_in(&self, base: &Path) {
        let _unused = self
            .base_used
            .lock()
            .expect("base used")
            .insert(base.to_path_buf(), self.now());
    }

    pub(crate) fn disk_paths(&self) -> Vec<PathBuf> {
        self.disk_calls.lock().expect("disk").clone()
    }

    fn is_stuck(&self, path: &Path) -> bool {
        self.stuck
            .lock()
            .expect("stuck")
            .iter()
            .any(|held| path.starts_with(held))
    }

    pub(crate) fn kill(&self, pid: u32) {
        let _unused8 = self.alive.lock().expect("alive").remove(&pid);
    }

    pub(crate) fn live(&self, pid: u32) {
        let _unused7 = self.alive.lock().expect("alive").insert(pid);
    }

    pub(crate) fn new() -> Self {
        Self {
            clock: AtomicU64::new(1_000_000),
            linger: Mutex::new(None),
            pauses: AtomicU64::new(0),
            scan_script: Mutex::new(VecDeque::new()),
            alive: Mutex::new(BTreeSet::new()),
            base_used: Mutex::new(BTreeMap::new()),
            bazelisk: Mutex::new(None),
            blind: AtomicBool::new(false),
            collects: AtomicBool::new(false),
            starts: Mutex::new(BTreeMap::new()),
            boot: Mutex::new(None),
            busy_probe: Mutex::new(None),
            probed: Mutex::new(Vec::new()),
            shutdowns: Mutex::new(Vec::new()),
            space: Mutex::new(Vec::new()),
            disks: Mutex::new(Vec::new()),
            doubtful: Arc::new(AtomicBool::new(false)),
            #[cfg(target_os = "linux")]
            scan_as: Mutex::new(None),
            scans: AtomicU64::new(0),
            roots: Mutex::new(Vec::new()),
            servers: Arc::new(Mutex::new(Vec::new())),
            disk_calls: Mutex::new(Vec::new()),
            root_scans: AtomicU64::new(0),
            disk_cache: Mutex::new(None),
            stop_after: Mutex::new(None),
            stop_after_shutdowns: Mutex::new(None),
            stubborn: Mutex::new(BTreeSet::new()),
            ps_missing: Arc::new(AtomicBool::new(false)),
            remembered: Mutex::new(Vec::new()),
            shutdown_fails: AtomicBool::new(false),
            stuck: Arc::new(Mutex::new(BTreeSet::new())),
            unseen: Mutex::new(UnseenServers::None),
            idle: Mutex::new(BTreeMap::new()),
            used: Mutex::new(BTreeMap::new()),
            footprint: Mutex::new(BTreeMap::new()),
            hidden: Arc::new(Mutex::new(BTreeSet::new())),
            stopped: Mutex::new(Vec::new()),
            edit_on_scan: Mutex::new(None),
            occupied: Arc::new(Mutex::new(Vec::new())),
            on_alive_check: Mutex::new(None),
            on_move: Mutex::new(None),
            on_remove: Mutex::new(None),
            on_scan: Mutex::new(None),
            on_shutdown: Mutex::new(None),
            on_slot_rc: Mutex::new(None),
            max_slots: AtomicUsize::new(24),
            memory: Mutex::new((None, None)),
            slot_rc: Mutex::new(vec![SLOT_RC_LINE.to_owned()]),
            slot_rc_reads: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn occupy(&self, dir: &Path) {
        self.occupied
            .lock()
            .expect("occupied")
            .push(dir.to_path_buf());
    }

    pub(crate) fn probe_busy(&self) {
        let Some(gate) = self.busy_probe.lock().expect("probe").clone() else {
            return;
        };
        let waits = lease::acquire_shared_at(&gate, Duration::ZERO).is_err();
        self.probed.lock().expect("probed").push(waits);
    }

    pub(crate) fn script_disk(&self, prefix: &Path, space: DiskSpace) {
        self.disks
            .lock()
            .expect("disks")
            .push((prefix.to_path_buf(), space));
    }

    pub(crate) fn script_server(
        &self,
        pid: u32,
        idle: Option<bool>,
        used: Option<u64>,
        bytes: u64,
    ) {
        let _unused1 = self.idle.lock().expect("idle").insert(pid, idle);
        let _unused2 = self.used.lock().expect("used").insert(pid, used);
        let _unused3 = self.footprint.lock().expect("footprint").insert(pid, bytes);
    }

    pub(crate) fn script_space(&self, space: &[DiskSpace]) {
        *self.space.lock().expect("space") = space.to_vec();
    }

    pub(crate) fn serve(&self, pid: u32, workspace: &Path) {
        self.servers.lock().expect("servers").push(Server {
            pid,
            rss_bytes: 0,
            workspace: Some(workspace.to_path_buf()),
            output_base: None,
            output_user_root: None,
            heap_ceiling: None,
            install_base: None,
        });
    }

    pub(crate) fn shutdown_count(&self) -> usize {
        self.shutdowns.lock().expect("shutdowns").len()
    }

    pub(crate) fn shutdown_paths(&self) -> Vec<PathBuf> {
        self.shutdowns.lock().expect("shutdowns").clone()
    }

    pub(crate) fn stick(&self, path: &Path) {
        let _unused5 = self.stuck.lock().expect("stuck").insert(path.to_path_buf());
    }

    pub(crate) fn stop_after(&self, count: usize, signo: i32) {
        *self.stop_after.lock().expect("stop") = Some((count, signo));
    }

    pub(crate) fn stop_after_shutdowns(&self, count: usize, signo: i32) {
        *self.stop_after_shutdowns.lock().expect("stop") = Some((count, signo));
    }

    pub(crate) fn stopped(&self) -> Vec<u32> {
        self.stopped.lock().expect("stopped").clone()
    }

    pub(crate) fn stubborn(&self, pid: u32) {
        let _unused4 = self.stubborn.lock().expect("stubborn").insert(pid);
    }

    pub(crate) fn unstick(&self) {
        self.stuck.lock().expect("stuck").clear();
    }

    pub(crate) fn vacate(&self) {
        self.occupied.lock().expect("occupied").clear();
    }
}

impl Host for FakeHost {
    fn base_last_used(&self, dir: &Path) -> Option<u64> {
        self.base_used.lock().expect("base used").get(dir).copied()
    }

    fn bazel_shutdown(&self, workspace: &Path) -> bool {
        self.probe_busy();
        let pending = self.on_shutdown.lock().expect("hook").take();
        if let Some(hook) = pending {
            hook();
        }
        self.shutdowns
            .lock()
            .expect("shutdowns")
            .push(workspace.to_path_buf());
        let stubborn = self.stubborn.lock().expect("stubborn").clone();
        self.servers.lock().expect("servers").retain(|server| {
            stubborn.contains(&server.pid)
                || !server
                    .workspace
                    .as_deref()
                    .is_some_and(|dir| same_path(dir, workspace))
        });
        !self.shutdown_fails.load(Ordering::SeqCst)
    }

    fn bazelisk(&self) -> Option<Bazelisk> {
        self.bazelisk.lock().expect("bazelisk").clone()
    }

    fn boot_id(&self) -> Option<String> {
        self.boot.lock().expect("boot").clone()
    }

    fn config_output_roots(&self) -> Vec<PathBuf> {
        self.roots.lock().expect("roots").clone()
    }

    fn disk_bytes(&self, path: &Path) -> u64 {
        self.disk_calls
            .lock()
            .expect("disk")
            .push(path.to_path_buf());
        4096
    }

    fn disk_cache(&self) -> Option<PathBuf> {
        self.disk_cache.lock().expect("disk cache").clone()
    }

    fn disk_space(&self, path: &Path) -> Option<DiskSpace> {
        let scripted = self
            .disks
            .lock()
            .expect("disks")
            .iter()
            .filter(|entry| path.starts_with(&entry.0))
            .max_by_key(|entry| entry.0.components().count())
            .map(|entry| entry.1);
        if scripted.is_some() {
            return scripted;
        }
        let mut space = self.space.lock().expect("space");
        let first = space.first().copied();
        if space.len() > 1 {
            let _unused9 = space.remove(0);
        }
        first
    }

    fn install_roots(&self, _servers: &[Server]) -> Vec<PathBuf> {
        self.config_output_roots()
    }

    fn interrupted(&self) -> Option<i32> {
        let stop = *self.stop_after.lock().expect("stop");
        let by_disk =
            stop.and_then(|(count, signo)| (self.disk_paths().len() >= count).then_some(signo));
        let by_shutdown = *self.stop_after_shutdowns.lock().expect("stop");
        by_disk.or_else(|| {
            let (count, signo) = by_shutdown?;
            (self.shutdown_paths().len() >= count).then_some(signo)
        })
    }

    fn linger_wait(&self) -> Duration {
        self.linger
            .lock()
            .expect("linger")
            .unwrap_or(Duration::from_secs(5))
    }

    fn pause(&self, _step: Duration) {
        let _unused = self.pauses.fetch_add(1, Ordering::SeqCst);
    }

    fn max_slots(&self) -> usize {
        self.max_slots.load(Ordering::SeqCst)
    }

    fn memory_available(&self) -> Option<u64> {
        self.memory.lock().expect("memory").1
    }

    fn memory_total(&self) -> Option<u64> {
        self.memory.lock().expect("memory").0
    }

    fn move_tree(&self, from: &Path, to: &Path) -> bool {
        let pending = self.on_move.lock().expect("hook").take();
        if let Some(hook) = pending {
            hook();
        }
        let moved = !self.is_stuck(from) && fs::rename(from, to).is_ok();
        if self.collects.load(Ordering::SeqCst) {
            collect_as_bazel(to.parent().expect("parent"));
        }
        moved
    }

    fn now(&self) -> u64 {
        self.clock.load(Ordering::SeqCst)
    }

    fn output_roots(&self, _servers: &[Server]) -> Vec<PathBuf> {
        let _unused10 = self.root_scans.fetch_add(1, Ordering::SeqCst);
        let edit = self.edit_on_scan.lock().expect("edit").take();
        if let Some(file) = edit {
            fs::write(file, "x").expect("edit");
        }
        let remembered = self.remembered.lock().expect("remembered").clone();
        [self.config_output_roots(), remembered].concat()
    }

    fn process_alive(&self, pid: u32) -> bool {
        let pending = self
            .on_alive_check
            .lock()
            .expect("hook")
            .take_if(|(checked, _)| *checked == pid);
        if let Some((_, hook)) = pending {
            hook(self);
        }
        self.alive.lock().expect("alive").contains(&pid)
    }

    fn process_hidden(&self, pid: u32) -> bool {
        self.hidden.lock().expect("hidden").contains(&pid)
    }

    fn process_start(&self, pid: u32) -> Option<String> {
        self.starts.lock().expect("starts").get(&pid).cloned()
    }

    fn processes(&self) -> Processes {
        let _unused = self.scans.fetch_add(1, Ordering::SeqCst);
        let pending = self.on_scan.lock().expect("hook").take();
        if let Some(hook) = pending {
            hook();
        }
        if self.blind.load(Ordering::SeqCst) {
            return Processes::unknown();
        }
        #[cfg(target_os = "linux")]
        {
            let scan_as = *self.scan_as.lock().expect("scan as");
            if let Some(caller) = scan_as {
                return scan_own_namespace(caller);
            }
        }
        let mut occupied = self.occupied.lock().expect("occupied");
        let scripted = self.scan_script.lock().expect("script").pop_front();
        if let Some(next) = scripted {
            *occupied = next;
        }
        Processes::known(
            occupied
                .iter()
                .map(|path| Seen::Paths(vec![resolved(path)]))
                .chain(
                    self.doubtful
                        .load(Ordering::SeqCst)
                        .then_some(Seen::Unknown),
                )
                .collect(),
        )
    }

    fn remove_tree(&self, path: &Path) -> bool {
        self.probe_busy();
        let pending = self.on_remove.lock().expect("hook").take();
        if let Some(hook) = pending {
            hook();
        }
        if self.is_stuck(path) {
            fs::create_dir_all(path).expect("stuck path");
            return false;
        }
        dx_process::remove_tree(path)
    }

    fn repository_caches(&self, workspaces: &[PathBuf]) -> Vec<PathBuf> {
        workspaces
            .iter()
            .flat_map(|workspace| {
                dx_process::rc::repository_caches(
                    &|_| None,
                    workspace,
                    &|path| {
                        path.starts_with(workspace)
                            .then(|| fs::read_to_string(path).ok())
                            .flatten()
                    },
                    true,
                    &[],
                    dx_path::host::Os::host(),
                )
            })
            .collect()
    }

    fn server_footprint(&self, server: &Server) -> u64 {
        self.footprint
            .lock()
            .expect("footprint")
            .get(&server.pid)
            .copied()
            .unwrap_or(server.rss_bytes)
    }

    fn server_idle(&self, server: &Server) -> Option<bool> {
        self.idle
            .lock()
            .expect("idle")
            .get(&server.pid)
            .copied()
            .unwrap_or(Some(true))
    }

    fn server_last_used(&self, server: &Server) -> Option<u64> {
        self.used
            .lock()
            .expect("used")
            .get(&server.pid)
            .copied()
            .unwrap_or(Some(0))
    }

    fn servers(&self) -> Vec<Server> {
        self.servers.lock().expect("servers").clone()
    }

    fn servers_known(&self) -> bool {
        !self.ps_missing.load(Ordering::SeqCst)
    }

    fn shutdown_server(&self, server: &Server) -> bool {
        self.stopped.lock().expect("stopped").push(server.pid);
        if self
            .stubborn
            .lock()
            .expect("stubborn")
            .contains(&server.pid)
        {
            return false;
        }
        self.servers
            .lock()
            .expect("servers")
            .retain(|other| other.pid != server.pid);
        let _unused11 = self.alive.lock().expect("alive").remove(&server.pid);
        true
    }

    fn unseen_servers(&self) -> UnseenServers {
        *self.unseen.lock().expect("unseen")
    }

    fn slot_rc(&self, checkout: &Path) -> Vec<String> {
        let read = fs::read_to_string(checkout.join("user.bazelrc")).unwrap_or_default();
        self.slot_rc_reads.lock().expect("reads").push(read);
        let pending = self.on_slot_rc.lock().expect("hook").take();
        if let Some(hook) = pending {
            hook();
        }
        self.slot_rc.lock().expect("slot rc").clone()
    }
}

pub(crate) struct Fixture {
    pub _scratch: dx_test_scratch::TempDir,
    pub cache: PathBuf,
    pub main: PathBuf,
}

impl Fixture {
    pub(crate) fn clone_origin(&self) -> PathBuf {
        let root = self.cache.parent().expect("parent");
        let clone = root.join("other");
        drop(dx_test_git::git_ok(
            root,
            root,
            &[
                "clone",
                "--quiet",
                &root.join("origin.git").to_string_lossy(),
                &clone.to_string_lossy(),
            ],
        ));
        clone
    }

    pub(crate) fn linked() -> Self {
        let fixture = Self::new();
        let real = fixture.cache.with_file_name("real-cache");
        fs::create_dir_all(&real).expect("real cache");
        dx_os_sys_core::fs::link_dir(&real, &fixture.cache).expect("cache link");
        fixture
    }

    pub(crate) fn new() -> Self {
        Self::copy_of(template())
    }

    pub(crate) fn copy_of(template: &Path) -> Self {
        let scratch = dx_test_scratch::tempdir("dx-worktree-support-");
        let root = dx_path::without_verbatim(&fs::canonicalize(scratch.path()).expect("canonical"));
        let origin = root.join("origin.git");
        let main = root.join("repo");
        let cache = root.join("cache");
        dx_testing::copy_tree(&template.join("origin.git"), &origin);
        dx_testing::copy_tree(&template.join("repo"), &main);
        let fixture = Self {
            _scratch: scratch,
            main,
            cache,
        };
        move_paths(&fixture.main.join(".git/config"), template, &root);
        fixture
    }

    pub(crate) fn pool(&self) -> Pool {
        Pool::open(&self.main, &self.cache).expect("pool opens")
    }

    pub(crate) fn separate() -> Self {
        let fixture = Self::new();
        let root = fixture.cache.parent().expect("root").to_path_buf();
        let sep = root.join("sep");
        drop(dx_test_git::git_ok(
            &root,
            &root,
            &[
                "clone",
                "--quiet",
                &format!("--separate-git-dir={}", root.join("store.git").display()),
                &root.join("origin.git").to_string_lossy(),
                &sep.to_string_lossy(),
            ],
        ));
        let main = fs::canonicalize(&sep).expect("canonical sep");
        Self { main, ..fixture }
    }

    pub(crate) fn set_origin(&self, url: &Path) {
        let config = self.main.join(".git").join("config");
        let lines: Vec<String> = fs::read_to_string(&config)
            .expect("config")
            .lines()
            .map(|line| {
                if line.trim_start().starts_with("url = ") {
                    format!("\turl = \"{}\"", dx_path::posix(url))
                } else {
                    line.to_owned()
                }
            })
            .collect();
        fs::write(&config, format!("{}\n", lines.join("\n"))).expect("config");
    }

    pub(crate) fn submodule() -> Self {
        let fixture = Self::new();
        let root = fixture.cache.parent().expect("root").to_path_buf();
        let origin = root.join("origin.git").to_string_lossy().into_owned();
        let outer = root.join("super");
        let module = outer.join("mod");
        let modules = outer.join(".git").join("modules");
        fs::create_dir_all(&outer).expect("super dir");
        dx_test_git::init_main(&outer, &outer);
        drop(dx_test_git::git_ok(
            &outer,
            &outer,
            &["clone", "--quiet", &origin, "mod"],
        ));
        fs::create_dir_all(&modules).expect("modules dir");
        fs::rename(module.join(".git"), modules.join("mod")).expect("absorbed git dir");
        fs::write(module.join(".git"), "gitdir: ../.git/modules/mod\n").expect("git link");
        for args in [
            &[
                "config",
                "-f",
                ".git/modules/mod/config",
                "core.worktree",
                "../../../mod",
            ][..],
            &["config", "-f", ".gitmodules", "submodule.mod.path", "mod"],
            &["config", "-f", ".gitmodules", "submodule.mod.url", &origin],
            &["add", ".gitmodules", "mod"],
            &["commit", "--quiet", "-m", "add mod"],
        ] {
            drop(dx_test_git::git_ok(&outer, &outer, args));
        }
        let main = fs::canonicalize(module).expect("canonical mod");
        drop(dx_test_git::git_ok(
            &main,
            &main,
            &["remote", "set-head", "origin", "main"],
        ));
        Self { main, ..fixture }
    }
}

#[cfg(target_os = "linux")]
pub(crate) mod shell_in {
    use super::*;

    pub(crate) struct ShellIn {
        _scratch: dx_test_scratch::TempDir,
        _shell: dx_test_scratch::KillOnDrop,
        pub(crate) caller: u32,
    }

    impl ShellIn {
        pub(crate) fn start(dir: &Path) -> Self {
            let scratch = dx_test_scratch::tempdir("dx-worktree-shell-");
            let armed = scratch.path().join("caller.alive");
            let shell = dx_test_scratch::KillOnDrop::new(
                process::Command::new(dx_testing::process_probe())
                    .args(["--spawn-descendant", "--descendant-hold"])
                    .arg(format!("--descendant-alive-lock={}", armed.display()))
                    .current_dir(dir)
                    .stdin(process::Stdio::null())
                    .spawn()
                    .expect("shell"),
            );
            dx_testing::wait_armed(&armed);
            let caller = procs::command_line_table()
                .into_iter()
                .map(|(pid, _)| pid)
                .find(|pid| {
                    procs::parent_and_name(*pid).is_some_and(|(parent, _)| parent == shell.id())
                })
                .expect("the shell's child");
            Self {
                _scratch: scratch,
                _shell: shell,
                caller,
            }
        }
    }

    impl Drop for ShellIn {
        fn drop(&mut self) {
            let caller = i32::try_from(self.caller).expect("pid");
            drop(signal(caller, SIGKILL));
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Blocker {
    Blind,
    Dirty,
    Doubtful,
    Ignored,
    NoGit,
    Occupied,
    Operation,
    Unpushed,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Leftover {
    Copy(&'static str),
    Local(&'static str),
    MainCopyGone,
}

pub(crate) fn template() -> &'static Path {
    static TEMPLATE: OnceLock<(dx_test_scratch::TempDir, PathBuf)> = OnceLock::new();
    &TEMPLATE
        .get_or_init(|| {
            let scratch = dx_test_scratch::tempdir("worktree-template");
            let root =
                dx_path::without_verbatim(&fs::canonicalize(scratch.path()).expect("canonical"));
            build_template(&root);
            (scratch, root)
        })
        .1
}

pub(crate) fn move_paths(file: &Path, from: &Path, to: &Path) {
    let text = fs::read_to_string(file).expect("git file");
    let moved = text.replace(&dx_path::posix(from), &dx_path::posix(to));
    assert_ne!(
        moved,
        text,
        "{} does not name {}",
        file.display(),
        from.display()
    );
    fs::write(file, moved).expect("git file");
}

pub(crate) fn build_template(root: &Path) {
    let origin = root.join("origin.git");
    let main = root.join("repo");
    fs::create_dir_all(&origin).expect("origin dir");
    dx_test_git::init_bare(&origin, &origin);
    fs::create_dir_all(&main).expect("main dir");
    dx_test_git::init_main(&main, &main);
    for (repo, hooks) in [
        (&origin, origin.join("hooks")),
        (&main, main.join(".git").join("hooks")),
    ] {
        drop(dx_test_git::git_ok(
            repo,
            repo,
            &["config", "maintenance.auto", "false"],
        ));
        if hooks.exists() {
            fs::remove_dir_all(&hooks).expect("drop sample hooks");
        }
    }
    fs::write(main.join("a.txt"), "one\n").expect("write");
    fs::write(main.join("MODULE.bazel.lock"), "{}\n").expect("lock");
    dx_test_git::commit_all(&main, &main, "first");
    drop(dx_test_git::git_ok(
        &main,
        &main,
        &["remote", "add", "origin", &dx_path::posix(&origin)],
    ));
    drop(dx_test_git::git_ok(
        &main,
        &main,
        &["push", "--quiet", "-u", "origin", "main"],
    ));
    drop(dx_test_git::git_ok(
        &main,
        &main,
        &["remote", "set-head", "origin", "main"],
    ));
}

pub(crate) fn who(session: &str, pid: u32) -> Who {
    Who {
        session: Some(session.to_owned()),
        agent: None,
        bypass: false,
        pid,
    }
}

pub(crate) fn agent(session: &str, agent: &str, pid: u32) -> Who {
    Who {
        agent: Some(agent.to_owned()),
        ..who(session, pid)
    }
}

pub(crate) fn create(branch: &str) -> AddRequest {
    AddRequest {
        branch: branch.to_owned(),
        create: Some("origin/main".to_owned()),
        force: false,
        unclaimed: false,
    }
}

pub(crate) fn existing(branch: &str) -> AddRequest {
    AddRequest {
        branch: branch.to_owned(),
        create: None,
        force: false,
        unclaimed: false,
    }
}

pub(crate) fn from_head(branch: &str) -> AddRequest {
    AddRequest {
        create: Some("HEAD".to_owned()),
        ..existing(branch)
    }
}

pub(crate) fn forced(branch: &str) -> AddRequest {
    AddRequest {
        force: true,
        ..existing(branch)
    }
}

pub(crate) fn assert_leases_a_slot(fixture: &Fixture) {
    let pool = fixture.pool();
    assert_eq!(pool.main, fixture.main);
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(added.slot, 1);
    assert_eq!(
        dx_test_git::git_ok(&added.path, &added.path, &["branch", "--show-current"]),
        "feature/a"
    );
    let listing = ops::list(&pool, &host, false).expect("list");
    assert!(
        listing.rows.iter().all(|row| row.state != State::External),
        "{:?}",
        listing.rows
    );
    assert_eq!(
        ops::path_of(&pool, "main").expect("main path"),
        fixture.main
    );
    let reopened = Pool::open(&added.path, &fixture.cache).expect("open from slot");
    assert_eq!(reopened.main, pool.main);
    assert_eq!(reopened.base, pool.base);
}

pub(crate) fn marker_pool(
    marker: Option<&str>,
    main_exists: bool,
) -> (dx_test_scratch::TempDir, PathBuf) {
    let scratch = dx_test_scratch::tempdir("dx-worktree-support-");
    let root = fs::canonicalize(scratch.path()).expect("canonical");
    let main = root.join("repo");
    if main_exists {
        fs::create_dir_all(&main).expect("main");
    }
    fs::create_dir_all(root.join("pool/.dx")).expect("dx");
    if let Some(text) = marker {
        let rendered = format!("{}{text}", main.to_string_lossy());
        fs::write(root.join("pool/.dx/repo"), rendered).expect("marker");
    }
    (scratch, root.join("pool/4"))
}

pub(crate) fn listed(main: &Path, checkout: &Path) -> Option<git::Checkout> {
    git::checkouts(main)
        .expect("worktree list")
        .into_iter()
        .find(|listed| same_path(&listed.path, checkout))
}

pub(crate) fn three_free_slots(pool: &Pool, host: &FakeHost, me: &Who) -> Vec<ops::Added> {
    let mut slots = Vec::new();
    for name in ["feature/a", "feature/b", "feature/c"] {
        let added = ops::add(pool, host, me, &create(name)).expect("add");
        host.advance(10);
        slots.push(added);
    }
    for added in &slots {
        let _unused55 = ops::release(pool, host, me, &added.path, true).expect("release");
        host.advance(10);
    }
    host.max_slots.store(2, Ordering::SeqCst);
    slots
}

pub(crate) fn gone_after_add(
    pool: &Pool,
    host: &FakeHost,
    me: &Who,
    slots: &[ops::Added],
) -> (u32, Vec<u32>) {
    let added = ops::add(pool, host, me, &create("feature/d")).expect("d");
    let gone = slots
        .iter()
        .filter(|old| pool.record(old.slot).is_none() && !old.path.exists())
        .map(|old| old.slot)
        .collect();
    (added.slot, gone)
}

pub(crate) fn assert_refused(refuse: impl Fn(&FakeHost, &ops::Added)) {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let slots = three_free_slots(&pool, &host, &me);
    refuse(&host, &slots[0]);
    let (kept, gone) = gone_after_add(&pool, &host, &me, &slots);
    assert_ne!(kept, slots[0].slot);
    assert!(!gone.contains(&slots[0].slot), "{gone:?}");
    assert!(slots[0].path.exists());
    assert!(pool.record(slots[0].slot).is_some());
    assert_eq!(gone.len(), 1, "{gone:?}");
}

pub(super) fn git_in(dir: &Path, args: &[&str]) -> String {
    dx_test_git::git_ok(dir, dir, args)
}

pub(super) fn commit_in(path: &Path, name: &str) {
    dx_testing::write(&path.join(name), "n\n");
    drop(dx_test_git::git_ok(path, path, &["add", name]));
    drop(dx_test_git::git_ok(
        path,
        path,
        &["commit", "--quiet", "-m", "local"],
    ));
}

pub(crate) fn rebuilt_state(slot: &Path) -> PathBuf {
    state::local_dir(slot).join(state::GENERATED)
}

pub(crate) fn ignore_dx_local(fixture: &Fixture) {
    let ignored = [&[".cache/dx/"], &state::RENDERED[..]].concat().join("\n");
    dx_testing::write(&fixture.main.join(".git/info/exclude"), &ignored);
}

#[cfg(unix)]
pub(crate) fn free_slot_with_read_only_ignored_tree(
    fixture: &Fixture,
    pool: &Pool,
    host: &FakeHost,
    me: &Who,
) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    ignore_dx_local(fixture);
    let first = ops::add(pool, host, me, &create("feature/a")).expect("add");
    let _unused67 = ops::release(pool, host, me, &first.path, false).expect("release");
    let target = fixture.main.join("bazel-out-target");
    fs::create_dir_all(&target).expect("target");
    symlink(&target, first.path.join("bazel-bin")).expect("link");
    let tree = rebuilt_state(&first.path).join("ob").join("first");
    fs::create_dir_all(&tree).expect("tree");
    fs::write(tree.join("out.txt"), "x").expect("output");
    fs::set_permissions(tree.join("out.txt"), Permissions::from_mode(0o444))
        .expect("read-only file");
    for dir in [&tree, &tree.parent().expect("ob").to_path_buf()] {
        fs::set_permissions(dir, Permissions::from_mode(0o555)).expect("read-only");
    }
    dx_test_scratch::obey_permissions();
    first.path
}

pub(crate) fn slot_one(listing: &ops::Listing) -> &ops::Row {
    listing
        .rows
        .iter()
        .find(|row| row.slot == Some(1))
        .expect("slot 1 is listed")
}

pub(crate) fn run_dx_in(pool: &Pool, slot: u32) -> SharedLease {
    lease::acquire_shared_at(&pool.busy_path(slot), time_left()).expect("busy lock")
}

pub(crate) fn output_base(roots: &Path, name: &str, workspace: &Path) -> PathBuf {
    let base = bazel_dir(roots, name);
    output_base_at(&base, workspace);
    base
}

pub(crate) fn output_base_at(base: &Path, workspace: &Path) {
    fs::create_dir_all(base.join("external")).expect("base");
    fs::write(
        base.join("DO_NOT_BUILD_HERE"),
        workspace.to_string_lossy().as_bytes(),
    )
    .expect("marker");
    fs::write(base.join("lock"), "").expect("lock");
}

// Why: Bazel names an output base in its output root after a hash; the hex digits of the name keep the order of the names.
pub(crate) fn bazel_dir(roots: &Path, name: &str) -> PathBuf {
    fs::create_dir_all(roots.join("install")).expect("installs");
    let hashed: String = if cfg!(windows) {
        name.bytes()
            .map(|byte| match byte {
                b'a'..=b'z' => char::from(byte),
                b'0'..=b'9' => char::from(byte - b'0' + b'k'),
                _ => 'a',
            })
            .chain(iter::repeat('a'))
            .take(8)
            .collect()
    } else {
        md5_like(name)
    };
    roots.join(hashed)
}

fn md5_like(name: &str) -> String {
    assert!(name.len() <= 16, "{name} is too long for a hash");
    name.bytes()
        .flat_map(|byte| [byte >> 4, byte & 15])
        .filter_map(|digit| char::from_digit(digit.into(), 16))
        .chain(iter::repeat('0'))
        .take(32)
        .collect()
}

pub(crate) fn orphan_base(host: &FakeHost, roots: &Path, name: &str, workspace: &Path) -> PathBuf {
    let base = output_base(roots, name, workspace);
    let _unused = host
        .base_used
        .lock()
        .expect("base used")
        .insert(base.clone(), host.now() - 8 * DAY);
    base
}

pub(crate) fn name_a_server(base: &Path) {
    let server = base.join("server");
    fs::create_dir_all(&server).expect("server dir");
    fs::write(server.join("server.pid.txt"), "71").expect("server pid");
}

pub(crate) fn emptied(base: &Path) -> bool {
    fs::read_dir(base)
        .expect("output base")
        .all(|entry| entry.expect("entry").file_name() == "lock")
}

pub(crate) fn tagged_cache(slot: &Path, name: &str) -> PathBuf {
    let dir = state::local_dir(slot).join(name);
    fs::create_dir_all(&dir).expect("cache dir");
    fs::write(
        dir.join("CACHEDIR.TAG"),
        "Signature: 8a477f597d28d172789f06886806bc55\n# test\n",
    )
    .expect("tag");
    fs::write(dir.join("dx"), "binary").expect("payload");
    dir
}

pub(crate) fn cache_fixture(
    fixture: &Fixture,
    host: &FakeHost,
    pool: &Pool,
) -> (PathBuf, PathBuf, PathBuf) {
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let left_value = ops::add(pool, host, &me, &create("feature/a")).expect("a");
    let held = ops::add(pool, host, &me, &create("feature/c")).expect("c");
    let _unused109 = ops::release(pool, host, &me, &left_value.path, true).expect("release a");
    (
        tagged_cache(&left_value.path, "launcher"),
        tagged_cache(&held.path, "launcher"),
        left_value.path,
    )
}

pub(crate) fn ignore_user_bazelrc(fixture: &Fixture) {
    push_file_names(fixture, &[".gitignore"], "user.bazelrc\n");
}

pub(crate) fn include_files(fixture: &Fixture, names: &str) {
    push_file_names(fixture, &[".gitignore", ".worktreeinclude"], names);
}

fn push_file_names(fixture: &Fixture, lists: &[&str], names: &str) {
    for list in lists {
        fs::write(fixture.main.join(list), names).expect("list");
    }
    dx_test_git::commit_all(&fixture.main, &fixture.main, "include");
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["push", "--quiet", "origin", "main"],
    ));
}

pub(crate) fn with_slot_settings(user: &str) -> String {
    format!(
        "# dx: worktree slot settings begin\n{SLOT_RC_LINE}\n# dx: worktree slot settings end\n{user}"
    )
}

#[cfg(target_os = "linux")]
pub(crate) fn odd_file(fixture: &Fixture) -> OsString {
    let name = OsString::from_vec(b"odd\xff.txt".to_vec());
    fs::write(fixture.main.join(&name), "n\n").expect("odd file");
    dx_test_git::commit_all(&fixture.main, &fixture.main, "odd file");
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["push", "--quiet", "origin", "HEAD:main"],
    ));
    name
}

pub(crate) fn hand_checkout(fixture: &Fixture, name: &str) -> PathBuf {
    let hand = fixture.cache.parent().expect("parent").join(name);
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            name,
            &hand.to_string_lossy(),
        ],
    ));
    hand
}

pub(crate) fn detached_checkout(fixture: &Fixture, name: &str, rev: &str) -> PathBuf {
    let hand = fixture.cache.parent().expect("parent").join(name);
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &[
            "worktree",
            "add",
            "--quiet",
            "--detach",
            &hand.to_string_lossy(),
            rev,
        ],
    ));
    hand
}

pub(crate) fn age_checkout(checkout: &Path, secs: u64) {
    let admin = PathBuf::from(dx_test_git::git_ok(
        checkout,
        checkout,
        &["rev-parse", "--absolute-git-dir"],
    ));
    for name in ["HEAD", "index", "logs/HEAD"] {
        let file = admin.join(name);
        if file.exists() {
            set_time(&file, secs);
        }
    }
}

pub(crate) fn outlive_grace(host: &FakeHost) {
    let real = time::SystemTime::now()
        .duration_since(time::UNIX_EPOCH)
        .expect("clock")
        .as_secs();
    let ahead = real
        .checked_add(ops::EXTERNAL_GRACE_SECS.saturating_mul(2))
        .expect("in range");
    host.clock.store(ahead, Ordering::SeqCst);
}

pub(super) fn kept_reason(plan: &ops::PrunePlan, path: &Path) -> Option<&'static str> {
    plan.kept_externals
        .iter()
        .find(|item| item.path == path)
        .map(|item| item.reason)
}

pub(crate) fn merge_into_main(fixture: &Fixture, checkout: &Path) {
    for (dir, args) in [
        (checkout, vec!["add", "."]),
        (checkout, vec!["commit", "--quiet", "-m", "merged work"]),
        (checkout, vec!["push", "--quiet", "-u", "origin", "merged"]),
        (&fixture.main, vec!["fetch", "--quiet", "origin"]),
        (
            &fixture.main,
            vec!["merge", "--quiet", "--ff-only", "origin/merged"],
        ),
        (&fixture.main, vec!["push", "--quiet", "origin", "HEAD"]),
    ] {
        drop(dx_test_git::git_ok(dir, dir, &args));
    }
}

pub(crate) fn tracking_checkout(fixture: &Fixture, name: &str, upstream: &str) -> PathBuf {
    let hand = fixture.cache.parent().expect("parent").join(name);
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &[
            "worktree",
            "add",
            "--quiet",
            "--track",
            "-b",
            name,
            &hand.to_string_lossy(),
            upstream,
        ],
    ));
    hand
}

pub(crate) fn upstream_deleted_checkout(fixture: &Fixture) -> PathBuf {
    let hand = hand_checkout(fixture, "topic");
    fs::write(hand.join("t.txt"), "t").expect("t");
    dx_test_git::commit_all(&hand, &hand, "topic");
    drop(dx_test_git::git_ok(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "topic"],
    ));
    drop(dx_test_git::git_ok(
        &hand,
        &hand,
        &["push", "--quiet", "origin", "topic:kept"],
    ));
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["push", "--quiet", "origin", "--delete", "topic"],
    ));
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["fetch", "--quiet", "--prune", "origin"],
    ));
    hand
}

pub(crate) fn idle_slot_with_base(
    fixture: &Fixture,
    host: &FakeHost,
    pool: &Pool,
) -> (ops::Added, PathBuf, PathBuf) {
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let slot = ops::add(pool, host, &me, &create("feature/a")).expect("a");
    let _unused229 = ops::release(pool, host, &me, &slot.path, true).expect("release");
    let base = output_base(&roots, "aaa", &slot.path);
    host.build_in(&base);
    host.advance(31 * DAY);
    let path = slot.path.clone();
    (slot, path, base)
}

pub(crate) fn physical(path: &Path) -> PathBuf {
    dx_path::without_verbatim(&fs::canonicalize(path).expect("canonical"))
}

pub(crate) fn two_stale_slots(pool: &Pool, host: &FakeHost) -> Vec<PathBuf> {
    host.live(10);
    host.live(11);
    let holders = [who("s1", 10), who("s2", 11)];
    let mut paths = Vec::new();
    for (holder, branch) in holders.iter().zip(["feature/a", "feature/b"]) {
        let added = ops::add(pool, host, holder, &create(branch)).expect("add");
        paths.push(added.path);
    }
    assert_ne!(paths[0], paths[1]);
    for (holder, path) in holders.iter().zip(&paths) {
        let _unused234 = ops::release(pool, host, holder, path, true).expect("release");
    }
    host.advance(31 * DAY);
    paths
}

pub(crate) fn set_time(path: &Path, secs: u64) {
    File::options()
        .write(true)
        .open(path)
        .expect("open")
        .set_modified(
            time::UNIX_EPOCH
                .checked_add(Duration::from_secs(secs))
                .expect("in range"),
        )
        .expect("set time");
}

pub(crate) fn downloads_of(roots: &Path) -> PathBuf {
    roots
        .join("cache")
        .join("repos")
        .join("v1")
        .join("content_addressable")
}

pub(crate) fn download(roots: &Path, key: &str, files: &[(&str, u64)]) -> PathBuf {
    let dir = downloads_of(roots).join("sha256").join(key);
    fs::create_dir_all(&dir).expect("entry");
    for &(name, secs) in files {
        fs::write(dir.join(name), vec![0u8; 10]).expect("file");
        set_time(&dir.join(name), secs);
    }
    dir
}

pub(crate) fn download_host(fixture: &Fixture) -> (FakeHost, PathBuf) {
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.advance(40 * DAY);
    (host, roots)
}

pub(crate) fn entry_dirs(plan: &ops::PrunePlan) -> Vec<PathBuf> {
    plan.downloads
        .iter()
        .flat_map(|downloads| downloads.entries.iter().map(|entry| entry.dir.clone()))
        .collect()
}

pub(crate) fn install_base(root: &Path, name: &str) -> PathBuf {
    install_base_at(
        root,
        name,
        time::SystemTime::now()
            .checked_sub(Duration::from_hours(2))
            .expect("in range"),
    )
}

pub(crate) fn install_dir(root: &Path, name: &str) -> PathBuf {
    root.join("install").join(md5_like(name))
}

pub(crate) fn install_base_at(root: &Path, name: &str, used: time::SystemTime) -> PathBuf {
    install_at(install_dir(root, name), used)
}

fn collect_as_bazel(installs: &Path) {
    for entry in fs::read_dir(installs).expect("installs") {
        let dir = entry.expect("entry").path();
        if dir.extension().is_some_and(|end| end == "deleted") {
            fs::remove_dir_all(dir).expect("collect");
        }
    }
}

pub(crate) fn install_at(dir: PathBuf, used: time::SystemTime) -> PathBuf {
    fs::create_dir_all(dir.join("embedded_tools")).expect("install base");
    fs::write(dir.join("A-server.jar"), "jar").expect("server jar");
    dx_test_scratch::set_modified(&dir, used).expect("age");
    dir
}

pub(crate) fn held_slot_with_base(
    fixture: &Fixture,
    host: &FakeHost,
    pool: &Pool,
    branch: &str,
    session: &str,
    pid: u32,
) -> (PathBuf, PathBuf) {
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.live(pid);
    let added = ops::add(pool, host, &who(session, pid), &create(branch)).expect("add");
    let base = output_base(&roots, session, &added.path);
    (added.path, base)
}

pub(crate) fn slot_held(pool: &Pool, path: &Path) -> bool {
    pool.record(pool.slot_of(path).expect("slot"))
        .is_some_and(|record| record.held)
}

pub(crate) fn released_paths(pruned: &ops::Pruned) -> Vec<PathBuf> {
    released_paths_of(&pruned.plan)
}

pub(crate) fn released_paths_of(plan: &ops::PrunePlan) -> Vec<PathBuf> {
    plan.releases.iter().map(|slot| slot.path.clone()).collect()
}

pub(crate) fn command_clock() -> u64 {
    COMMAND_CLOCK.with(Cell::get)
}

pub(crate) fn run_dx_at(pool: &Pool, host: &FakeHost, path: &Path) -> BusyHold {
    COMMAND_CLOCK.with(|clock| clock.set(host.now()));
    let slot = pool.slot_of(path).expect("slot");
    let record = pool.record(slot).expect("record");
    let base = pool
        .slot_path(slot)
        .parent()
        .expect("pool base")
        .to_path_buf();
    hold_busy_at(&base, &record, time_left(), command_clock).expect("busy gate")
}

pub(crate) fn finish_dx_at(host: &FakeHost, held: BusyHold) {
    COMMAND_CLOCK.with(|clock| clock.set(host.now()));
    drop(held);
}

pub(crate) fn probe_gate(host: &FakeHost, pool: &Pool, slot: u32) {
    *host.busy_probe.lock().expect("probe") = Some(pool.busy_path(slot));
}

pub(crate) fn probed(host: &FakeHost) -> Vec<bool> {
    host.probed.lock().expect("probed").clone()
}

#[cfg(target_os = "linux")]
pub(crate) fn scan_own_namespace(caller: u32) -> Processes {
    let proc_root = Path::new("/proc");
    fs::read_link(proc_root.join("self").join("ns").join("pid")).map_or_else(
        |_| Processes::unknown(),
        |namespace| crate::host::linux_scan(proc_root, caller, namespace.as_os_str()),
    )
}

pub(crate) fn block(host: &FakeHost, path: &Path, blocker: Blocker) {
    match blocker {
        Blocker::Occupied => host.occupy(&path.join("src")),
        Blocker::Doubtful => host.doubtful.store(true, Ordering::SeqCst),
        Blocker::Blind => host.blind.store(true, Ordering::SeqCst),
        Blocker::Dirty => fs::write(path.join("wip.txt"), "x").expect("wip"),
        Blocker::Ignored => {
            let common = dx_test_git::git_ok(
                path,
                path,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            );
            let info = PathBuf::from(common.trim()).join("info");
            fs::create_dir_all(&info).expect("info");
            fs::write(info.join("exclude"), "scratch.log\n").expect("exclude");
            fs::write(path.join("scratch.log"), "x").expect("ignored");
        }
        Blocker::NoGit => fs::remove_file(path.join(".git")).expect("no .git"),
        Blocker::Operation => {
            let admin = dx_test_git::git_ok(path, path, &["rev-parse", "--absolute-git-dir"]);
            fs::create_dir_all(PathBuf::from(admin.trim()).join("rebase-merge")).expect("rebase");
        }
        Blocker::Unpushed => {
            drop(dx_test_git::git_ok(
                path,
                path,
                &["checkout", "--quiet", "--detach"],
            ));
            fs::write(path.join("local.txt"), "x").expect("local");
            drop(dx_test_git::git_ok(path, path, &["add", "local.txt"]));
            drop(dx_test_git::git_ok(
                path,
                path,
                &["commit", "--quiet", "-m", "local only"],
            ));
        }
    }
}

pub(crate) fn stale_pair(pool: &Pool, host: &FakeHost) -> (PathBuf, PathBuf) {
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(pool, host, &me, &create("feature/a")).expect("a");
    let second = ops::add(pool, host, &me, &create("feature/b")).expect("b");
    for added in [&first, &second] {
        let _unused = ops::release(pool, host, &me, &added.path, true).expect("release");
    }
    host.advance(31 * DAY);
    (first.path, second.path)
}

pub(crate) fn bazelisk_host(fixture: &Fixture, pin: &str) -> (FakeHost, PathBuf) {
    let host = FakeHost::new();
    host.advance(40 * DAY);
    let home = fixture.cache.with_file_name("bazelisk");
    *host.bazelisk.lock().expect("bazelisk") = Some(Bazelisk::new(home.clone(), None));
    fs::write(fixture.main.join(".bazelversion"), pin).expect("bazelversion");
    (host, home)
}

pub(crate) fn bazel_binary(home: &Path, fork: &str, version: &str, hash: &str) -> PathBuf {
    let downloads = home.join("downloads");
    let metadata = bazel_metadata(home, fork, version);
    fs::create_dir_all(metadata.parent().expect("a parent")).expect("mkdir");
    fs::write(&metadata, hash).expect("metadata");
    dx_test_scratch::write(&downloads, &format!("sha256/{hash}/bin/bazel"), "bin").unwrap();
    set_time(&metadata, STALE);
    downloads.join("sha256").join(hash)
}

pub(crate) fn bazel_metadata(home: &Path, fork: &str, version: &str) -> PathBuf {
    home.join("downloads")
        .join("metadata")
        .join(fork)
        .join(format!("bazel-{version}-linux-x86_64"))
}

pub(super) fn bazel_rows(plan: &ops::PrunePlan) -> Vec<PathBuf> {
    plan.bases
        .iter()
        .filter(|base| base.owner == ops::BaseOwner::Bazel)
        .map(|base| base.dir.clone())
        .collect()
}
