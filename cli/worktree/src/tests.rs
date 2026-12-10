use super::bazelisk::Bazelisk;
use super::host::{DiskSpace, Host, Processes, Seen, Server, resolved, same_path};
use super::ops::{self, AddRequest, State};
use super::pool::{BusyHold, Pool, Who, hold_busy_at};
use crate::git;
use crate::hook;
use crate::hook::Guard;
use crate::keep::keep;
use crate::ops::PruneBase;
use crate::ops::PruneCache;
use crate::ops::PruneExternal;
use crate::ops::PruneKept;
use crate::ops::PruneKeptBase;
use crate::ops::PruneSkippedCache;
use crate::ops::PruneSkippedSlot;
use crate::pool::Record;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use core::cell::Cell;
use core::sync::atomic::AtomicUsize;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use core::time::Duration;
use dx_atomic_fs::lease;
use dx_atomic_fs::lease::SharedLease;
#[cfg(target_os = "linux")]
use dx_os_sys::process::{SIGKILL, signal};
use dx_path::state;
use dx_process_core::capture;
use std::fs;
use std::fs::File;
#[cfg(unix)]
use std::fs::Permissions;
#[cfg(target_os = "linux")]
use std::io::BufReader;
#[cfg(unix)]
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process;
use std::sync::Barrier;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::mpsc;
use std::thread;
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

pub(crate) struct FakeHost {
    pub alive: Mutex<BTreeSet<u32>>,
    pub base_used: Mutex<BTreeMap<PathBuf, u64>>,
    pub bazelisk: Mutex<Option<Bazelisk>>,
    pub blind: AtomicBool,
    pub boot: Mutex<Option<String>>,
    pub busy_probe: Mutex<Option<PathBuf>>,
    pub clock: AtomicU64,
    pub disk_cache: Mutex<Option<PathBuf>>,
    pub disk_calls: Mutex<Vec<PathBuf>>,
    pub disks: Mutex<Vec<(PathBuf, DiskSpace)>>,
    pub doubtful: AtomicBool,
    pub edit_on_scan: Mutex<Option<PathBuf>>,
    pub footprint: Mutex<BTreeMap<u32, u64>>,
    pub idle: Mutex<BTreeMap<u32, Option<bool>>>,
    pub max_slots: AtomicUsize,
    pub memory: Mutex<(Option<u64>, Option<u64>)>,
    pub slot_rc: Mutex<Vec<String>>,
    pub slot_rc_reads: Mutex<Vec<String>>,
    pub occupied: Arc<Mutex<Vec<PathBuf>>>,
    pub on_remove: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    pub on_scan: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    pub on_shutdown: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    pub probed: Mutex<Vec<bool>>,
    pub ps_missing: AtomicBool,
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
    pub stuck: Mutex<BTreeSet<PathBuf>>,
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

    pub(crate) fn kill(&self, pid: u32) {
        let _unused8 = self.alive.lock().expect("alive").remove(&pid);
    }

    pub(crate) fn live(&self, pid: u32) {
        let _unused7 = self.alive.lock().expect("alive").insert(pid);
    }

    pub(crate) fn new() -> Self {
        Self {
            clock: AtomicU64::new(1_000_000),
            alive: Mutex::new(BTreeSet::new()),
            base_used: Mutex::new(BTreeMap::new()),
            bazelisk: Mutex::new(None),
            blind: AtomicBool::new(false),
            starts: Mutex::new(BTreeMap::new()),
            boot: Mutex::new(None),
            busy_probe: Mutex::new(None),
            probed: Mutex::new(Vec::new()),
            shutdowns: Mutex::new(Vec::new()),
            space: Mutex::new(Vec::new()),
            disks: Mutex::new(Vec::new()),
            doubtful: AtomicBool::new(false),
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
            ps_missing: AtomicBool::new(false),
            shutdown_fails: AtomicBool::new(false),
            stuck: Mutex::new(BTreeSet::new()),
            idle: Mutex::new(BTreeMap::new()),
            used: Mutex::new(BTreeMap::new()),
            footprint: Mutex::new(BTreeMap::new()),
            stopped: Mutex::new(Vec::new()),
            edit_on_scan: Mutex::new(None),
            occupied: Arc::new(Mutex::new(Vec::new())),
            on_remove: Mutex::new(None),
            on_scan: Mutex::new(None),
            on_shutdown: Mutex::new(None),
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

    fn max_slots(&self) -> usize {
        self.max_slots.load(Ordering::SeqCst)
    }

    fn memory_available(&self) -> Option<u64> {
        self.memory.lock().expect("memory").1
    }

    fn memory_total(&self) -> Option<u64> {
        self.memory.lock().expect("memory").0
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
        self.roots.lock().expect("roots").clone()
    }

    fn process_alive(&self, pid: u32) -> bool {
        self.alive.lock().expect("alive").contains(&pid)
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
        let occupied = self.occupied.lock().expect("occupied");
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
        if self.stuck.lock().expect("stuck").contains(path) {
            fs::create_dir_all(path).expect("stuck path");
            return false;
        }
        dx_process::remove_tree(path)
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

    fn slot_rc(&self, checkout: &Path) -> Vec<String> {
        let read = fs::read_to_string(checkout.join("user.bazelrc")).unwrap_or_default();
        self.slot_rc_reads.lock().expect("reads").push(read);
        self.slot_rc.lock().expect("slot rc").clone()
    }
}

pub(crate) struct Fixture {
    pub _scratch: tempfile::TempDir,
    pub cache: PathBuf,
    pub main: PathBuf,
}

impl Fixture {
    pub(crate) fn clone_origin(&self) -> PathBuf {
        let root = self.cache.parent().expect("parent");
        let clone = root.join("other");
        let _unused28 = dx_test_scratch::git(
            root,
            root,
            &[
                "clone",
                "--quiet",
                &root.join("origin.git").to_string_lossy(),
                &clone.to_string_lossy(),
            ],
        )
        .unwrap();
        clone
    }

    #[cfg(unix)]
    pub(crate) fn linked() -> Self {
        let fixture = Self::new();
        let real = fixture.cache.with_file_name("real-cache");
        fs::create_dir_all(&real).expect("real cache");
        symlink(&real, &fixture.cache).expect("cache link");
        fixture
    }

    pub(crate) fn new() -> Self {
        let scratch = tempfile::tempdir().expect("tempdir");
        let root = dx_path::without_verbatim(&fs::canonicalize(scratch.path()).expect("canonical"));
        let origin = root.join("origin.git");
        let main = root.join("repo");
        let cache = root.join("cache");
        let template = template();
        copy_tree(&template.join("origin.git"), &origin);
        copy_tree(&template.join("repo"), &main);
        let config = main.join(".git").join("config");
        let text = fs::read_to_string(&config).expect("template config");
        let template_url = config_value(&template.join("origin.git"));
        assert_eq!(
            text.matches(&template_url).count(),
            1,
            "the template config names its origin once: {text}"
        );
        fs::write(&config, text.replace(&template_url, &config_value(&origin)))
            .expect("point the copy at its own origin");
        Self {
            _scratch: scratch,
            main,
            cache,
        }
    }

    pub(crate) fn pool(&self) -> Pool {
        Pool::open(&self.main, &self.cache).expect("pool opens")
    }

    pub(crate) fn separate() -> Self {
        let fixture = Self::new();
        let root = fixture.cache.parent().expect("root").to_path_buf();
        let sep = root.join("sep");
        let _unused26 = dx_test_scratch::git(
            &root,
            &root,
            &[
                "clone",
                "--quiet",
                &format!("--separate-git-dir={}", root.join("store.git").display()),
                &root.join("origin.git").to_string_lossy(),
                &sep.to_string_lossy(),
            ],
        )
        .unwrap();
        let main = fs::canonicalize(&sep).expect("canonical sep");
        let _unused27 =
            dx_test_scratch::git(&main, &main, &["remote", "set-head", "origin", "main"]).unwrap();
        Self { main, ..fixture }
    }

    pub(crate) fn submodule() -> Self {
        let fixture = Self::new();
        let root = fixture.cache.parent().expect("root").to_path_buf();
        let outer = root.join("super");
        fs::create_dir_all(&outer).expect("super dir");
        let _unused21 = dx_test_scratch::git(
            &outer,
            &outer,
            &["init", "--quiet", "--initial-branch=main"],
        )
        .unwrap();
        let _unused22 = dx_test_scratch::git(
            &outer,
            &outer,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "--quiet",
                "add",
                &root.join("origin.git").to_string_lossy(),
                "mod",
            ],
        )
        .unwrap();
        let _unused23 =
            dx_test_scratch::git(&outer, &outer, &["commit", "--quiet", "-m", "add mod"]).unwrap();
        let main = fs::canonicalize(outer.join("mod")).expect("canonical mod");
        let _unused24 =
            dx_test_scratch::git(&main, &main, &["checkout", "--quiet", "main"]).unwrap();
        let _unused25 =
            dx_test_scratch::git(&main, &main, &["remote", "set-head", "origin", "main"]).unwrap();
        Self { main, ..fixture }
    }
}

#[cfg(target_os = "linux")]
pub(crate) struct ShellIn {
    pub caller: u32,
    pub shell: process::Child,
}

#[cfg(target_os = "linux")]
impl ShellIn {
    pub(crate) fn start(dir: &Path) -> Self {
        use std::io::BufRead as _;
        let mut shell = process::Command::new("sh")
            .args(["-c", "sleep 600 & echo $!; wait"])
            .current_dir(dir)
            .stdin(process::Stdio::null())
            .stdout(process::Stdio::piped())
            .spawn()
            .expect("shell");
        let mut line = String::new();
        let _read = BufReader::new(shell.stdout.take().expect("stdout"))
            .read_line(&mut line)
            .expect("caller pid");
        Self {
            shell,
            caller: line.trim().parse().expect("caller pid"),
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for ShellIn {
    fn drop(&mut self) {
        let caller = i32::try_from(self.caller).expect("pid");
        drop(signal(caller, SIGKILL));
        drop(self.shell.kill());
        drop(self.shell.wait());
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
            let scratch = dx_test_scratch::scratch("worktree-template").unwrap();
            let root =
                dx_path::without_verbatim(&fs::canonicalize(scratch.path()).expect("canonical"));
            build_template(&root);
            (scratch, root)
        })
        .1
}

pub(crate) fn build_template(root: &Path) {
    let origin = root.join("origin.git");
    let main = root.join("repo");
    fs::create_dir_all(&origin).expect("origin dir");
    let _unused12 = dx_test_scratch::git(
        &origin,
        &origin,
        &["init", "--bare", "--quiet", "--initial-branch=main"],
    )
    .unwrap();
    fs::create_dir_all(&main).expect("main dir");
    let _unused13 =
        dx_test_scratch::git(&main, &main, &["init", "--quiet", "--initial-branch=main"]).unwrap();
    for (repo, hooks) in [
        (&origin, origin.join("hooks")),
        (&main, main.join(".git").join("hooks")),
    ] {
        let _unused14 =
            dx_test_scratch::git(repo, repo, &["config", "maintenance.auto", "false"]).unwrap();
        for sample in fs::read_dir(&hooks).expect("hooks") {
            fs::remove_file(sample.expect("sample").path()).expect("drop sample hook");
        }
    }
    fs::write(main.join("a.txt"), "one\n").expect("write");
    fs::write(main.join("MODULE.bazel.lock"), "{}\n").expect("lock");
    let _unused15 = dx_test_scratch::git(&main, &main, &["add", "."]).unwrap();
    let _unused16 =
        dx_test_scratch::git(&main, &main, &["commit", "--quiet", "-m", "first"]).unwrap();
    let _unused17 = dx_test_scratch::git(
        &main,
        &main,
        &["remote", "add", "origin", &origin.to_string_lossy()],
    )
    .unwrap();
    let _unused18 =
        dx_test_scratch::git(&main, &main, &["push", "--quiet", "-u", "origin", "main"]).unwrap();
    let _unused19 =
        dx_test_scratch::git(&main, &main, &["remote", "set-head", "origin", "main"]).unwrap();
}

pub(crate) fn config_value(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
}

pub(crate) fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("copy dir");
    for found in fs::read_dir(from).expect("read template") {
        let entry = found.expect("template entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("entry type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            let _unused20 = fs::copy(entry.path(), &target).expect("copy template file");
        }
    }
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

pub(crate) fn forced(branch: &str) -> AddRequest {
    AddRequest {
        force: true,
        ..existing(branch)
    }
}

#[test]
fn add_leases_a_slot_outside_the_repo_and_checks_out_the_branch() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(added.slot, 1);
    assert!(!added.reused);
    assert_eq!(added.base.as_deref(), Some("origin/main"));
    assert!(added.path.starts_with(&fixture.cache));
    assert!(!added.path.starts_with(&fixture.main));
    assert_eq!(
        dx_test_scratch::git(&added.path, &added.path, &["branch", "--show-current"]).unwrap(),
        "feature/a"
    );
    assert!(added.path.join("a.txt").is_file());
    let listing = ops::list(&pool, &host, false).expect("list");
    let row = listing
        .rows
        .iter()
        .find(|row| row.slot == Some(1))
        .expect("slot row");
    assert_eq!(row.state, State::Held);
    assert_eq!(row.branch.as_deref(), Some("feature/a"));
    assert_eq!(ops::path_of(&pool, "feature/a").expect("path"), added.path);
}

pub(crate) fn assert_leases_a_slot(fixture: &Fixture) {
    let pool = fixture.pool();
    assert_eq!(pool.main, fixture.main);
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(added.slot, 1);
    assert_eq!(
        dx_test_scratch::git(&added.path, &added.path, &["branch", "--show-current"]).unwrap(),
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

#[test]
fn add_leases_a_slot_in_a_submodule_checkout() {
    assert_leases_a_slot(&Fixture::submodule());
}

#[test]
fn add_leases_a_slot_in_a_separate_git_dir_clone() {
    assert_leases_a_slot(&Fixture::separate());
}

#[test]
fn same_named_repositories_opening_together_get_separate_pools() {
    let fixture = Fixture::new();
    let root = fixture.cache.parent().expect("root").to_path_buf();
    let origin = root.join("origin.git").to_string_lossy().into_owned();
    let mains: Vec<PathBuf> = ["one", "two"]
        .iter()
        .map(|side| {
            let main = root.join(side).join("shared");
            fs::create_dir_all(&main).expect("parent");
            let _unused29 = dx_test_scratch::git(
                &root,
                &root,
                &["clone", "--quiet", &origin, &main.to_string_lossy()],
            )
            .unwrap();
            fs::canonicalize(main).expect("canonical")
        })
        .collect();
    let gate = Barrier::new(mains.len());
    let bases: Vec<PathBuf> = thread::scope(|scope| {
        let handles: Vec<_> = mains
            .iter()
            .map(|main| {
                let (barrier, cache) = (&gate, &fixture.cache);
                scope.spawn(move || {
                    let _unused30 = barrier.wait();
                    Pool::open(main, cache).expect("pool opens").base
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle_value| handle_value.join().expect("join"))
            .collect()
    });
    assert_ne!(bases[0], bases[1]);
}

#[test]
fn open_refuses_a_bare_repository() {
    let fixture = Fixture::new();
    let origin = fixture.main.with_file_name("origin.git");
    let refused = Pool::open(&origin, &fixture.cache).expect_err("bare");
    assert_eq!(refused.code, "bare_repository");
    assert!(
        refused.message.contains("without --bare"),
        "{}",
        refused.message
    );
}

#[test]
fn hook_parse_refusal_names_stdin() {
    let refused = hook::parse("").expect_err("empty");
    assert_eq!(refused.code, "bad_hook_input");
    assert!(refused.message.contains("on stdin"), "{}", refused.message);
}

#[test]
fn hook_event_names_are_stable() {
    let events = hook::Kind::ALL.map(hook::Kind::event);
    assert_eq!(
        events,
        [
            Some("WorktreeCreate"),
            Some("WorktreeRemove"),
            Some("SubagentStop"),
            Some("PreToolUse"),
            None
        ]
    );
}

#[test]
fn open_refuses_a_linked_worktree_of_a_bare_repository() {
    let fixture = Fixture::new();
    let origin = fixture.main.with_file_name("origin.git");
    let linked = fixture.main.with_file_name("bare-linked");
    let _unused31 = dx_test_scratch::git(
        &origin,
        &origin,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "feature/bare",
            &linked.to_string_lossy(),
            "main",
        ],
    )
    .unwrap();
    let refused = Pool::open(&linked, &fixture.cache).expect_err("bare linked");
    assert_eq!(refused.code, "bare_repository");
    assert!(
        refused.message.contains("without --bare"),
        "{}",
        refused.message
    );
}

#[test]
fn open_refuses_a_directory_outside_git() {
    let outside = tempfile::tempdir().expect("tempdir");
    let cache = outside.path().join("cache");
    let refused = Pool::open(outside.path(), &cache).expect_err("not a repo");
    assert_eq!(refused.code, "not_a_repository");
    assert!(refused.usage);
    assert!(
        refused
            .message
            .contains("run dx worktree from a git checkout"),
        "{}",
        refused.message
    );
}

#[test]
fn parse_checkouts_marks_bare_entries() {
    let found = git::parse_checkouts(
        "worktree /r/origin.git\nbare\n\nworktree /r/slot\nHEAD abc\nbranch refs/heads/a\n",
    );
    assert_eq!(found.len(), 2);
    assert!(found[0].bare);
    assert!(!found[1].bare);
    assert_eq!(found[1].branch.as_deref(), Some("a"));
}

#[test]
fn add_warns_when_origin_cannot_be_fetched() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let missing = fixture.main.parent().expect("root").join("missing.git");
    let _unused32 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["remote", "set-url", "origin", &missing.to_string_lossy()],
    )
    .unwrap();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(added.warnings.len(), 1, "{:?}", added.warnings);
    assert_eq!(added.warnings[0].code, "fetch_failed");
    assert_eq!(
        dx_test_scratch::git(&added.path, &added.path, &["branch", "--show-current"]).unwrap(),
        "feature/a"
    );
}

#[test]
fn add_has_no_warnings_when_origin_fetches() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert!(added.warnings.is_empty(), "{:?}", added.warnings);
}

#[test]
fn add_warns_when_the_holder_pid_is_gone() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(added.warnings.len(), 1, "{:?}", added.warnings);
    assert_eq!(added.warnings[0].code, "holder_gone");
    assert_eq!(pool.records()[0].pid, Some(10));
    assert!(pool.records()[0].held);
}

#[test]
fn re_adding_a_held_branch_renews_a_dead_holder_pid() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.kill(10);
    host.advance(ops::STOP_GRACE_SECS);
    host.live(11);
    let again = ops::add(&pool, &host, &who("s1", 11), &existing("feature/a")).expect("re-add");
    assert!(again.reused);
    assert_eq!(again.warnings.len(), 1, "{:?}", again.warnings);
    assert_eq!(again.warnings[0].code, "holder_renewed");
    let record = pool
        .records()
        .into_iter()
        .find(|reader| reader.slot == first.slot)
        .expect("record");
    assert_eq!(record.pid, Some(11));
    host.live(20);
    let other = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("add b");
    assert_ne!(other.slot, first.slot);
}

#[test]
fn re_adding_does_not_renew_a_live_holder() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.live(11);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let again = ops::add(&pool, &host, &who("s1", 11), &existing("feature/a")).expect("re-add");
    assert!(again.warnings.is_empty(), "{:?}", again.warnings);
    let record = pool
        .records()
        .into_iter()
        .find(|reader| reader.slot == first.slot)
        .expect("record");
    assert_eq!(record.pid, Some(10));
}

#[test]
fn another_session_cannot_renew() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.kill(10);
    host.advance(ops::STOP_GRACE_SECS);
    host.live(20);
    let other = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a"));
    let renewed = other
        .iter()
        .any(|added| added.warnings.iter().any(|w| w.code == "holder_renewed"));
    assert!(!renewed, "{other:?}");
    let record = pool
        .records()
        .into_iter()
        .find(|reader| reader.slot == first.slot)
        .expect("record");
    assert_ne!(record.session.as_deref(), Some("s1"));
}

#[test]
fn re_adding_a_held_branch_does_not_fetch_origin() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let missing = fixture.main.parent().expect("root").join("missing.git");
    let _unused33 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["remote", "set-url", "origin", &missing.to_string_lossy()],
    )
    .unwrap();
    let again = ops::add(&pool, &host, &who("s1", 10), &existing("feature/a")).expect("re-add");
    assert!(again.reused);
    assert_eq!(again.path, first.path);
    assert!(again.base.is_none());
    assert!(again.warnings.is_empty(), "{:?}", again.warnings);
    let other = ops::add(&pool, &host, &who("s1", 10), &create("feature/b")).expect("add b");
    assert_eq!(other.warnings.len(), 1, "{:?}", other.warnings);
    assert_eq!(other.warnings[0].code, "fetch_failed");
}

#[test]
fn release_frees_the_slot_and_the_next_add_reuses_it_without_leftovers() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    ignore_dx_local(&fixture);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    fs::create_dir_all(rebuilt_state(&first.path)).expect("state");
    fs::write(rebuilt_state(&first.path).join("scratch.log"), "x").expect("scratch");
    let _unused34 = dx_test_scratch::git(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    )
    .unwrap();
    let released = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    assert_eq!(released.slot, Some(1));
    assert_eq!(
        dx_test_scratch::git(&first.path, &first.path, &["branch", "--show-current"]).unwrap(),
        ""
    );
    let row = ops::list(&pool, &host, false)
        .expect("list")
        .rows
        .into_iter()
        .find(|row| row.slot == Some(1))
        .expect("row");
    assert_eq!(row.state, State::Free);
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("add b");
    assert_eq!(second.slot, 1);
    assert_eq!(second.path, first.path);
    assert!(!rebuilt_state(&second.path).exists());
    assert_eq!(
        dx_test_scratch::git(&second.path, &second.path, &["branch", "--show-current"]).unwrap(),
        "feature/b"
    );
}

#[test]
fn release_frees_a_slot_whose_lease_record_is_missing() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused35 = dx_test_scratch::git(
        &added.path,
        &added.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    )
    .unwrap();
    pool.remove(added.slot);
    let released = ops::release(&pool, &host, &me, &added.path, false).expect("release");
    assert_eq!(released.slot, Some(added.slot));
    assert!(!released.already_free);
    assert_eq!(
        dx_test_scratch::git(&added.path, &added.path, &["branch", "--show-current"]).unwrap(),
        ""
    );
    let row = ops::list(&pool, &host, false)
        .expect("list")
        .rows
        .into_iter()
        .find(|row| row.slot == Some(added.slot))
        .expect("row");
    assert_eq!(row.state, State::Free);
}

#[test]
fn release_succeeds_when_the_slot_directory_is_already_gone() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    fs::remove_dir_all(&added.path).expect("remove slot");
    let released = ops::release(&pool, &host, &me, &added.path, false).expect("release");
    assert!(released.already_free);
    assert!(pool.record(added.slot).is_none());
    let _unused36 = ops::release(&pool, &host, &me, &added.path, false).expect("release again");
}

#[test]
fn release_of_a_free_slot_with_its_directory_gone_lets_add_reuse_the_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused37 = ops::release(&pool, &host, &me, &added.path, false).expect("free the slot");
    fs::remove_dir_all(&added.path).expect("remove slot");
    let released = ops::release(&pool, &host, &me, &added.path, false).expect("release");
    assert!(released.already_free);
    let again = ops::add(&pool, &host, &me, &create("feature/b")).expect("add again");
    assert_eq!(again.slot, added.slot);
    assert!(again.path.exists());
}

#[test]
fn release_of_a_live_holders_slot_whose_directory_is_gone_drops_the_lease() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    fs::remove_dir_all(&added.path).expect("remove slot");
    let released = ops::release(&pool, &host, &who("s2", 20), &added.path, false).expect("release");
    assert!(released.already_free);
    assert!(pool.record(added.slot).is_none());
}

#[test]
fn open_slot_finds_the_pool_of_a_deleted_slot_directory() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    fs::remove_dir_all(&added.path).expect("remove slot");
    let found = Pool::open_slot(&added.path).expect("pool found");
    let _unused38 =
        ops::release(&found, &host, &who("s2", 20), &added.path, true).expect("force release");
    assert!(pool.record(added.slot).is_none());
}

pub(crate) fn marker_pool(marker: Option<&str>, main_exists: bool) -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::tempdir().expect("tempdir");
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

#[test]
fn open_slot_needs_no_git_only_the_marker_and_the_main_checkout() {
    let (_scratch, gone) = marker_pool(Some("\n"), true);
    assert!(Pool::open_slot(&gone).is_some());
}

#[test]
fn open_slot_accepts_a_crlf_marker() {
    let (_scratch, gone) = marker_pool(Some("\r\n"), true);
    assert!(Pool::open_slot(&gone).is_some());
}

#[test]
fn open_slot_refuses_a_missing_marker() {
    let (_scratch, gone) = marker_pool(None, true);
    assert!(Pool::open_slot(&gone).is_none());
}

#[test]
fn open_slot_refuses_a_marker_whose_main_checkout_is_gone() {
    let (_scratch, gone) = marker_pool(Some("\n"), false);
    assert!(Pool::open_slot(&gone).is_none());
}

#[test]
fn open_slot_refuses_a_relative_marker() {
    let (_scratch, gone) = marker_pool(Some(".\n"), true);
    assert!(Pool::open_slot(&gone).is_none());
}

#[test]
fn prune_apply_clears_a_held_lease_whose_directory_is_gone() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    fs::remove_dir_all(&added.path).expect("remove slot");
    let _unused39 = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(pool.record(added.slot).is_none());
}

#[test]
fn release_of_a_record_less_slot_keeps_the_holder_check() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let other = who("s2", 20);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    pool.remove(added.slot);
    fs::write(added.path.join("b.txt"), "new\n").expect("write");
    let _unused40 = dx_test_scratch::git(&added.path, &added.path, &["add", "."]).unwrap();
    let _unused41 = dx_test_scratch::git(
        &added.path,
        &added.path,
        &["commit", "--quiet", "-m", "local"],
    )
    .unwrap();
    let err = ops::release(&pool, &host, &other, &added.path, false).expect_err("refused");
    assert_eq!(err.code, "slot_leased");
    assert_eq!(
        dx_test_scratch::git(&added.path, &added.path, &["branch", "--show-current"]).unwrap(),
        "feature/a"
    );
    let _unused42 = ops::release(&pool, &host, &other, &added.path, true).expect("forced");
}

#[test]
fn release_refuses_uncommitted_changes_unless_forced() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    fs::write(added.path.join("a.txt"), "changed\n").expect("edit");
    let refused = ops::release(&pool, &host, &me, &added.path, false).expect_err("dirty");
    assert_eq!(refused.code, "dirty_slot");
    assert!(!refused.usage);
    let forced = ops::release(&pool, &host, &me, &added.path, true).expect("forced");
    assert!(!forced.already_free);
}

#[test]
fn release_refuses_commits_that_are_on_no_remote_unless_forced() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    fs::write(added.path.join("b.txt"), "new\n").expect("write");
    let _unused43 = dx_test_scratch::git(&added.path, &added.path, &["add", "."]).unwrap();
    let _unused44 = dx_test_scratch::git(
        &added.path,
        &added.path,
        &["commit", "--quiet", "-m", "local"],
    )
    .unwrap();
    let refused = ops::release(&pool, &host, &me, &added.path, false).expect_err("unpushed");
    assert_eq!(refused.code, "unpushed_commits");
    let _unused45 = dx_test_scratch::git(
        &added.path,
        &added.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    )
    .unwrap();
    let _unused46 =
        ops::release(&pool, &host, &me, &added.path, false).expect("pushed work releases");
}

#[test]
fn release_of_a_slot_leased_to_another_live_session_is_a_usage_error() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let refused =
        ops::release(&pool, &host, &who("s2", 20), &added.path, false).expect_err("not yours");
    assert!(refused.usage);
    assert_eq!(refused.code, "slot_leased");
    assert!(refused.message.contains("s1"), "{}", refused.message);
    let _unused47 =
        ops::release(&pool, &host, &who("s2", 20), &added.path, true).expect("force overrides");
}

#[test]
fn a_stale_lease_does_not_release_the_slot_leased_again_after_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("worktree-a")).expect("a");
    let snapshot = pool.record(first.slot).expect("record");
    host.advance(120);
    let _unused48 = ops::release(&pool, &host, &me, &first.path, false).expect("release a");
    let again = ops::add(&pool, &host, &me, &create("worktree-c")).expect("c");
    assert_eq!(again.slot, first.slot);
    let shutdowns = host.shutdown_count();
    let refused = ops::release_lease(&pool, &host, &me, &snapshot).expect_err("stale");
    assert_eq!(refused.code, "lease_changed");
    assert!(!refused.usage);
    assert!(
        refused.message.contains("dx worktree list"),
        "{}",
        refused.message
    );
    let record = pool.record(first.slot).expect("record");
    assert!(record.held);
    assert_eq!(record.branch.as_deref(), Some("worktree-c"));
    assert_eq!(
        dx_test_scratch::git(&again.path, &again.path, &["branch", "--show-current"]).unwrap(),
        "worktree-c"
    );
    assert_eq!(host.shutdown_count(), shutdowns);
}

#[test]
fn another_live_agent_in_the_same_session_cannot_release_or_reuse_the_slot_without_force() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let first = agent("s1", "a1", 10);
    let second = agent("s1", "a2", 10);
    let added = ops::add(&pool, &host, &first, &create("feature/a")).expect("add");
    let _unused49 = dx_test_scratch::git(
        &added.path,
        &added.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    )
    .unwrap();
    let mine = ops::add(&pool, &host, &first, &existing("feature/a")).expect("mine");
    assert!(mine.reused);
    let refused = ops::release(&pool, &host, &second, &added.path, false).expect_err("not yours");
    assert_eq!(refused.code, "slot_leased");
    assert!(refused.message.contains("agent a1"), "{}", refused.message);
    let taken = ops::add(&pool, &host, &second, &existing("feature/a")).expect_err("not yours");
    assert_eq!(taken.code, "branch_held");
    assert!(taken.message.contains("--force"), "{}", taken.message);
    let main_thread = who("s1", 10);
    assert_eq!(
        ops::release(&pool, &host, &main_thread, &added.path, false)
            .expect_err("not the main thread's")
            .code,
        "slot_leased"
    );
    let other = ops::add(&pool, &host, &second, &create("feature/b")).expect("own slot");
    assert_ne!(other.slot, added.slot);
    let holders: Vec<Option<String>> = ops::list(&pool, &host, false)
        .expect("list")
        .rows
        .into_iter()
        .map(|row| row.holder)
        .collect();
    assert_eq!(holders.len(), 2);
    assert!(
        holders[0]
            .as_deref()
            .is_some_and(|handle_value| handle_value.contains("a1"))
    );
    assert!(
        holders[1]
            .as_deref()
            .is_some_and(|handle_value| handle_value.contains("a2"))
    );
    let adopted = ops::add(&pool, &host, &second, &forced("feature/a")).expect("forced");
    assert!(adopted.reused);
    assert_eq!(adopted.slot, added.slot);
    assert_eq!(
        dx_test_scratch::git(&added.path, &added.path, &["branch", "--show-current"]).unwrap(),
        "feature/a"
    );
    assert!(pool.record(added.slot).expect("record").held_by(&second));
    let _unused50 = ops::release(&pool, &host, &first, &added.path, true).expect("force releases");
}

#[test]
fn a_gone_holder_does_not_let_another_session_release_before_it_is_reclaimable() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    fs::write(added.path.join("a.txt"), "dirty\n").expect("dirty");
    let refused =
        ops::release(&pool, &host, &who("s2", 20), &added.path, false).expect_err("not yours");
    assert_eq!(refused.code, "slot_leased");
    assert!(refused.message.contains("(gone)"), "{}", refused.message);
    let _unused51 = dx_test_scratch::git(
        &added.path,
        &added.path,
        &["checkout", "--quiet", "--", "a.txt"],
    )
    .unwrap();
    let _unused52 =
        ops::release(&pool, &host, &who("s2", 20), &added.path, false).expect("reclaimable");
}

#[test]
fn a_failed_switch_still_deletes_the_stale_slots_it_took_the_records_of() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused53 = ops::release(&pool, &host, &me, &first.path, true).expect("release a");
    host.advance(31 * DAY);
    let _unused54 = ops::release(&pool, &host, &me, &second.path, true).expect("release b");
    let admin = dx_test_scratch::git(
        &second.path,
        &second.path,
        &["rev-parse", "--absolute-git-dir"],
    )
    .unwrap();
    fs::write(PathBuf::from(admin.trim()).join("index.lock"), "").expect("break slot 2");
    let broken = ops::add(&pool, &host, &me, &create("feature/c"));
    let error = broken.expect_err("switch fails");
    assert_eq!(error.code, "git_failed");
    assert!(!error.usage);
    assert!(!first.path.exists(), "the stale checkout is deleted");
    assert!(pool.record(first.slot).is_none());
    let freed = pool.record(second.slot).expect("slot 2 record kept");
    assert!(!freed.held, "slot 2 is marked free again");
    let entry = listed(&fixture.main, &second.path).expect("slot 2 listed");
    assert!(entry.locked, "{entry:?}");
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

#[test]
fn add_deletes_the_oldest_pushed_free_slot_above_the_limit() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let slots = three_free_slots(&pool, &host, &me);
    let listing = ops::list(&pool, &host, true).expect("list");
    let flagged: Vec<Option<u32>> = listing
        .rows
        .iter()
        .filter(|row| row.prunable)
        .map(|row| row.slot)
        .collect();
    assert_eq!(flagged, vec![Some(slots[0].slot)]);
    let (kept, gone) = gone_after_add(&pool, &host, &me, &slots);
    let oldest_other = slots.iter().find(|old| old.slot != kept).expect("other");
    assert_eq!(gone, vec![oldest_other.slot]);
    assert_eq!(pool.records().len(), 2);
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

#[test]
fn add_keeps_a_free_slot_with_a_process_in_it() {
    assert_refused(|host, slot| host.occupy(&slot.path));
}

#[test]
fn add_keeps_a_free_slot_with_an_ignored_file() {
    assert_refused(|_, slot| {
        let common = dx_test_scratch::git(
            &slot.path,
            &slot.path,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
        .unwrap();
        let exclude = Path::new(common.trim()).join("info");
        fs::create_dir_all(&exclude).expect("info");
        fs::write(exclude.join("exclude"), "ignored.txt\n").expect("exclude");
        fs::write(slot.path.join("ignored.txt"), "x\n").expect("write");
    });
}

#[test]
fn add_keeps_a_free_slot_with_an_untracked_file() {
    assert_refused(|_, slot| {
        fs::write(slot.path.join("n.txt"), "x\n").expect("write");
    });
}

#[test]
fn add_keeps_a_free_slot_in_the_middle_of_a_rebase() {
    assert_refused(|_, slot| {
        let dir =
            dx_test_scratch::git(&slot.path, &slot.path, &["rev-parse", "--absolute-git-dir"])
                .unwrap();
        fs::create_dir_all(Path::new(dir.trim()).join("rebase-merge")).expect("state");
    });
}

#[test]
fn add_keeps_a_free_slot_with_a_busy_lock() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let slots = three_free_slots(&pool, &host, &me);
    let _busy = pool.try_quiet(slots[0].slot).expect("quiet").expect("free");
    let (kept, gone) = gone_after_add(&pool, &host, &me, &slots);
    assert_ne!(kept, slots[0].slot);
    assert!(!gone.contains(&slots[0].slot), "{gone:?}");
    assert!(slots[0].path.exists());
    assert!(pool.record(slots[0].slot).is_some());
    assert_eq!(gone.len(), 1, "{gone:?}");
}

#[test]
fn add_keeps_a_reclaimable_slot_whose_holder_is_gone() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let _unused56 = three_free_slots(&pool, &host, &me);
    host.live(20);
    let other = who("s2", 20);
    let held = ops::add(&pool, &host, &other, &create("feature/h")).expect("h");
    host.kill(20);
    host.advance(ops::STOP_GRACE_SECS);
    assert!(pool.record(held.slot).is_some_and(|reader| reader.held));
    host.live(10);
    let _unused57 = ops::add(&pool, &host, &me, &create("feature/d")).expect("d");
    assert!(held.path.exists());
    assert!(pool.record(held.slot).is_some_and(|reader| reader.held));
}

#[test]
fn add_never_deletes_a_slot_that_is_still_held() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let held = ops::add(&pool, &host, &me, &create("feature/h")).expect("h");
    let spare = ops::add(&pool, &host, &me, &create("feature/s")).expect("s");
    let _unused = ops::release(&pool, &host, &me, &spare.path, true).expect("release");
    host.max_slots.store(1, Ordering::SeqCst);
    host.advance(10);
    let other = who("s2", 10);
    let _unused58 = ops::add(&pool, &host, &other, &create("feature/d")).expect("d");
    assert!(held.path.exists());
    assert!(pool.record(held.slot).is_some());
}

#[test]
fn add_keeps_free_slots_with_commits_on_no_branch_above_the_limit() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    fs::write(left_value.path.join("n.txt"), "n\n").expect("write");
    let _unused59 =
        dx_test_scratch::git(&left_value.path, &left_value.path, &["add", "n.txt"]).unwrap();
    let _unused60 = dx_test_scratch::git(
        &left_value.path,
        &left_value.path,
        &["commit", "--quiet", "-m", "local"],
    )
    .unwrap();
    host.advance(10);
    let _unused61 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    let _unused62 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let _dropped =
        dx_test_scratch::git(&fixture.main, &fixture.main, &["branch", "-D", "feature/a"]).unwrap();
    assert!(
        pool.record(left_value.slot)
            .is_some_and(|reader| !reader.held)
    );
    host.max_slots.store(1, Ordering::SeqCst);
    let listing = ops::list(&pool, &host, true).expect("list");
    assert!(
        listing
            .rows
            .iter()
            .all(|row| row.slot != Some(left_value.slot) || !row.prunable)
    );
    let _unused63 = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    assert!(
        left_value.path.exists(),
        "the free slot with unpushed work stays"
    );
    assert!(pool.record(left_value.slot).is_some());
}

fn commit_in(path: &Path, name: &str) {
    fs::write(path.join(name), "n\n").expect("write");
    let _added = dx_test_scratch::git(path, path, &["add", name]).unwrap();
    let _committed =
        dx_test_scratch::git(path, path, &["commit", "--quiet", "-m", "local"]).unwrap();
}

#[test]
fn add_at_the_limit_reuses_a_free_slot_whose_commits_stay_on_a_branch() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let merged = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _held = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    commit_in(&merged.path, "n.txt");
    let _unused = ops::release(&pool, &host, &me, &merged.path, true).expect("release a");
    host.max_slots.store(2, Ordering::SeqCst);
    let reused = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    assert_eq!(reused.slot, merged.slot);
    assert_eq!(pool.records().len(), 2);
    let kept = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["rev-list", "--count", "origin/main..feature/a"],
    )
    .unwrap();
    assert_eq!(kept.trim(), "1");
}

#[test]
fn deleting_free_slots_drops_dx_drift_and_keeps_branch_commits() {
    for via_add in [false, true] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        host.live(10);
        let me = who("s1", 10);
        let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
        let drifted = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
        fs::create_dir_all(drifted.path.join(".dx/local")).expect("dx dir");
        commit_in(&drifted.path, ".dx/bazelrc");
        fs::write(drifted.path.join(".dx/bazelrc"), "rendered again\n").expect("drift");
        fs::write(drifted.path.join(".dx/BUILD.bazel"), "\n").expect("new render");
        for added in [&first, &drifted] {
            let _released = ops::release(&pool, &host, &me, &added.path, true).expect("release");
        }
        host.advance(31 * DAY);
        if via_add {
            let again = ops::add(&pool, &host, &me, &existing("feature/a")).expect("a");
            assert_eq!(again.path, first.path);
        } else {
            let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
            assert!(
                pruned.skipped_slots.is_empty(),
                "{:?}",
                pruned.skipped_slots
            );
        }
        assert!(!drifted.path.exists(), "via add {via_add}");
        assert!(pool.record(drifted.slot).is_none(), "via add {via_add}");
        let kept = dx_test_scratch::git(
            &fixture.main,
            &fixture.main,
            &["rev-list", "--count", "origin/main..feature/b"],
        )
        .unwrap();
        assert_eq!(kept.trim(), "1", "via add {via_add}");
    }
}

#[test]
fn release_refuses_user_data_under_dx_local() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    fs::create_dir_all(added.path.join(".dx/local/notes")).expect("notes dir");
    commit_in(&added.path, ".dx/bazelrc");
    fs::write(added.path.join(".dx/local/notes/todo.txt"), "x\n").expect("notes");
    let refused = ops::release(&pool, &host, &me, &added.path, false).expect_err("kept");
    assert_eq!(refused.code, "dirty_slot");
}

#[test]
fn pool_full_counts_held_slots_apart_from_free_slots_that_keep_work() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let dirty = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _held = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    fs::write(dirty.path.join("n.txt"), "n\n").expect("write");
    let _unused = ops::release(&pool, &host, &me, &dirty.path, true).expect("release a");
    host.max_slots.store(2, Ordering::SeqCst);
    let full = ops::add(&pool, &host, &me, &create("feature/c")).expect_err("full");
    assert_eq!(full.code, "pool_full");
    assert!(
        full.message.contains("2 slots exist, 1 of them held"),
        "{}",
        full.message
    );
    assert!(dirty.path.join("n.txt").exists());
}

#[test]
fn add_recovers_a_deleted_slot_that_git_still_holds_locked() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let gone = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused = ops::release(&pool, &host, &me, &gone.path, false).expect("release a");
    fs::remove_dir_all(&gone.path).expect("delete slot");
    let added = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    assert_eq!(added.slot, gone.slot);
    assert!(added.path.join(".git").exists());
}

#[test]
fn a_zero_limit_turns_surplus_deletion_off() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused64 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    host.max_slots.store(0, Ordering::SeqCst);
    let listing = ops::list(&pool, &host, true).expect("list");
    assert!(listing.rows.iter().all(|row| !row.prunable));
}

#[test]
fn a_failed_add_on_a_fresh_slot_rolls_the_slot_back() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let heads = fixture.main.join(".git/refs/heads/feature");
    fs::create_dir_all(&heads).expect("heads");
    fs::write(heads.join("x.lock"), "").expect("lock");
    let error = ops::add(&pool, &host, &me, &create("feature/x")).expect_err("ref locked");
    assert_eq!(error.code, "git_failed");
    assert!(pool.record(1).is_none());
    assert!(!pool.slot_path(1).exists());
    assert!(listed(&fixture.main, &pool.slot_path(1)).is_none());
    fs::remove_file(heads.join("x.lock")).expect("unlock");
    let added = ops::add(&pool, &host, &me, &create("feature/x")).expect("retry");
    assert_eq!(added.slot, 1);
}

#[cfg(unix)]
#[test]
fn bazel_links_do_not_make_a_slot_dirty_and_survive_reuse() {
    let fixture = Fixture::new();
    ignore_dx_local(&fixture);
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let target = fixture.cache.join("out");
    fs::create_dir_all(&target).expect("target");
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    symlink(&target, first.path.join("bazel-bin")).expect("link");
    let listing = ops::list(&pool, &host, false).expect("list");
    assert!(
        listing.rows.iter().all(|row| row.reason != Some("dirty")),
        "{listing:?}"
    );
    let _unused65 =
        ops::release(&pool, &host, &me, &first.path, false).expect("release with bazel link");
    if let Err(error) = symlink(&target, first.path.join("bazel-bin")) {
        assert_eq!(error.kind(), ErrorKind::AlreadyExists, "relink: {error}");
    }
    fs::create_dir_all(rebuilt_state(&first.path)).expect("state");
    fs::write(rebuilt_state(&first.path).join("junk.txt"), "x").expect("junk");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("reuse");
    assert_eq!(second.slot, first.slot);
    assert!(second.path.join("bazel-bin").exists(), "link kept");
    assert!(!rebuilt_state(&second.path).exists(), "junk cleaned");
}

#[cfg(unix)]
#[test]
fn reuse_keeps_a_free_slot_with_an_untracked_tree() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused66 = ops::release(&pool, &host, &me, &first.path, false).expect("release");
    let locked = first.path.join("scratch_d").join("o3");
    fs::create_dir_all(&locked).expect("scratch");
    fs::write(locked.join("out.txt"), "x").expect("output");
    fs::set_permissions(&locked, Permissions::from_mode(0o555)).expect("read-only");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("next slot");
    assert_ne!(second.slot, first.slot);
    assert!(locked.join("out.txt").exists(), "untracked tree kept");
    fs::set_permissions(&locked, Permissions::from_mode(0o755)).expect("writable");
}

pub(crate) fn rebuilt_state(slot: &Path) -> PathBuf {
    state::local_dir(slot).join(state::GENERATED)
}

pub(crate) fn ignore_dx_local(fixture: &Fixture) {
    let info = fixture.main.join(".git").join("info");
    fs::create_dir_all(&info).expect("info");
    fs::write(info.join("exclude"), ".dx/local/\n.dx/bazelrc\n").expect("exclude");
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
    first.path
}

#[cfg(unix)]
#[test]
fn reuse_cleans_read_only_ignored_trees_and_keeps_bazel_links() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let path = free_slot_with_read_only_ignored_tree(&fixture, &pool, &host, &me);
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("reuse");
    assert_eq!(second.path, path);
    assert!(
        !rebuilt_state(&path).exists(),
        "read-only ignored tree cleaned"
    );
    assert!(path.join("bazel-bin").exists(), "link kept");
    assert!(
        second
            .warnings
            .iter()
            .all(|warning| warning.code != "slot_skipped")
    );
}

#[cfg(unix)]
#[test]
fn reuse_skips_a_free_slot_it_cannot_clean() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let path = free_slot_with_read_only_ignored_tree(&fixture, &pool, &host, &me);
    host.stick(&state::dx_dir(&path));
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("next slot");
    if dx_test_scratch::running_as_root() {
        assert_eq!(second.path, path);
        assert!(!rebuilt_state(&path).exists(), "read-only tree cleaned");
        return;
    }
    assert_ne!(second.path, path);
    let skipped: Vec<&ops::Warning> = second
        .warnings
        .iter()
        .filter(|warning| warning.code == "slot_skipped")
        .collect();
    assert_eq!(skipped.len(), 1, "{:?}", second.warnings);
    assert!(
        skipped[0].message.contains("cannot be deleted"),
        "{}",
        skipped[0].message
    );
    let records = pool.records();
    let left = records
        .iter()
        .find(|record| pool.slot_path(record.slot) == path)
        .expect("skipped slot recorded");
    assert!(!left.held, "skipped slot stays free");
    host.unstick();
    let tree = rebuilt_state(&path).join("ob");
    if tree.exists() {
        fs::set_permissions(&tree, Permissions::from_mode(0o755))
            .expect("make tree writable for cleanup");
    }
}

#[test]
fn an_untracked_bazel_named_file_makes_a_slot_dirty() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    fs::write(first.path.join("bazel-notes.md"), "x").expect("notes");
    let never = || None;
    assert_eq!(
        git::files(&first.path, &never).expect("files"),
        git::Files::Dirty
    );
}

#[test]
fn a_branch_held_in_another_slot_is_an_error_but_the_same_session_gets_it_back() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let again = ops::add(&pool, &host, &who("s1", 10), &existing("feature/a")).expect("again");
    assert!(again.reused);
    assert_eq!(again.base, None);
    assert_eq!(again.path, added.path);
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("held");
    assert_eq!(refused.code, "branch_held");
    assert!(refused.message.contains("slot 1"), "{}", refused.message);
    assert!(refused.message.contains("s1"), "{}", refused.message);
    assert!(
        refused.message.contains("pick another branch"),
        "{}",
        refused.message
    );
    assert!(refused.message.contains("--force"), "{}", refused.message);
}

#[test]
fn a_missing_branch_starts_from_the_default_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &existing("nope")).expect("started");
    assert_eq!(
        dx_test_scratch::git(&added.path, &added.path, &["branch", "--show-current"]).unwrap(),
        "nope"
    );
    assert_eq!(added.base.as_deref(), Some("origin/main"));
    assert_eq!(
        dx_test_scratch::git(&added.path, &added.path, &["rev-parse", "HEAD"]).unwrap(),
        dx_test_scratch::git(&fixture.main, &fixture.main, &["rev-parse", "origin/main"]).unwrap()
    );
    let unknown = AddRequest {
        create: Some("origin/nope".to_owned()),
        ..existing("fresh")
    };
    let refused = ops::add(&pool, &host, &who("s2", 20), &unknown).expect_err("unknown base");
    assert!(refused.usage);
    assert_eq!(refused.code, "unknown_ref");
    let _unused68 =
        dx_test_scratch::git(&fixture.main, &fixture.main, &["branch", "other"]).unwrap();
    let taken = ops::add(&pool, &host, &who("s1", 10), &create("other")).expect_err("exists");
    assert_eq!(taken.code, "branch_exists");
}

#[test]
fn default_base_skips_an_origin_head_whose_target_is_gone() {
    let fixture = Fixture::new();
    let _unused69 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/master",
        ],
    )
    .unwrap();
    let base = git::default_base(&fixture.main).expect("falls back to main");
    assert_eq!(base, "origin/main");
}

#[test]
fn default_base_refuses_when_origin_head_and_the_candidates_are_gone() {
    let fixture = Fixture::new();
    let _unused70 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/master",
        ],
    )
    .unwrap();
    let _unused71 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["update-ref", "-d", "refs/remotes/origin/main"],
    )
    .unwrap();
    let refused = git::default_base(&fixture.main).expect_err("no default branch");
    assert_eq!(refused.code, "no_default_branch");
}

pub(crate) fn slot_one(listing: &ops::Listing) -> &ops::Row {
    listing
        .rows
        .iter()
        .find(|row| row.slot == Some(1))
        .expect("slot 1 is listed")
}

#[test]
fn a_dead_holder_with_a_clean_pushed_tree_is_reclaimed_after_the_quiet_period() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    let _unused72 = dx_test_scratch::git(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    )
    .unwrap();
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, State::Reclaimable);
    assert_eq!(slot_one(&listing).reason, None);
    assert!(
        slot_one(&listing)
            .holder
            .as_deref()
            .is_some_and(|holder| holder.contains("(gone)"))
    );
    host.serve(70, &first.path);
    let second = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect("second");
    assert_eq!(second.slot, 1);
    assert!(!second.reused);
    assert_eq!(second.base, None);
    assert_eq!(
        dx_test_scratch::git(&second.path, &second.path, &["branch", "--show-current"]).unwrap(),
        "feature/a"
    );
    assert_eq!(host.shutdown_paths(), vec![first.path]);
    let after = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&after).state, State::Held);
    assert!(
        slot_one(&after)
            .holder
            .as_deref()
            .is_some_and(|holder| holder.contains("s2"))
    );
}

#[test]
fn a_slot_with_a_process_working_in_it_is_not_reclaimed() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    let _unused73 = dx_test_scratch::git(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    )
    .unwrap();
    host.occupy(&first.path.join("cli"));
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, State::Held);
    let _refusal =
        ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("branch is held");
    let other = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("other");
    assert_ne!(other.slot, 1);
    host.vacate();
    let vacated = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&vacated).state, State::Reclaimable);
}

#[test]
fn a_process_in_a_slot_with_a_gone_holder_blocks_a_release_by_another_session() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    let _unused74 = dx_test_scratch::git(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    )
    .unwrap();
    host.occupy(&first.path);
    let other = who("s2", 20);
    let refused = ops::release(&pool, &host, &other, &first.path, false).expect_err("pinned");
    assert_eq!(refused.code, "slot_leased");
    host.vacate();
    let _unused75 = ops::release(&pool, &host, &other, &first.path, false).expect("released");
}

pub(crate) fn run_dx_in(pool: &Pool, slot: u32) -> SharedLease {
    lease::acquire_shared_at(&pool.busy_path(slot), Duration::from_secs(10)).expect("busy lock")
}

#[test]
fn a_slot_with_a_running_dx_command_lists_as_busy() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let _unused76 = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let idle = ops::list(&pool, &host, false).expect("list");
    assert!(!slot_one(&idle).busy);
    let _running = run_dx_in(&pool, 1);
    let listing = ops::list(&pool, &host, false).expect("list");
    assert!(slot_one(&listing).busy);
}

#[test]
fn a_slot_whose_busy_file_cannot_be_opened_lists_as_busy() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let _unused77 = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    dx_atomic_fs::discard_file(pool.busy_path(1));
    fs::create_dir_all(pool.busy_path(1)).expect("busy file that cannot be opened");
    assert!(pool.busy(1));
    let listing = ops::list(&pool, &host, false).expect("list");
    assert!(slot_one(&listing).busy);
}

#[test]
fn a_slot_with_a_running_dx_command_is_not_reclaimed_or_released() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let _unused78 = dx_test_scratch::git(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    )
    .unwrap();
    let running = run_dx_in(&pool, 1);
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, State::Held);
    assert!(slot_one(&listing).busy);
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("busy");
    assert_eq!(refused.code, "branch_held");
    let mut forced = existing("feature/a");
    forced.force = true;
    let forced_refusal = ops::add(&pool, &host, &who("s2", 20), &forced).expect_err("busy");
    assert_eq!(forced_refusal.code, "slot_busy");
    let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("second");
    assert_eq!(second.slot, 2);
    for force in [false, true] {
        let release_refusal =
            ops::release(&pool, &host, &who("s2", 20), &first.path, force).expect_err("busy");
        assert_eq!(release_refusal.code, "slot_busy");
        assert!(
            release_refusal.message.contains("running a dx command"),
            "{}",
            release_refusal.message
        );
    }
    assert_eq!(
        dx_test_scratch::git(&first.path, &first.path, &["branch", "--show-current"]).unwrap(),
        "feature/a"
    );
    host.advance(ops::STOP_GRACE_SECS);
    drop(running);
    let third = ops::add(&pool, &host, &who("s2", 20), &create("feature/c")).expect("third");
    assert_eq!(third.slot, 1);
    assert_eq!(
        dx_test_scratch::git(&third.path, &third.path, &["branch", "--show-current"]).unwrap(),
        "feature/c"
    );
}

#[test]
fn add_skips_a_free_slot_with_a_running_dx_command() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused79 = ops::release(&pool, &host, &me, &first.path, false).expect("release");
    let running = run_dx_in(&pool, 1);
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("second");
    assert_eq!(second.slot, 2);
    drop(running);
    let third = ops::add(&pool, &host, &me, &create("feature/c")).expect("third");
    assert_eq!(third.slot, 1);
}

#[test]
fn a_dead_holder_with_a_dirty_tree_keeps_its_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    let _unused80 = dx_test_scratch::git(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    )
    .unwrap();
    fs::write(first.path.join("a.txt"), "dirty\n").expect("dirty");
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, State::Held);
    assert!(
        slot_one(&listing)
            .reason
            .is_some_and(|reason| reason.contains("uncommitted"))
    );
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("held");
    assert_eq!(refused.code, "branch_held");
    assert!(
        refused.message.contains("uncommitted"),
        "{}",
        refused.message
    );
    let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("second");
    assert_eq!(second.slot, 2);
}

#[test]
fn a_dead_holder_with_unpushed_commits_keeps_its_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    fs::write(first.path.join("a.txt"), "work\n").expect("write");
    let _unused81 = dx_test_scratch::git(&first.path, &first.path, &["add", "a.txt"]).unwrap();
    let _unused82 = dx_test_scratch::git(
        &first.path,
        &first.path,
        &["commit", "--quiet", "-m", "work"],
    )
    .unwrap();
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, State::Held);
    assert!(
        slot_one(&listing)
            .reason
            .is_some_and(|reason| reason.contains("not pushed"))
    );
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("held");
    assert_eq!(refused.code, "branch_held");
    let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("second");
    assert_eq!(second.slot, 2);
}

#[test]
fn a_dead_holder_with_unpushed_commits_and_a_dirty_tree_reports_the_dirty_tree() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    fs::write(first.path.join("a.txt"), "work\n").expect("write");
    let _unused83 = dx_test_scratch::git(&first.path, &first.path, &["add", "a.txt"]).unwrap();
    let _unused84 = dx_test_scratch::git(
        &first.path,
        &first.path,
        &["commit", "--quiet", "-m", "work"],
    )
    .unwrap();
    fs::write(first.path.join("a.txt"), "dirty\n").expect("dirty");
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, State::Held);
    assert_eq!(
        slot_one(&listing).reason,
        Some("holder gone, tree has uncommitted changes")
    );
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("held");
    assert_eq!(refused.code, "branch_held");
    assert!(
        refused
            .message
            .contains("; holder gone, tree has uncommitted changes;"),
        "{}",
        refused.message
    );
    assert!(
        !refused.message.contains("not pushed"),
        "{}",
        refused.message
    );
}

#[test]
fn a_live_holder_keeps_its_slot_after_a_day() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let _unused85 = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(3 * DAY);
    let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("second");
    assert_eq!(second.slot, 2);
}

#[test]
fn two_concurrent_adds_get_different_slots() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    host.live(100);
    host.live(101);
    let results: Vec<_> = thread::scope(|scope| {
        let handles: Vec<_> = (0..2u32)
            .map(|n| {
                let pool = fixture.pool();
                let shared_host = &host;
                scope.spawn(move || {
                    let who = who(&format!("s{n}"), 100 + n);
                    ops::add(&pool, shared_host, &who, &create(&format!("feature/{n}")))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("joins"))
            .collect()
    });
    let mut slots: Vec<u32> = results
        .into_iter()
        .map(|result| result.expect("add").slot)
        .collect();
    slots.sort_unstable();
    assert_eq!(slots, vec![1, 2]);
}

#[test]
fn a_slot_removed_with_git_worktree_remove_is_forgotten_and_its_number_reused() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused86 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &[
            "worktree",
            "remove",
            "--force",
            "--force",
            &first.path.to_string_lossy(),
        ],
    )
    .unwrap();
    let listing = ops::list(&pool, &host, false).expect("list");
    assert!(listing.rows.iter().all(|row| row.slot.is_none()));
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("add b");
    assert_eq!(second.slot, 1);
    assert_eq!(
        dx_test_scratch::git(&second.path, &second.path, &["branch", "--show-current"]).unwrap(),
        "feature/b"
    );
}

#[test]
fn hand_made_checkouts_are_listed_as_external() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let hand = fixture.cache.parent().expect("parent").join("hand");
    let _unused87 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "by-hand",
            &hand.to_string_lossy(),
        ],
    )
    .unwrap();
    let listing = ops::list(&pool, &host, false).expect("list");
    let row = listing
        .rows
        .iter()
        .find(|row| row.branch.as_deref() == Some("by-hand"))
        .expect("hand row");
    assert_eq!(row.state, State::External);
    assert_eq!(row.slot, None);
    let detached = detached_checkout(&fixture, "by-hand-detached", "HEAD");
    let detached_listing = ops::list(&pool, &host, false).expect("list");
    let detached_row = detached_listing
        .rows
        .iter()
        .find(|detached_row| detached_row.path == detached)
        .expect("detached row");
    assert_eq!(detached_row.branch, None);
    assert_eq!(detached_row.state, State::External);
    assert_eq!(detached_row.slot, None);
    assert_eq!(ops::path_of(&pool, "by-hand").expect("path"), hand);
    let refused =
        ops::add(&pool, &host, &who("s1", 10), &existing("by-hand")).expect_err("checked out");
    assert_eq!(refused.code, "branch_held");
    assert!(refused.message.contains("cd "), "{}", refused.message);
    assert!(
        refused.message.ends_with("or pick another branch"),
        "{}",
        refused.message
    );
}

#[test]
fn the_slot_that_last_held_a_branch_is_picked_first() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    for path in [&left_value.path, &right_value.path] {
        let branch = dx_test_scratch::git(path, path, &["branch", "--show-current"]).unwrap();
        let _unused88 =
            dx_test_scratch::git(path, path, &["push", "--quiet", "-u", "origin", &branch])
                .unwrap();
    }
    let _unused89 = ops::release(&pool, &host, &me, &left_value.path, false).expect("release a");
    host.advance(10);
    let _unused90 = ops::release(&pool, &host, &me, &right_value.path, false).expect("release b");
    let again = ops::add(&pool, &host, &me, &existing("feature/a")).expect("again");
    assert_eq!(
        again.slot, left_value.slot,
        "a was freed first, but it held the branch"
    );
    let other = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    assert_eq!(other.slot, right_value.slot);
}

#[test]
fn low_disk_still_reuses_the_newest_free_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused91 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    host.advance(10);
    let _unused92 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let newest = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    assert_eq!(newest.slot, right_value.slot, "most recently used first");
    let _unused93 = ops::release(&pool, &host, &me, &newest.path, true).expect("release c");
    host.script_space(&[DiskSpace::new(19 * GIB, 400 * GIB)]);
    let warm = ops::add(&pool, &host, &me, &create("feature/d")).expect("d");
    assert_eq!(
        warm.slot, right_value.slot,
        "the warmest slot first, low disk or not"
    );
}

pub(crate) fn output_base(roots: &Path, name: &str, workspace: &Path) -> PathBuf {
    let base = roots.join(name);
    fs::create_dir_all(base.join("external")).expect("base");
    fs::write(
        base.join("DO_NOT_BUILD_HERE"),
        workspace.to_string_lossy().as_bytes(),
    )
    .expect("marker");
    fs::write(base.join("lock"), "").expect("lock");
    base
}

#[test]
fn low_disk_add_leases_the_warmest_slot_and_drops_other_free_bases_oldest_first() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let mut slots = Vec::new();
    for branch in ["feature/a", "feature/b", "feature/c", "feature/e"] {
        slots.push(ops::add(&pool, &host, &me, &create(branch)).expect("add"));
    }
    let mut bases = Vec::new();
    for slot in &slots {
        let _unused94 = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
        host.advance(10);
        bases.push(output_base(&roots, &format!("s{}", slot.slot), &slot.path));
    }
    let orphan = output_base(&roots, "orphan", &fixture.cache.join("gone"));
    host.script_space(&[LOW, LOW, LOW, LOW, OK, OK]);
    let held = ops::add(&pool, &host, &me, &create("feature/d")).expect("d");
    assert_eq!(
        held.slot, slots[3].slot,
        "most recently used free slot first"
    );
    assert!(!orphan.exists());
    assert!(!bases[0].exists());
    assert!(!bases[1].exists());
    assert!(bases[2].exists(), "reclaim stops once disk recovers");
    assert!(bases[3].exists(), "the leased slot keeps its base");
    let warnings: Vec<&ops::Warning> = held
        .warnings
        .iter()
        .filter(|warning| warning.code == "disk_low")
        .collect();
    assert_eq!(warnings.len(), 1);
    assert!(
        warnings[0].message.contains(&format!(
            "removed 1 orphaned output base(s) and the output bases of free slot(s) {}, {}",
            slots[0].slot, slots[1].slot
        )),
        "{}",
        warnings[0].message
    );
}

#[test]
fn add_refuses_disk_full_after_reclaim() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused95 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    let records = pool.records().len();
    host.script_disk(&fixture.cache, FULL);
    let error = ops::add(&pool, &host, &me, &create("feature/b")).expect_err("full");
    assert_eq!(error.code, "disk_full");
    assert!(
        error.message.contains("512.0 MiB free"),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("prune --apply --bases"),
        "{}",
        error.message
    );
    assert!(!base.exists(), "reclaim ran before the refusal");
    assert_eq!(pool.records().len(), records, "no slot record is left");
    assert!(
        !pool
            .slot_path(u32::try_from(records).expect("records") + 1)
            .exists()
    );
}

#[test]
fn low_disk_add_keeps_the_base_of_the_slot_it_leases() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused96 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.script_space(&[LOW]);
    let shutdowns = host.shutdown_count();
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    assert_eq!(right_value.slot, left_value.slot);
    assert!(base.exists(), "the leased slot keeps its output base");
    assert_eq!(host.shutdown_count(), shutdowns, "its server is left alone");
    let warnings: Vec<&ops::Warning> = right_value
        .warnings
        .iter()
        .filter(|warning| warning.code == "disk_low")
        .collect();
    assert_eq!(warnings.len(), 1, "{:?}", right_value.warnings);
    assert!(
        warnings[0].message.contains("nothing to reclaim"),
        "{}",
        warnings[0].message
    );
}

#[test]
fn full_disk_add_drops_the_leased_slot_base_as_a_last_resort() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused97 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.script_space(&[FULL, FULL, FULL, FULL, OK]);
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    assert_eq!(right_value.slot, left_value.slot);
    assert!(!base.exists(), "the reused slot's base made room");
    let warnings: Vec<&ops::Warning> = right_value
        .warnings
        .iter()
        .filter(|warning| warning.code == "disk_low")
        .collect();
    assert_eq!(warnings.len(), 1, "{:?}", right_value.warnings);
    assert!(
        warnings[0].message.contains(&format!(
            "removed the output bases of slot {}, which this lease reuses",
            left_value.slot
        )),
        "{}",
        warnings[0].message
    );
}

#[test]
fn release_stops_no_server_when_none_runs_in_the_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused98 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    assert_eq!(host.shutdown_paths(), Vec::<PathBuf>::new());
}

#[test]
fn release_stops_the_server_of_its_slot_only() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    host.serve(80, &left_value.path);
    host.serve(81, &right_value.path);
    let _unused99 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    assert_eq!(host.shutdown_paths(), vec![left_value.path]);
    let left: Vec<u32> = host.servers().iter().map(|server| server.pid).collect();
    assert_eq!(left, vec![81]);
}

#[cfg(unix)]
#[test]
fn a_symlinked_cache_stops_the_server_of_a_released_slot() {
    let fixture = Fixture::linked();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    host.serve(82, &physical(&left_value.path));
    let _unused100 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    assert_eq!(host.shutdown_paths().len(), 1);
    assert_eq!(host.servers(), Vec::<Server>::new());
}

#[test]
fn low_disk_reclaim_keeps_a_free_slot_base_whose_server_will_not_stop() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused101 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.serve(83, &left_value.path);
    host.stubborn(83);
    host.script_space(&[LOW]);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("low disk");
    assert_eq!(host.shutdown_paths(), vec![left_value.path]);
    assert!(base.exists(), "a base with a running server stays");
    assert!(reclaimed.skipped, "the skip is reported");
    assert!(
        reclaimed.warning.message.contains("server would not stop"),
        "{}",
        reclaimed.warning.message
    );
}

#[test]
fn full_disk_add_keeps_the_reused_slot_base_while_its_server_runs() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused102 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.serve(84, &left_value.path);
    host.stubborn(84);
    host.script_space(&[FULL, FULL, FULL, FULL, OK]);
    let err = ops::add(&pool, &host, &me, &create("feature/b")).expect_err("full");
    assert_eq!(err.code, "disk_full");
    assert!(base.exists());
}

#[test]
fn add_reuses_own_held_branch_on_full_disk() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    host.script_disk(&fixture.cache, FULL);
    let again = ops::add(&pool, &host, &me, &create("feature/a")).expect("reuse");
    assert!(again.reused);
    assert_eq!(again.slot, left_value.slot);
}

#[test]
fn full_small_disk_reclaims_free_slot_base_before_refusing() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused103 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.script_disk(&fixture.cache, TINY_FULL);
    let error = ops::add(&pool, &host, &me, &create("feature/b")).expect_err("full");
    assert_eq!(error.code, "disk_full");
    assert!(!base.exists(), "reclaim ran on a full disk over 10% free");
}

#[test]
fn full_small_disk_with_nothing_to_reclaim_refuses() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.script_disk(&fixture.cache, TINY_FULL);
    let error = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect_err("full");
    assert_eq!(error.code, "disk_full");
}

#[test]
fn prune_bases_lists_free_bases_lru_on_plenty_of_disk() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let held = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    let _unused104 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    host.advance(10);
    let _unused105 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    let base_a = output_base(&roots, "a", &left_value.path);
    let base_b = output_base(&roots, "b", &right_value.path);
    let base_held = output_base(&roots, "c", &held.path);
    let plain = ops::prune(&pool, &host, false, false, None).expect("plain");
    assert!(plain.plan.bases.is_empty(), "no bases without --bases");
    let dry = ops::prune(&pool, &host, false, true, None).expect("dry");
    let dirs: Vec<&PathBuf> = dry.plan.bases.iter().map(|base| &base.dir).collect();
    assert_eq!(dirs, vec![&base_b, &base_a], "least recently used first");
    assert!(
        base_a.exists() && base_b.exists(),
        "a dry run deletes nothing"
    );
    let applied = ops::prune(&pool, &host, true, true, None).expect("apply");
    assert_eq!(applied.skipped_bases, Vec::<PruneKeptBase>::new());
    assert!(!base_a.exists() && !base_b.exists());
    assert!(base_held.exists(), "a leased slot keeps its base");
}

#[test]
fn prune_bases_apply_skips_busy_and_server_slots() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused106 = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
    let base = output_base(&roots, "aaa", &slot.path);
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: Some(slot.path),
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    host.stubborn(42);
    let pruned = ops::prune(&pool, &host, true, true, None).expect("prune");
    assert_eq!(pruned.skipped_bases.len(), 1);
    assert_eq!(pruned.skipped_bases[0].reason, "server");
    assert!(base.exists());
}

#[test]
fn prune_bases_does_not_double_count_stale_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused107 = output_base(&roots, "aaa", &slot.path);
    let _unused108 = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
    host.advance(31 * 24 * 60 * 60);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(plan.slots.len(), 1);
    assert!(plan.bases.is_empty(), "{:?}", plan.bases);
}

pub(crate) fn tagged_cache(slot: &Path, name: &str) -> PathBuf {
    let dir = slot.join(".dx").join(name);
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

#[test]
fn prune_bases_lists_tagged_caches_of_free_slots() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, held, _) = cache_fixture(&fixture, &host, &pool);
    let dry = ops::prune(&pool, &host, false, true, None).expect("dry");
    let dirs: Vec<&PathBuf> = dry.plan.caches.iter().map(|entry| &entry.path).collect();
    assert_eq!(dirs, vec![&cache]);
    assert!(cache.exists(), "a dry run deletes nothing");
    let applied = ops::prune(&pool, &host, true, true, None).expect("apply");
    assert_eq!(applied.skipped_caches, Vec::<PruneSkippedCache>::new());
    assert!(!cache.exists());
    assert!(held.exists(), "a leased slot keeps its cache");
}

#[test]
fn prune_without_bases_skips_caches_on_plenty_of_disk() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, _, _) = cache_fixture(&fixture, &host, &pool);
    let plain = ops::prune(&pool, &host, false, false, None).expect("plain");
    assert_eq!(plain.plan.caches, Vec::<PruneCache>::new());
    assert!(plain.plan.is_empty());
    assert!(cache.exists());
}

#[test]
fn prune_lists_caches_on_low_disk() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, _, _) = cache_fixture(&fixture, &host, &pool);
    host.script_disk(&cache, LOW);
    let plain = ops::prune(&pool, &host, false, false, None).expect("plain");
    assert_eq!(plain.plan.caches.len(), 1);
    assert_eq!(plain.plan.caches[0].path, cache);
}

#[test]
fn prune_apply_skips_cache_of_held_and_busy_slots() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, held, path) = cache_fixture(&fixture, &host, &pool);
    let slot = pool.slot_of(&path).expect("slot");
    let held_slot = pool.slot_of(held.parent().and_then(Path::parent).expect("held slot"));
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    let lock = pool.lock().expect("lock");
    let mut forged = plan;
    forged.caches.push(PruneCache {
        slot: held_slot.expect("held slot number"),
        path: held.clone(),
        bytes: 0,
    });
    let _busy = run_dx_in(&pool, slot);
    let applied = ops::prune_apply(&pool, &host, &forged, &lock).expect("apply");
    let reasons: Vec<&str> = applied.skipped_caches.iter().map(|ch| ch.reason).collect();
    assert_eq!(reasons, vec!["busy", "held"]);
    assert!(cache.exists() && held.exists());
}

#[test]
fn prune_ignores_untagged_and_symlinked_dirs() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, _, path) = cache_fixture(&fixture, &host, &pool);
    fs::remove_dir_all(&cache).expect("remove");
    fs::create_dir_all(path.join(".dx").join("plain")).expect("plain");
    let real = fixture.cache.join("elsewhere");
    fs::create_dir_all(&real).expect("real");
    fs::write(
        real.join("CACHEDIR.TAG"),
        "Signature: 8a477f597d28d172789f06886806bc55\n",
    )
    .expect("tag");
    #[cfg(unix)]
    symlink(&real, path.join(".dx").join("link")).expect("link");
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert!(plan.caches.is_empty(), "{:?}", plan.caches);
}

#[test]
fn prune_does_not_double_count_cache_of_idle_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (_, _, _) = cache_fixture(&fixture, &host, &pool);
    host.advance(31 * 24 * 60 * 60);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(plan.slots.len(), 1);
    assert!(plan.caches.is_empty(), "{:?}", plan.caches);
}

#[test]
fn an_add_that_fails_before_picking_a_slot_drops_nothing() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused110 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.script_space(&[LOW, LOW, OK]);
    let request = AddRequest {
        create: Some("origin/no-such-branch".to_owned()),
        ..create("feature/b")
    };
    let _refusal = ops::add(&pool, &host, &me, &request).expect_err("refused");
    assert!(base.exists(), "no slot was picked, so nothing is reclaimed");
}

#[test]
fn reclaim_keeps_the_workspace_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused111 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    host.advance(10);
    let _unused112 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let base_a = output_base(&roots, "a", &left_value.path);
    let base_b = output_base(&roots, "b", &right_value.path);
    host.script_space(&[LOW, LOW, LOW, OK]);
    let message = super::reclaim_for_build_with(&left_value.path, &fixture.cache, &host)
        .expect("a reclaim message");
    assert!(base_a.exists(), "the workspace being built keeps its base");
    assert!(!base_b.exists());
    assert!(
        message.contains(&format!(
            "removed the output bases of free slot(s) {}",
            right_value.slot
        )),
        "{message}"
    );
}

#[test]
fn pool_find_creates_nothing() {
    let fixture = Fixture::new();
    assert!(Pool::find(&fixture.main, &fixture.cache).is_none());
    assert!(!fixture.cache.exists());
    let pool = fixture.pool();
    let found = Pool::find(&fixture.main, &fixture.cache).expect("existing pool");
    assert_eq!(found.base, pool.base);
}

#[test]
fn reclaim_for_build_skips_plenty_or_unknown_disk() {
    let fixture = Fixture::new();
    let _pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let orphan = output_base(&roots, "orphan", &fixture.cache.join("gone"));
    host.script_space(&[OK]);
    assert_eq!(
        super::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    host.script_space(&[]);
    assert_eq!(
        super::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    assert_eq!(host.root_scans.load(Ordering::SeqCst), 0);
    assert!(orphan.exists());
}

#[test]
fn reclaim_for_build_without_a_pool_drops_orphans_and_creates_no_pool() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let roots = fixture
        .main
        .parent()
        .expect("parent")
        .join("unpooled-roots");
    host.roots.lock().expect("roots").push(roots.clone());
    let orphan = output_base(&roots, "orphan", &fixture.main.join("gone"));
    host.script_space(&[LOW, LOW, OK]);
    let message = super::reclaim_for_build_with(&fixture.main, &fixture.cache, &host)
        .expect("a reclaim message");
    assert!(
        message.contains("removed 1 orphaned output base(s)"),
        "{message}"
    );
    assert!(!orphan.exists());
    assert!(!fixture.cache.exists());
    assert!(host.root_scans.load(Ordering::SeqCst) >= 1);
}

#[test]
fn low_disk_reclaim_drops_install_bases_no_server_uses() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let roots = fixture
        .main
        .parent()
        .expect("parent")
        .join("unpooled-roots");
    host.roots.lock().expect("roots").push(roots.clone());
    let stale = install_base(&roots, "stale");
    let used = install_base(&roots, "used");
    let fresh = roots.join("install/fresh");
    fs::create_dir_all(&fresh).expect("fresh");
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 0,
        workspace: None,
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: Some(used.clone()),
    });
    host.script_space(&[LOW, LOW, OK]);
    let message = super::reclaim_for_build_with(&fixture.main, &fixture.cache, &host)
        .expect("a reclaim message");
    assert!(
        message.contains("removed 1 unused install base(s)"),
        "{message}"
    );
    assert!(!stale.exists());
    assert!(used.exists());
    assert!(
        fresh.exists(),
        "an install base touched within the hour stays"
    );
}

#[test]
fn reclaim_for_build_without_a_pool_keeps_orphans_a_server_uses() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let roots = fixture
        .main
        .parent()
        .expect("parent")
        .join("unpooled-roots");
    host.roots.lock().expect("roots").push(roots.clone());
    let gone = fixture.main.join("gone");
    let orphan = output_base(&roots, "orphan", &gone);
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: Some(gone),
        output_base: Some(orphan.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    host.script_space(&[LOW]);
    assert_eq!(
        super::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    assert!(orphan.exists());
    assert!(!fixture.cache.exists());
}

#[test]
fn reclaim_for_build_without_a_pool_skips_plenty_or_unknown_disk() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let roots = fixture
        .main
        .parent()
        .expect("parent")
        .join("unpooled-roots");
    host.roots.lock().expect("roots").push(roots.clone());
    let orphan = output_base(&roots, "orphan", &fixture.main.join("gone"));
    host.script_space(&[OK]);
    assert_eq!(
        super::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    host.script_space(&[]);
    assert_eq!(
        super::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    assert_eq!(host.root_scans.load(Ordering::SeqCst), 0);
    assert!(orphan.exists());
    assert!(!fixture.cache.exists());
}

#[test]
fn reclaim_for_build_without_a_pool_keeps_the_workspace_base() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let roots = fixture
        .main
        .parent()
        .expect("parent")
        .join("unpooled-roots");
    host.roots.lock().expect("roots").push(roots.clone());
    let own = output_base(&roots, "own", &fixture.main);
    host.script_space(&[LOW]);
    assert_eq!(
        super::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    assert!(own.exists());
    assert_eq!(host.root_scans.load(Ordering::SeqCst), 1);
}

#[test]
fn reclaim_for_build_is_quiet_when_nothing_is_reclaimed() {
    let fixture = Fixture::new();
    let _pool = fixture.pool();
    let host = FakeHost::new();
    host.script_space(&[LOW]);
    assert_eq!(
        super::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    assert_eq!(host.root_scans.load(Ordering::SeqCst), 1);
}

#[test]
fn reclaim_for_build_reports_a_removed_free_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused113 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.script_space(&[LOW, LOW, LOW, OK]);
    let message = super::reclaim_for_build_with(&fixture.main, &fixture.cache, &host)
        .expect("a reclaim message");
    assert!(
        message.contains(&format!(
            "removed the output bases of free slot(s) {}",
            left_value.slot
        )),
        "{message}"
    );
    assert!(!base.exists());
}

#[test]
fn plenty_of_disk_reclaims_nothing_and_takes_no_lock() {
    let fixture = Fixture::new();
    let mut pool = fixture.pool();
    pool.lock_wait = Duration::from_millis(200);
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let orphan = output_base(&roots, "orphan", &fixture.cache.join("gone"));
    let _held = pool.lock().expect("lock");
    host.script_space(&[OK]);
    assert_eq!(
        ops::reclaim_if_low(&pool, &host, None).expect("plenty"),
        None
    );
    host.script_space(&[]);
    assert_eq!(
        ops::reclaim_if_low(&pool, &host, None).expect("unknown"),
        None,
        "an unknown free space is not low"
    );
    host.script_space(&[DiskSpace::new(10 * GIB, 50 * GIB)]);
    assert_eq!(
        ops::reclaim_if_low(&pool, &host, None).expect("small disk"),
        None,
        "under 20 GiB but over 10% free is not low"
    );
    assert_eq!(host.root_scans.load(Ordering::SeqCst), 0);
    assert!(orphan.exists());
}

#[test]
fn low_disk_keeps_orphan_bases_a_server_still_uses() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let orphan = output_base(&roots, "orphan", &fixture.cache.join("gone"));
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: Some(fixture.cache.join("gone")),
        output_base: Some(orphan.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    host.script_space(&[LOW]);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("warning");
    assert!(orphan.exists());
    assert!(!reclaimed.removed);
    assert!(
        reclaimed.warning.message.contains("nothing to reclaim"),
        "{}",
        reclaimed.warning.message
    );
}

#[test]
fn release_on_low_disk_drops_the_least_recently_used_free_base_first() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let ch = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    let base_c = output_base(&roots, "c", &ch.path);
    let _unused114 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let base_b = output_base(&roots, "b", &right_value.path);
    host.advance(10);
    let _unused115 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    let base_a = output_base(&roots, "a", &left_value.path);
    host.advance(10);
    host.serve(71, &right_value.path);
    host.serve(72, &ch.path);
    host.script_space(&[LOW, LOW, OK]);
    let released = ops::release(&pool, &host, &me, &ch.path, true).expect("release c");
    assert!(!base_b.exists());
    assert!(base_a.exists());
    assert!(!base_c.exists(), "release drops the base of its own slot");
    assert_eq!(
        host.shutdown_paths(),
        vec![ch.path, right_value.path.clone()]
    );
    assert_eq!(released.warnings.len(), 1);
    assert_eq!(released.warnings[0].code, "disk_low");
    assert!(
        released.warnings[0].message.contains(&format!(
            "removed the output bases of free slot(s) {}",
            right_value.slot
        )),
        "{}",
        released.warnings[0].message
    );
}

#[test]
fn low_disk_on_another_output_root_reclaims_bases_on_that_root() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused116 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    let orphan = output_base(&roots, "orphan", &fixture.cache.join("gone"));
    host.script_disk(&fixture.cache, OK);
    host.script_disk(&roots, ROOT_LOW);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("warning");
    assert!(!orphan.exists());
    assert!(!base.exists());
    assert!(reclaimed.removed);
    assert!(
        reclaimed.warning.message.contains(&format!(
            "removed 1 orphaned output base(s) and the output bases of free slot(s) {}",
            left_value.slot
        )),
        "{}",
        reclaimed.warning.message
    );
}

#[test]
fn low_disk_on_another_output_root_keeps_bases_on_a_root_with_room() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let low = fixture.cache.join("bazel-root");
    let roomy = fixture.cache.join("bazel-other");
    host.roots.lock().expect("roots").push(low.clone());
    host.roots.lock().expect("roots").push(roomy.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused117 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    host.advance(10);
    let _unused118 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let base_a = output_base(&roomy, "a", &left_value.path);
    let base_b = output_base(&low, "b", &right_value.path);
    let orphan_low = output_base(&low, "orphan", &fixture.cache.join("gone"));
    let orphan_roomy = output_base(&roomy, "orphan", &fixture.cache.join("gone2"));
    host.script_disk(&fixture.cache, OK);
    host.script_disk(&low, ROOT_LOW);
    host.script_disk(&roomy, OK);
    host.serve(73, &right_value.path);
    let shutdowns = host.shutdown_count();
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("warning");
    assert!(!orphan_low.exists());
    assert!(orphan_roomy.exists());
    assert!(!base_b.exists());
    assert!(base_a.exists(), "a base on a disk with room stays");
    assert_eq!(host.shutdown_count(), shutdowns + 1);
    assert!(
        reclaimed.warning.message.contains(&format!(
            "removed 1 orphaned output base(s) and the output bases of free slot(s) {}",
            right_value.slot
        )),
        "{}",
        reclaimed.warning.message
    );
}

#[test]
fn low_disk_on_another_output_root_lists_only_its_free_bases_in_prune() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let low = fixture.cache.join("bazel-root");
    let roomy = fixture.cache.join("bazel-other");
    host.roots.lock().expect("roots").push(low.clone());
    host.roots.lock().expect("roots").push(roomy.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused119 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    let _unused120 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let base_a = output_base(&low, "a", &left_value.path);
    let _unused121 = output_base(&roomy, "b", &right_value.path);
    host.script_disk(&fixture.cache, OK);
    host.script_disk(&low, ROOT_LOW);
    host.script_disk(&roomy, OK);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.bases.len(), 1, "{:?}", plan.bases);
    assert_eq!(plan.bases[0].dir, base_a);
    assert_eq!(plan.bases[0].owner, ops::BaseOwner::Slot(left_value.slot));
}

#[test]
fn low_disk_on_another_output_root_reclaims_before_a_build() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused122 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.script_disk(&fixture.cache, OK);
    host.script_disk(&roots, ROOT_LOW);
    let message = super::reclaim_for_build_with(&fixture.main, &fixture.cache, &host)
        .expect("a reclaim message");
    assert!(
        message.contains(&format!(
            "removed the output bases of free slot(s) {}",
            left_value.slot
        )),
        "{message}"
    );
    assert!(!base.exists());
}

#[test]
fn add_deletes_free_slots_idle_for_thirty_days() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused123 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    let _unused124 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    host.advance(31 * DAY);
    let ch = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    let slots: Vec<u32> = pool.records().iter().map(|record| record.slot).collect();
    assert_eq!(slots, vec![ch.slot]);
    let leftover = if ch.slot == left_value.slot {
        &right_value.path
    } else {
        &left_value.path
    };
    assert!(!leftover.exists());
}

#[test]
fn a_reused_slot_keeps_its_output_base_and_prune_deletes_orphaned_ones() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    let kept = roots.join("aaa");
    let orphan = roots.join("bbb");
    fs::create_dir_all(&kept).expect("kept");
    fs::create_dir_all(orphan.join("external")).expect("orphan");
    fs::write(orphan.join("external").join("fetched"), "x").expect("fetched");
    fs::write(
        orphan.join("DO_NOT_BUILD_HERE"),
        fixture.cache.join("gone").to_string_lossy().as_bytes(),
    )
    .expect("orphan marker");
    fs::write(orphan.join("lock"), "").expect("lock");
    host.roots.lock().expect("roots").push(roots);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    fs::write(
        kept.join("DO_NOT_BUILD_HERE"),
        first.path.to_string_lossy().as_bytes(),
    )
    .expect("kept marker");
    fs::write(kept.join("lock"), "").expect("lock");
    let _unused125 = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    fs::create_dir_all(&kept).expect("kept again");
    fs::write(
        kept.join("DO_NOT_BUILD_HERE"),
        first.path.to_string_lossy().as_bytes(),
    )
    .expect("kept marker again");
    fs::write(kept.join("lock"), "").expect("lock");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    assert_eq!(
        second.path, first.path,
        "the same path keeps the output base"
    );
    assert!(kept.exists());
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.bases.len(), 1);
    assert_eq!(plan.bases[0].dir, orphan);
    assert!(
        host.disk_paths().contains(&orphan),
        "prune measures disk use"
    );
    let _unused126 =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert!(!orphan.exists());
    assert!(kept.exists());
    let _unused127 = ops::release(&pool, &host, &me, &second.path, true).expect("release b");
    host.advance(31 * DAY);
    let later_plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    let _unused128 = ops::prune_apply(&pool, &host, &later_plan, &pool.lock().expect("lock"))
        .expect("apply slots");
    assert!(!second.path.exists());
    assert!(!kept.exists(), "the slot's output base goes with it");
}

#[test]
fn prune_apply_reports_a_free_slot_base_whose_server_will_not_stop_as_skipped() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    host.script_space(&[OK]);
    let _unused129 = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
    let base = output_base(&roots, "aaa", &slot.path);
    host.script_space(&[LOW]);
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: Some(slot.path.clone()),
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    host.stubborn(42);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(pruned.skipped_bases.len(), 1);
    assert_eq!(pruned.skipped_bases[0].dir, base);
    assert_eq!(pruned.skipped_bases[0].reason, "server");
    assert_eq!(
        pruned.skipped_bases[0].owner,
        ops::BaseOwner::Slot(slot.slot)
    );
    assert_eq!(pruned.plan.bases, Vec::<PruneBase>::new());
    assert_eq!(pruned.plan.bytes(), 0);
    assert!(base.exists());
}

#[test]
fn prune_reclaims_output_bases_of_removed_claude_worktree_checkouts() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    let live = fixture.cache.join("repo with space/.claude/worktrees/live");
    let gone = fixture.cache.join("repo with space/.claude/worktrees/gone");
    fs::create_dir_all(&live).expect("live");
    for (name, workspace) in [("live", &live), ("gone", &gone)] {
        let base = roots.join(name);
        fs::create_dir_all(base.join("external")).expect("base");
        fs::write(
            base.join("DO_NOT_BUILD_HERE"),
            format!("{}\r\n", workspace.display()),
        )
        .expect("marker");
        fs::write(base.join("lock"), "").expect("lock");
    }
    host.roots.lock().expect("roots").push(roots.clone());
    let served = output_base(&roots, "served", &fixture.cache.join("served"));
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: None,
        output_base: Some(served.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.bases.len(), 1);
    assert_eq!(plan.bases[0].dir, roots.join("gone"));
    assert_eq!(plan.bases[0].workspace, gone);
    assert_eq!(plan.bases[0].owner, ops::BaseOwner::Orphan);
    assert_eq!(plan.kept_bases.len(), 1);
    assert_eq!(plan.kept_bases[0].dir, served);
    assert_eq!(plan.kept_bases[0].reason, "server");
    let _unused130 =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert!(!roots.join("gone").exists());
    assert!(roots.join("live").exists());
    assert!(served.exists());
}

#[test]
fn prune_apply_deletes_nothing_when_the_pool_lock_is_held_elsewhere() {
    let fixture = Fixture::new();
    let mut pool = fixture.pool();
    pool.lock_wait = Duration::from_millis(200);
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused131 = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    host.advance(31 * DAY);
    assert_eq!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .slots
            .len(),
        1
    );
    let measured = host.disk_paths().len();
    let _held = pool.lock().expect("lock");
    let refused = ops::prune(&pool, &host, true, false, None);
    assert_eq!(refused.expect_err("busy").code, "pool_busy");
    assert!(first.path.exists());
    assert_eq!(
        host.disk_paths().len(),
        measured,
        "planning waits for the pool lock"
    );
}

#[test]
fn release_of_a_slot_waits_for_the_pool_lock() {
    let fixture = Fixture::new();
    let mut pool = fixture.pool();
    pool.lock_wait = Duration::from_millis(200);
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _held = pool.lock().expect("lock");
    let refused = ops::release(&pool, &host, &me, &added.path, true).expect_err("busy");
    assert_eq!(refused.code, "pool_busy");
    assert!(
        refused.message.contains("run the command again"),
        "{}",
        refused.message
    );
    let record = pool.record(added.slot).expect("record");
    assert!(record.held);
    assert_eq!(
        dx_test_scratch::git(&added.path, &added.path, &["branch", "--show-current"]).unwrap(),
        "feature/a"
    );
}

#[test]
fn prune_lists_old_free_slots_and_apply_deletes_them() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.live(10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let ch = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    let _unused132 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    assert!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .is_empty()
    );
    host.advance(31 * DAY);
    let base_c = output_base(&roots, "c", &ch.path);
    host.build_in(&base_c);
    let _unused133 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let base_b = output_base(&roots, "b", &right_value.path);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert!(
        plan.bases.is_empty(),
        "plenty of disk keeps free slots' bases"
    );
    host.script_space(&[LOW]);
    let later_plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(later_plan.slots.len(), 1);
    assert_eq!(later_plan.slots[0].idle_days, 31);
    assert_eq!(later_plan.bases.len(), 1, "{:?}", later_plan.bases);
    assert_eq!(later_plan.bases[0].dir, base_b);
    assert_eq!(
        later_plan.bases[0].owner,
        ops::BaseOwner::Slot(right_value.slot)
    );
    assert!(left_value.path.exists());
    let _unused134 =
        ops::prune_apply(&pool, &host, &later_plan, &pool.lock().expect("lock")).expect("apply");
    assert!(!left_value.path.exists());
    assert!(!base_b.exists());
    assert!(
        right_value.path.exists(),
        "the free slot stays warm without its output base"
    );
    assert!(base_c.exists(), "a held slot keeps its output base");
    let slots: Vec<u32> = pool.records().iter().map(|record| record.slot).collect();
    assert_eq!(slots, vec![right_value.slot, ch.slot]);
    host.script_space(&[OK]);
    assert!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .is_empty()
    );
}

#[test]
fn new_branches_start_from_the_default_branch_of_origin() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let origin_clone = fixture.clone_origin();
    fs::write(origin_clone.join("new.txt"), "n\n").expect("write");
    let _unused135 = dx_test_scratch::git(&origin_clone, &origin_clone, &["add", "."]).unwrap();
    let _unused136 = dx_test_scratch::git(
        &origin_clone,
        &origin_clone,
        &["commit", "--quiet", "-m", "newer"],
    )
    .unwrap();
    let _unused137 = dx_test_scratch::git(
        &origin_clone,
        &origin_clone,
        &["push", "--quiet", "origin", "main"],
    )
    .unwrap();
    let added = ops::add(
        &pool,
        &host,
        &who("s1", 10),
        &AddRequest {
            branch: "feature/fresh".to_owned(),
            create: None,
            force: false,
            unclaimed: false,
        },
    )
    .expect("add");
    assert!(
        added.path.join("new.txt").is_file(),
        "fetched before branching"
    );
}

#[test]
fn worktreeinclude_files_are_copied_into_the_slot() {
    let fixture = Fixture::new();
    fs::write(fixture.main.join(".gitignore"), ".env\n").expect("ignore");
    fs::write(fixture.main.join(".worktreeinclude"), ".env\n").expect("include");
    let _unused138 = dx_test_scratch::git(&fixture.main, &fixture.main, &["add", "."]).unwrap();
    let _unused139 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["commit", "--quiet", "-m", "include"],
    )
    .unwrap();
    let _unused140 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["push", "--quiet", "origin", "main"],
    )
    .unwrap();
    fs::write(fixture.main.join(".env"), "SECRET=1\n").expect("env");
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(
        fs::read_to_string(added.path.join(".env")).expect("copied"),
        "SECRET=1\n"
    );
}

pub(crate) fn include_user_bazelrc(fixture: &Fixture) {
    include_files(fixture, "user.bazelrc\n");
}

pub(crate) fn include_files(fixture: &Fixture, names: &str) {
    fs::write(fixture.main.join(".gitignore"), names).expect("ignore");
    fs::write(fixture.main.join(".worktreeinclude"), names).expect("include");
    let _unused141 = dx_test_scratch::git(&fixture.main, &fixture.main, &["add", "."]).unwrap();
    let _unused142 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["commit", "--quiet", "-m", "include"],
    )
    .unwrap();
    let _unused143 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["push", "--quiet", "origin", "main"],
    )
    .unwrap();
}

pub(crate) fn with_slot_settings(user: &str) -> String {
    format!(
        "# dx: worktree slot settings begin\n{SLOT_RC_LINE}\n# dx: worktree slot settings end\n{user}"
    )
}

#[test]
fn a_new_slot_gets_user_bazelrc_after_its_slot_settings_without_its_output_base() {
    let stale = "# dx: worktree slot settings begin\nstartup --max_idle_secs=7\n# dx: worktree slot settings end\n";
    for main_rc in [MAIN_BAZELRC.to_owned(), format!("{stale}{MAIN_BAZELRC}")] {
        let fixture = Fixture::new();
        include_user_bazelrc(&fixture);
        fs::write(fixture.main.join("user.bazelrc"), &main_rc).expect("bazelrc");
        let pool = fixture.pool();
        let host = FakeHost::new();
        let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
        assert!(!added.reused);
        assert_eq!(
            fs::read_to_string(added.path.join("user.bazelrc")).expect("copied"),
            with_slot_settings(SLOT_BAZELRC),
            "{main_rc}"
        );
        assert_eq!(
            *host.slot_rc_reads.lock().expect("reads"),
            [SLOT_BAZELRC],
            "the slot settings come from the user's own lines"
        );
    }
}

#[test]
fn a_reused_slot_gets_user_bazelrc_back_after_its_clean() {
    let fixture = Fixture::new();
    include_user_bazelrc(&fixture);
    fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused144 = dx_test_scratch::git(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    )
    .unwrap();
    let _unused145 = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    fs::remove_file(first.path.join("user.bazelrc")).expect("drop the copy");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("add b");
    assert_eq!(second.path, first.path);
    assert_eq!(
        fs::read_to_string(second.path.join("user.bazelrc")).expect("copied"),
        with_slot_settings(SLOT_BAZELRC)
    );
}

#[test]
fn adding_a_held_branch_again_rewrites_its_slot_settings_and_keeps_the_user_lines() {
    let begin = "# dx: worktree slot settings begin\n";
    let end = "# dx: worktree slot settings end\n";
    let fresh = "startup --max_idle_secs=900";
    let mine = "build --config=mine\n";
    let stale = format!("{begin}startup --max_idle_secs=7\n{end}{mine}");
    let settled = format!("{begin}{fresh}\n{end}{mine}");
    let only_settings = format!("{begin}{fresh}\n{end}");
    let unclosed = format!("{begin}startup --max_idle_secs=7\n{mine}");
    for (slot_rc, want) in [
        (Some(mine.to_owned()), Ok(settled.clone())),
        (Some(stale), Ok(settled)),
        (None, Ok(only_settings)),
        (Some(unclosed.clone()), Err(unclosed)),
    ] {
        let fixture = Fixture::new();
        include_user_bazelrc(&fixture);
        fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
        let copy = first.path.join("user.bazelrc");
        match &slot_rc {
            Some(text) => fs::write(&copy, text).expect("edit"),
            None => fs::remove_file(&copy).expect("drop"),
        }
        *host.slot_rc.lock().expect("slot rc") = vec![fresh.to_owned()];
        let again = ops::add(&pool, &host, &me, &existing("feature/a"));
        let found = fs::read_to_string(&copy).expect("copy");
        match want {
            Ok(text) => {
                let again = again.expect("add again");
                assert!(again.reused, "{slot_rc:?}");
                assert_eq!(again.path, first.path, "{slot_rc:?}");
                assert_eq!(found, text, "{slot_rc:?}");
            }
            Err(text) => {
                assert_eq!(again.expect_err("unclosed").code, "io_failed");
                assert_eq!(found, text, "{slot_rc:?}");
            }
        }
    }
}

#[test]
fn an_unclosed_slot_settings_block_fails_add_and_keeps_the_slot() {
    let unclosed = format!("# dx: worktree slot settings begin\n{MAIN_BAZELRC}");
    let fixture = Fixture::new();
    include_user_bazelrc(&fixture);
    fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    fs::write(first.path.join("user.bazelrc"), &unclosed).expect("edit");
    assert!(keep(&host, &pool.main, &first.path).is_some());
    fs::write(fixture.main.join("user.bazelrc"), &unclosed).expect("main");
    let refused = ops::add(&pool, &host, &me, &create("feature/b")).expect_err("unclosed");
    assert_eq!(refused.code, "io_failed");
}

#[test]
fn a_main_checkout_without_user_bazelrc_gives_a_slot_only_its_slot_settings() {
    for (included, settings, want) in [
        (
            true,
            vec![SLOT_RC_LINE.to_owned()],
            Some(with_slot_settings("")),
        ),
        (true, Vec::new(), None),
        (false, vec![SLOT_RC_LINE.to_owned()], None),
    ] {
        let fixture = Fixture::new();
        if included {
            include_user_bazelrc(&fixture);
        } else {
            include_files(&fixture, ".env\n");
        }
        let pool = fixture.pool();
        let host = FakeHost::new();
        *host.slot_rc.lock().expect("slot rc") = settings;
        let me = who("s1", 10);
        let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
        let copy = added.path.join("user.bazelrc");
        assert_eq!(fs::read_to_string(&copy).ok(), want, "included: {included}");
        let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
        assert_eq!(
            keep(&host, &pool.main, &added.path),
            None,
            "included: {included}"
        );
    }
}

#[test]
fn the_lease_is_found_from_a_path_inside_the_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let inner = added.path.join("sub").join("dir");
    fs::create_dir_all(&inner).expect("dirs");
    let (slot_path, record) = super::pool::lease_for_workspace(&inner).expect("lease");
    assert_eq!(slot_path, added.path);
    assert_eq!(record.session.as_deref(), Some("s1"));
    assert!(record.held);
    assert!(super::pool::lease_for_workspace(&fixture.main).is_none());
}

#[test]
fn only_canonical_slot_numbers_name_a_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let base = added.path.parent().expect("base").to_path_buf();
    for name in ["01", "+1"] {
        let alias = base.join(name);
        fs::create_dir_all(&alias).expect("alias");
        assert_eq!(pool.slot_of(&alias), None, "{name}");
        assert!(super::pool::lease_for_workspace(&alias).is_none(), "{name}");
    }
}

pub(crate) fn hand_checkout(fixture: &Fixture, name: &str) -> PathBuf {
    let hand = fixture.cache.parent().expect("parent").join(name);
    let _unused185 = dx_test_scratch::git(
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
    )
    .unwrap();
    hand
}

pub(crate) fn detached_checkout(fixture: &Fixture, name: &str, rev: &str) -> PathBuf {
    let hand = fixture.cache.parent().expect("parent").join(name);
    let _unused186 = dx_test_scratch::git(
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
    )
    .unwrap();
    hand
}

pub(crate) fn age_checkout(checkout: &Path, secs: u64) {
    let admin = PathBuf::from(
        dx_test_scratch::git(checkout, checkout, &["rev-parse", "--absolute-git-dir"]).unwrap(),
    );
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

fn kept_reason(plan: &ops::PrunePlan, path: &Path) -> Option<&'static str> {
    plan.kept_externals
        .iter()
        .find(|item| item.path == path)
        .map(|item| item.reason)
}

#[test]
fn release_removes_a_clean_pushed_external_worktree() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let hand = hand_checkout(&fixture, "by-hand");
    let _unused187 = dx_test_scratch::git(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "by-hand"],
    )
    .unwrap();
    host.serve(74, &hand);
    let released =
        ops::release(&pool, &host, &who("s1", 10), &hand, false).expect("release external");
    assert!(released.removed);
    assert_eq!(released.slot, None);
    assert_eq!(released.branch.as_deref(), Some("by-hand"));
    assert!(!hand.exists());
    assert_eq!(host.shutdown_count(), 1);
    assert_eq!(host.servers(), Vec::<Server>::new());
    assert!(
        !dx_test_scratch::git(&fixture.main, &fixture.main, &["worktree", "list"])
            .unwrap()
            .contains("by-hand")
    );
    assert!(
        dx_test_scratch::git(
            &fixture.main,
            &fixture.main,
            &["branch", "--list", "by-hand"]
        )
        .unwrap()
        .contains("by-hand")
    );
}

#[test]
fn release_reports_busy_when_an_external_worktree_cannot_be_deleted() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let hand = hand_checkout(&fixture, "by-hand");
    let _unused188 = dx_test_scratch::git(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "by-hand"],
    )
    .unwrap();
    host.stick(&hand);
    let refused = ops::release(&pool, &host, &who("s1", 10), &hand, false).expect_err("busy");
    assert_eq!(refused.code, "busy");
    assert!(hand.exists());
}

#[test]
fn release_refuses_a_dirty_or_unpushed_external_worktree_until_forced() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let hand = hand_checkout(&fixture, "by-hand");
    let _unused189 = dx_test_scratch::git(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "by-hand"],
    )
    .unwrap();
    fs::write(hand.join("wip.txt"), "x").expect("wip");
    let dirty = ops::release(&pool, &host, &me, &hand, false).expect_err("dirty");
    assert_eq!(dirty.code, "dirty_slot");
    assert!(hand.exists());
    fs::remove_file(hand.join("wip.txt")).expect("clean");
    fs::write(hand.join("b.txt"), "y").expect("b");
    let _unused190 = dx_test_scratch::git(&hand, &hand, &["add", "."]).unwrap();
    let _unused191 =
        dx_test_scratch::git(&hand, &hand, &["commit", "--quiet", "-m", "local"]).unwrap();
    let ahead = ops::release(&pool, &host, &me, &hand, false).expect_err("unpushed");
    assert_eq!(ahead.code, "unpushed_commits");
    assert!(hand.exists());
    fs::write(hand.join("wip.txt"), "x").expect("wip");
    let _unused192 = ops::release(&pool, &host, &me, &hand, true).expect("forced");
    assert!(!hand.exists());
}

#[test]
fn release_rechecks_an_external_worktree_after_taking_the_lock() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let hand = hand_checkout(&fixture, "by-hand");
    let _unused193 = dx_test_scratch::git(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "by-hand"],
    )
    .unwrap();
    *host.edit_on_scan.lock().expect("edit") = Some(hand.join("late.txt"));
    let dirty = ops::release(&pool, &host, &who("s1", 10), &hand, false).expect_err("dirty");
    assert_eq!(dirty.code, "dirty_slot");
    assert!(hand.join("late.txt").exists());
}

#[test]
fn release_rejects_paths_that_are_not_worktrees() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let refused =
        ops::release(&pool, &host, &who("s1", 10), &fixture.main, true).expect_err("main checkout");
    assert_eq!(refused.code, "not_a_slot");
    assert!(
        refused.message.contains("dx worktree list"),
        "{}",
        refused.message
    );
    assert!(fixture.main.exists());
}

#[test]
fn refusals_name_the_next_step() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let invalid = ops::add(&pool, &host, &me, &existing("x y")).expect_err("invalid");
    assert_eq!(invalid.code, "invalid_branch");
    assert!(
        invalid.message.contains("check-ref-format"),
        "{}",
        invalid.message
    );
    let unknown_request = AddRequest {
        create: Some("nope".to_owned()),
        ..existing("feature/n")
    };
    let unknown = ops::add(&pool, &host, &me, &unknown_request).expect_err("unknown");
    assert_eq!(unknown.code, "unknown_ref");
    assert!(
        unknown.message.contains("--create=origin/"),
        "{}",
        unknown.message
    );
    let empty = pool.slot_path(9);
    fs::create_dir_all(&empty).expect("slot dir");
    let missing = ops::release(&pool, &host, &me, &empty, false).expect_err("no lease");
    assert_eq!(missing.code, "not_a_slot");
    assert!(missing.message.contains("slot 9"), "{}", missing.message);
    assert!(
        missing.message.contains("dx worktree list"),
        "{}",
        missing.message
    );
    let unheld = ops::path_of(&pool, "feature/none").expect_err("unheld");
    assert_eq!(unheld.code, "branch_not_held");
    assert!(
        unheld.message.contains("dx worktree add feature/none"),
        "{}",
        unheld.message
    );
    let _unused194 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["remote", "remove", "origin"],
    )
    .unwrap();
    let no_default = ops::add(&pool, &host, &me, &existing("feature/fresh")).expect_err("no base");
    assert_eq!(no_default.code, "no_default_branch");
    assert!(
        no_default.message.contains("--create=<ref>"),
        "{}",
        no_default.message
    );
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
        let _output = dx_test_scratch::git(dir, dir, &args).unwrap();
    }
}

#[test]
fn prune_removes_clean_external_worktrees_on_merged_branches_only() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let merged = hand_checkout(&fixture, "merged");
    fs::write(merged.join("m.txt"), "m").expect("m");
    merge_into_main(&fixture, &merged);
    let fresh = hand_checkout(&fixture, "fresh");
    let locked = hand_checkout(&fixture, "locked-merged");
    let serving = hand_checkout(&fixture, "serving-merged");
    for hand in [&locked, &serving] {
        let _unused201 =
            dx_test_scratch::git(hand, hand, &["push", "--quiet", "-u", "origin", "HEAD"]).unwrap();
    }
    let _unused202 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["worktree", "lock", &locked.to_string_lossy()],
    )
    .unwrap();
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 1,
        workspace: Some(serving.clone()),
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let open = hand_checkout(&fixture, "open");
    let dirty = hand_checkout(&fixture, "dirty-merged");
    fs::write(open.join("c.txt"), "z").expect("c");
    let _unused203 = dx_test_scratch::git(&open, &open, &["add", "."]).unwrap();
    let _unused204 =
        dx_test_scratch::git(&open, &open, &["commit", "--quiet", "-m", "open work"]).unwrap();
    let _unused205 =
        dx_test_scratch::git(&open, &open, &["push", "--quiet", "-u", "origin", "open"]).unwrap();
    fs::write(dirty.join("wip.txt"), "x").expect("wip");
    let roots = fixture.cache.join("bazel-root");
    let base = roots.join("merged-base");
    fs::create_dir_all(&base).expect("base");
    fs::write(
        base.join("DO_NOT_BUILD_HERE"),
        merged.to_string_lossy().as_bytes(),
    )
    .expect("marker");
    fs::write(base.join("lock"), "").expect("lock");
    host.roots.lock().expect("roots").push(roots);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    let paths: Vec<&PathBuf> = plan.externals.iter().map(|item| &item.path).collect();
    assert_eq!(paths, vec![&merged]);
    assert!(merged.exists());
    for (path, reason) in [
        (&fresh, "local"),
        (&open, "unmerged"),
        (&dirty, "dirty"),
        (&locked, "locked"),
        (&serving, "server"),
    ] {
        assert_eq!(kept_reason(&plan, path), Some(reason), "{}", path.display());
    }
    assert_eq!(plan.kept_externals.len(), 5);
    let _unused206 =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert!(!merged.exists());
    assert!(!base.exists());
    assert!(open.exists());
    assert!(dirty.exists());
    assert!(fresh.exists());
    assert!(locked.exists());
    assert!(serving.exists());
    assert_eq!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .externals,
        Vec::<PruneExternal>::new()
    );
}

#[test]
fn prune_removes_external_worktrees_whose_upstream_branch_was_deleted() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = hand_checkout(&fixture, "topic");
    fs::write(hand.join("t.txt"), "t").expect("t");
    let _unused207 = dx_test_scratch::git(&hand, &hand, &["add", "."]).unwrap();
    let _unused208 =
        dx_test_scratch::git(&hand, &hand, &["commit", "--quiet", "-m", "topic"]).unwrap();
    let _unused209 =
        dx_test_scratch::git(&hand, &hand, &["push", "--quiet", "-u", "origin", "topic"]).unwrap();
    let _unused210 =
        dx_test_scratch::git(&hand, &hand, &["push", "--quiet", "origin", "topic:kept"]).unwrap();
    let follower = tracking_checkout(&fixture, "follower", "origin/topic");
    assert_eq!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .externals,
        Vec::<PruneExternal>::new()
    );
    let _unused211 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["push", "--quiet", "origin", "--delete", "topic"],
    )
    .unwrap();
    let _unused212 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["fetch", "--quiet", "--prune", "origin"],
    )
    .unwrap();
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1);
    assert_eq!(plan.externals[0].path, hand);
    assert!(follower.exists());
}

pub(crate) fn tracking_checkout(fixture: &Fixture, name: &str, upstream: &str) -> PathBuf {
    let hand = fixture.cache.parent().expect("parent").join(name);
    let _unused213 = dx_test_scratch::git(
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
    )
    .unwrap();
    hand
}

#[test]
fn prune_keeps_unpushed_branch_created_from_the_default_branch() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let fresh = tracking_checkout(&fixture, "fresh", "origin/main");
    assert_eq!(
        dx_test_scratch::git(
            &fixture.main,
            &fixture.main,
            &["for-each-ref", "--format=%(upstream)", "refs/heads/fresh"]
        )
        .unwrap(),
        "refs/remotes/origin/main"
    );
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals, Vec::<PruneExternal>::new());
    assert_eq!(kept_reason(&plan, &fresh), Some("local"));
    let _unused214 =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert!(fresh.exists());
}

#[test]
fn prune_lists_detached_external_worktrees_as_removable_or_kept() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let old = detached_checkout(&fixture, "old", "origin/main");
    let fresh = detached_checkout(&fixture, "fresh", "origin/main");
    let ahead = detached_checkout(&fixture, "ahead", "origin/main");
    fs::write(ahead.join("a2.txt"), "a").expect("a2");
    let _unused215 = dx_test_scratch::git(&ahead, &ahead, &["add", "."]).unwrap();
    let _unused216 =
        dx_test_scratch::git(&ahead, &ahead, &["commit", "--quiet", "-m", "local"]).unwrap();
    let side = detached_checkout(&fixture, "side", "origin/main");
    fs::write(side.join("s.txt"), "s").expect("s");
    let _unused217 = dx_test_scratch::git(&side, &side, &["add", "."]).unwrap();
    let _unused218 =
        dx_test_scratch::git(&side, &side, &["commit", "--quiet", "-m", "side"]).unwrap();
    let _unused219 = dx_test_scratch::git(
        &side,
        &side,
        &["push", "--quiet", "origin", "HEAD:refs/heads/side"],
    )
    .unwrap();
    let dirty = detached_checkout(&fixture, "dirty", "origin/main");
    fs::write(dirty.join("wip.txt"), "x").expect("wip");
    let roots = fixture.cache.join("bazel-root");
    let base = roots.join("old-base");
    fs::create_dir_all(&base).expect("base");
    fs::write(
        base.join("DO_NOT_BUILD_HERE"),
        old.to_string_lossy().as_bytes(),
    )
    .expect("marker");
    fs::write(base.join("lock"), "").expect("lock");
    host.roots.lock().expect("roots").push(roots);
    let two_days_ago = host.now() - 2 * 24 * 60 * 60;
    for checkout in [&old, &ahead, &side, &dirty] {
        age_checkout(checkout, two_days_ago);
    }
    age_checkout(&fresh, host.now() - 60 * 60);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1, "{plan:?}");
    assert_eq!(plan.externals[0].path, old);
    assert_eq!(plan.externals[0].branch, None);
    for (path, reason) in [
        (&fresh, "recent"),
        (&ahead, "unpushed"),
        (&side, "unmerged"),
        (&dirty, "dirty"),
    ] {
        assert_eq!(kept_reason(&plan, path), Some(reason), "{}", path.display());
    }
    assert!(plan.kept_externals.iter().all(|item| item.branch.is_none()));
    let _unused220 =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert!(!old.exists());
    assert!(!base.exists());
    for path in [&fresh, &ahead, &side, &dirty] {
        assert!(path.exists(), "{}", path.display());
    }
    assert_eq!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .externals,
        Vec::<PruneExternal>::new()
    );
}

pub(crate) fn upstream_deleted_checkout(fixture: &Fixture) -> PathBuf {
    let hand = hand_checkout(fixture, "topic");
    fs::write(hand.join("t.txt"), "t").expect("t");
    let _unused221 = dx_test_scratch::git(&hand, &hand, &["add", "."]).unwrap();
    let _unused222 =
        dx_test_scratch::git(&hand, &hand, &["commit", "--quiet", "-m", "topic"]).unwrap();
    let _unused223 =
        dx_test_scratch::git(&hand, &hand, &["push", "--quiet", "-u", "origin", "topic"]).unwrap();
    let _unused224 =
        dx_test_scratch::git(&hand, &hand, &["push", "--quiet", "origin", "topic:kept"]).unwrap();
    let _unused225 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["push", "--quiet", "origin", "--delete", "topic"],
    )
    .unwrap();
    let _unused226 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["fetch", "--quiet", "--prune", "origin"],
    )
    .unwrap();
    hand
}

#[test]
fn prune_apply_keeps_external_worktree_that_turns_dirty_after_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1);
    fs::write(hand.join("wip.txt"), "x").expect("wip");
    let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
        .expect("apply")
        .kept;
    assert!(hand.join("wip.txt").exists());
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].path, hand);
    assert_eq!(kept[0].branch.as_deref(), Some("topic"));
    assert_eq!(kept[0].reason, "dirty");
}

#[test]
fn prune_apply_keeps_external_worktree_that_gains_a_commit_after_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1);
    fs::write(hand.join("late.txt"), "l").expect("late");
    let _unused227 = dx_test_scratch::git(&hand, &hand, &["add", "."]).unwrap();
    let _unused228 =
        dx_test_scratch::git(&hand, &hand, &["commit", "--quiet", "-m", "late"]).unwrap();
    let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
        .expect("apply")
        .kept;
    assert!(hand.join("late.txt").exists());
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "unpushed");
}

#[test]
fn prune_apply_keeps_external_worktree_that_starts_a_server_after_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1);
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 1,
        workspace: Some(hand.clone()),
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
        .expect("apply")
        .kept;
    assert!(hand.exists());
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "server");
}

#[test]
fn prune_apply_removes_external_worktree_still_clean_at_apply() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
        .expect("apply")
        .kept;
    assert_eq!(kept, Vec::<PruneKept>::new());
    assert!(!hand.exists());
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
    host.advance(31 * DAY);
    let path = slot.path.clone();
    (slot, path, base)
}

#[test]
fn prune_apply_skips_a_slot_that_cannot_be_deleted_as_busy() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path, _base) = idle_slot_with_base(&fixture, &host, &pool);
    host.stick(&path);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(pruned.skipped_slots.len(), 1);
    assert_eq!(pruned.skipped_slots[0].slot, slot.slot);
    assert_eq!(pruned.skipped_slots[0].reason, "busy");
    assert!(pruned.plan.slots.is_empty(), "a skipped slot is not pruned");
    assert_eq!(pruned.plan.bytes(), 0);
    let record = pool.record(slot.slot).expect("the record stays");
    assert!(record.health.broken && !record.held);
    let next = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(next.slots.len(), 1, "the next prune finds it again");
    host.unstick();
    let pruned_again = ops::prune(&pool, &host, true, false, None).expect("prune again");
    assert_eq!(pruned_again.skipped_slots, Vec::<PruneSkippedSlot>::new());
    assert_eq!(pruned_again.plan.slots.len(), 1);
    assert!(!path.exists());
    assert!(pool.record(slot.slot).is_none());
}

#[test]
fn add_never_leases_a_slot_that_failed_to_delete() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path, _base) = idle_slot_with_base(&fixture, &host, &pool);
    host.stick(&path);
    let _unused230 = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(pool.record(slot.slot).expect("record").health.broken);
    let me = who("s2", 11);
    let again = ops::add(&pool, &host, &me, &create("feature/a2")).expect("add");
    assert_ne!(again.slot, slot.slot, "the broken slot is not leased");
    assert!(pool.record(slot.slot).expect("record").health.broken);
    host.unstick();
    let other = ops::add(&pool, &host, &me, &create("feature/b")).expect("add after");
    assert_ne!(other.slot, slot.slot);
    assert!(!path.exists(), "add deletes the broken slot once it can");
    assert!(pool.record(slot.slot).is_none());
}

#[test]
fn prune_apply_prunes_a_slot_and_skips_its_stuck_output_base_as_orphaned() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path, base) = idle_slot_with_base(&fixture, &host, &pool);
    host.stick(&base);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(pruned.skipped_slots, Vec::<PruneSkippedSlot>::new());
    assert_eq!(pruned.plan.slots.len(), 1);
    assert_eq!(pruned.plan.bytes(), 4096, "the stuck base is not counted");
    assert_eq!(pruned.skipped_bases.len(), 1);
    assert_eq!(pruned.skipped_bases[0].dir, base);
    assert_eq!(pruned.skipped_bases[0].owner, ops::BaseOwner::Orphan);
    assert_eq!(pruned.skipped_bases[0].reason, "busy");
    assert!(!path.exists());
    assert!(pool.record(slot.slot).is_none());
    assert!(base.exists());
    let next = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(next.bases.len(), 1, "the base is an orphan now");
    assert_eq!(next.bases[0].dir, base);
}

#[test]
fn prune_apply_skips_stuck_bases_as_busy() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let orphan = output_base(&roots, "bbb", &fixture.cache.join("gone"));
    let _unused231 = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
    let owned = output_base(&roots, "aaa", &slot.path);
    host.stick(&owned);
    host.stick(&orphan);
    let pruned = ops::prune(&pool, &host, true, true, None).expect("prune");
    assert_eq!(pruned.skipped_bases.len(), 2);
    assert!(
        pruned
            .skipped_bases
            .iter()
            .all(|base| base.reason == "busy")
    );
    assert!(
        pruned
            .skipped_bases
            .iter()
            .any(|base| base.owner == ops::BaseOwner::Orphan)
    );
    assert_eq!(pruned.plan.bases, Vec::<PruneBase>::new());
    assert_eq!(pruned.plan.bytes(), 0);
    assert!(owned.exists() && orphan.exists());
}

#[test]
fn prune_apply_keeps_a_stuck_external_worktree_as_busy() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    host.stick(&hand);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(pruned.kept.len(), 1);
    assert_eq!(pruned.kept[0].reason, "busy");
    assert_eq!(pruned.plan.externals, Vec::<PruneExternal>::new());
    assert_eq!(pruned.plan.bytes(), 0);
}

#[test]
fn prune_apply_still_removes_other_bases_of_an_external_worktree_with_a_stuck_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let hand = upstream_deleted_checkout(&fixture);
    let stuck = output_base(&roots, "aaa", &hand);
    let freed = output_base(&roots, "bbb", &hand);
    host.stick(&stuck);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(pruned.kept.len(), 1);
    assert_eq!(pruned.kept[0].reason, "busy");
    assert!(!hand.exists());
    assert!(stuck.exists());
    assert!(!freed.exists(), "the other base is still removed");
}

#[test]
fn prune_apply_skips_a_slot_taken_after_the_plan_as_held() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path, _base) = idle_slot_with_base(&fixture, &host, &pool);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.slots.len(), 1);
    let taken = ops::add(&pool, &host, &who("s2", 11), &create("feature/b")).expect("take");
    assert_eq!(taken.slot, slot.slot);
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert_eq!(applied.skipped_slots.len(), 1);
    assert_eq!(applied.skipped_slots[0].reason, "held");
    assert!(path.exists());
}

#[test]
fn list_skips_disk_unless_asked() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let roots = fixture.cache.join("bazel-root");
    let base = roots.join("aaa");
    fs::create_dir_all(&base).expect("base");
    fs::write(
        base.join("DO_NOT_BUILD_HERE"),
        added.path.to_string_lossy().as_bytes(),
    )
    .expect("marker");
    fs::write(base.join("lock"), "").expect("lock");
    host.roots.lock().expect("roots").push(roots);
    let hand = hand_checkout(&fixture, "by-hand");
    host.disk_calls.lock().expect("disk").clear();
    let scans = host.root_scans.load(Ordering::SeqCst);

    let quick = ops::list(&pool, &host, false).expect("list");
    assert!(host.disk_paths().is_empty(), "list runs no du by default");
    assert_eq!(host.root_scans.load(Ordering::SeqCst), scans);
    assert_eq!(quick.rows.len(), 2);
    assert!(quick.rows.iter().all(|row| row.disk_bytes.is_none()));
    assert_eq!(quick.disk_bytes, None);

    let measured = ops::list(&pool, &host, true).expect("list --disk");
    let paths = host.disk_paths();
    assert!(paths.contains(&added.path));
    assert!(paths.contains(&base));
    assert!(paths.contains(&hand));
    let slot = measured
        .rows
        .iter()
        .find(|row| row.slot == Some(added.slot))
        .expect("slot row");
    assert_eq!(slot.disk_bytes, Some(8192), "slot plus its output base");
    let external = measured
        .rows
        .iter()
        .find(|row| row.state == State::External)
        .expect("external row");
    assert_eq!(external.disk_bytes, Some(4096));
    assert_eq!(measured.disk_bytes, Some(8192));
}

#[cfg(unix)]
pub(crate) fn physical(path: &Path) -> PathBuf {
    fs::canonicalize(path).expect("canonical")
}

#[cfg(unix)]
#[test]
fn a_symlinked_cache_still_finds_the_slot_output_base_and_prune_deletes_it() {
    let fixture = Fixture::linked();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    let kept = roots.join("aaa");
    fs::create_dir_all(&kept).expect("kept");
    host.roots.lock().expect("roots").push(roots);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let real = physical(&first.path);
    assert_ne!(real, first.path);
    fs::write(
        kept.join("DO_NOT_BUILD_HERE"),
        real.to_string_lossy().as_bytes(),
    )
    .expect("kept marker");
    fs::write(kept.join("lock"), "").expect("lock");
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert!(plan.bases.is_empty(), "{:?}", plan.bases);
    let _unused232 = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    fs::create_dir_all(&kept).expect("kept again");
    fs::write(
        kept.join("DO_NOT_BUILD_HERE"),
        real.to_string_lossy().as_bytes(),
    )
    .expect("kept marker again");
    fs::write(kept.join("lock"), "").expect("lock");
    host.advance(31 * DAY);
    host.disk_calls.lock().expect("disk").clear();
    let later_plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(later_plan.slots.len(), 1);
    assert_eq!(later_plan.slots[0].bytes, 8192, "slot plus its output base");
    assert!(host.disk_paths().contains(&kept));
    let _unused233 =
        ops::prune_apply(&pool, &host, &later_plan, &pool.lock().expect("lock")).expect("apply");
    assert!(!first.path.exists());
    assert!(!real.exists());
    assert!(!kept.exists(), "the slot's output base goes with it");
}

#[cfg(unix)]
#[test]
fn a_symlinked_cache_counts_the_output_base_in_list_disk() {
    let fixture = Fixture::linked();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let roots = fixture.cache.join("bazel-root");
    let base = roots.join("aaa");
    fs::create_dir_all(&base).expect("base");
    fs::write(
        base.join("DO_NOT_BUILD_HERE"),
        physical(&added.path).to_string_lossy().as_bytes(),
    )
    .expect("marker");
    fs::write(base.join("lock"), "").expect("lock");
    host.roots.lock().expect("roots").push(roots);
    let listing = ops::list(&pool, &host, true).expect("list --disk");
    let slot = listing
        .rows
        .iter()
        .find(|row| row.slot == Some(added.slot))
        .expect("slot row");
    assert_eq!(slot.disk_bytes, Some(8192), "slot plus its output base");
}

#[cfg(unix)]
#[test]
fn a_symlinked_cache_gives_the_same_session_its_branch_back() {
    let fixture = Fixture::linked();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let again = ops::add(&pool, &host, &who("s1", 10), &existing("feature/a")).expect("again");
    assert!(again.reused);
    assert_eq!(again.path, added.path);
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("held");
    assert_eq!(refused.code, "branch_held");
    assert!(refused.message.contains("slot 1"), "{}", refused.message);
    host.advance(ops::STOP_GRACE_SECS);
    host.alive.lock().expect("alive").clear();
    let taken = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect("takeover");
    assert_eq!(taken.path, added.path);
}

#[cfg(unix)]
#[test]
fn a_symlinked_cache_sees_the_server_of_a_slot() {
    let fixture = Fixture::linked();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 1,
        workspace: Some(physical(&added.path)),
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let listing = ops::list(&pool, &host, false).expect("list");
    let slot = listing
        .rows
        .iter()
        .find(|row| row.slot == Some(added.slot))
        .expect("slot row");
    assert!(slot.server);
}

#[test]
fn list_reports_the_shared_disk_cache_size_with_disk() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let cache = fixture.cache.join("dx").join("disk-cache");
    *host.disk_cache.lock().expect("disk cache") = Some(cache.clone());
    assert_eq!(
        ops::list(&pool, &host, false)
            .expect("list")
            .disk_cache_bytes,
        None
    );
    assert_eq!(
        ops::list(&pool, &host, true)
            .expect("list")
            .disk_cache_bytes,
        Some(0)
    );
    fs::create_dir_all(&cache).expect("cache dir");
    host.disk_calls.lock().expect("disk").clear();
    assert_eq!(
        ops::list(&pool, &host, true)
            .expect("list")
            .disk_cache_bytes,
        Some(4096)
    );
    assert!(host.disk_paths().contains(&cache));
    *host.disk_cache.lock().expect("disk cache") = None;
    assert_eq!(
        ops::list(&pool, &host, true)
            .expect("list")
            .disk_cache_bytes,
        Some(0)
    );
}

#[test]
fn list_reports_memory_servers_and_free_cache_disk() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let servers = vec![
        Server::new(7, 3 * GIB, Some(PathBuf::from("/elsewhere")), None, None),
        Server::new(8, GIB, None, None, None),
    ];
    host.servers
        .lock()
        .expect("servers")
        .extend(servers.clone());
    *host.memory.lock().expect("memory") = (Some(30 * GIB), Some(12 * GIB));
    host.disks
        .lock()
        .expect("disks")
        .push((pool.base.clone(), DiskSpace::new(40 * GIB, 400 * GIB)));
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(
        listing.capacity,
        ops::Capacity::new(Some(40 * GIB), Some(12 * GIB), Some(30 * GIB), servers)
    );
    assert_eq!(listing.capacity.servers_rss_bytes(), 4 * GIB);
    *host.memory.lock().expect("memory") = (None, None);
    host.disks.lock().expect("disks").clear();
    let blind = ops::capacity(&pool, &host, Vec::new());
    assert_eq!(blind, ops::Capacity::default());
}

#[test]
fn disk_cache_bytes_is_zero_for_a_missing_directory_and_measured_otherwise() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let cache = fixture.cache.join("dx").join("disk-cache");
    *host.disk_cache.lock().expect("disk cache") = Some(cache.clone());
    assert_eq!(ops::disk_cache_bytes(&host).expect("bytes"), 0);
    fs::create_dir_all(&cache).expect("cache dir");
    assert_eq!(ops::disk_cache_bytes(&host).expect("bytes"), 4096);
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

#[test]
fn list_disk_stops_at_the_next_measure_after_a_signal() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let _unused235 = two_stale_slots(&pool, &host);
    host.stop_after(1, 15);
    let error = ops::list(&pool, &host, true).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert_eq!(error.code, "cancelled");
    assert_eq!(error.exit(), 143i32);
    assert_eq!(host.disk_paths().len(), 1);
}

#[test]
fn list_disk_measures_nothing_when_a_signal_came_first() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let _unused236 = two_stale_slots(&pool, &host);
    host.stop_after(0, 15);
    let error = ops::list(&pool, &host, true).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert_eq!(host.disk_paths(), Vec::<PathBuf>::new());
}

#[test]
fn prune_plan_stops_measuring_after_a_signal() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let _unused237 = two_stale_slots(&pool, &host);
    host.stop_after(1, 15);
    let error = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert_eq!(error.exit(), 143i32);
    assert_eq!(host.disk_paths().len(), 1);
    host.disk_calls.lock().expect("disk").clear();
    host.stop_after(0, 2);
    let plan_error = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect_err("stopped");
    assert_eq!(plan_error.signal, Some(2i32));
    assert_eq!(host.disk_paths(), Vec::<PathBuf>::new());
}

#[test]
fn prune_apply_deletes_nothing_after_a_signal() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let paths = two_stale_slots(&pool, &host);
    let roots = fixture.cache.join("bazel-root");
    let base = output_base(&roots, "slot-base", &paths[0]);
    host.roots.lock().expect("roots").push(roots);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.slots.len(), 2);
    host.stop_after(0, 15);
    let error =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert!(paths.iter().all(|path| path.exists()));
    assert!(base.exists());
    drop(pool.lock().expect("lock is free again"));
}

#[test]
fn prune_apply_keeps_a_slot_whose_shutdown_was_interrupted() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let paths = two_stale_slots(&pool, &host);
    host.serve(80, &paths[0]);
    host.stubborn(80);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    host.stop_after_shutdowns(1, 15);
    let error =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert_eq!(error.exit(), 143i32);
    assert!(paths.iter().all(|path| path.exists()));
    assert!(pool.records().iter().all(|record| !record.health.broken));
    assert_eq!(pool.records().len(), 2);
    assert!(listed(&fixture.main, &paths[0]).is_some());
}

#[test]
fn release_keeps_the_lease_when_the_shutdown_was_interrupted() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    host.serve(80, &left_value.path);
    host.stubborn(80);
    host.stop_after_shutdowns(1, 15);
    let error = ops::release(&pool, &host, &me, &left_value.path, true).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert!(pool.records().iter().all(|record| record.held));
    assert_eq!(
        dx_test_scratch::git(
            &left_value.path,
            &left_value.path,
            &["branch", "--show-current"]
        )
        .unwrap(),
        "feature/a"
    );
    let listed = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["worktree", "list", "--porcelain"],
    )
    .unwrap();
    assert!(!listed.contains("dx: free"));
}

#[test]
fn add_stops_before_fetching_when_a_signal_came_first() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.stop_after(0, 2);
    let error = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect_err("stopped");
    assert_eq!(error.signal, Some(2i32));
    assert_eq!(pool.records(), Vec::<Record>::new());
}

#[test]
fn plain_list_stops_while_classifying_a_gone_holder() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let _unused238 = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    host.kill(10);
    host.stop_after(0, 15);
    let error = ops::list(&pool, &host, false).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert_eq!(error.exit(), 143i32);
}

#[test]
fn hook_create_exits_with_the_signal_when_stopped() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.stop_after(0, 15);
    let input = serde_json::json!({"name": "agent one", "cwd": fixture.main});
    let error = hook::create(&pool, &host, &who("s1", 10), &input).expect_err("stopped");
    assert_eq!(error.exit(), 143i32);
}

#[test]
fn git_run_until_reports_a_stop_and_otherwise_matches_run() {
    let fixture = Fixture::new();
    let long = Duration::from_secs(60);
    let args = ["rev-parse", "HEAD"];
    let stopped = git::run_until(&fixture.main, &args, long, &|| Some(15i32)).expect_err("stopped");
    assert_eq!(stopped.signal, Some(15i32));
    let read = git::run_until(&fixture.main, &args, long, &|| None).expect("read");
    assert_eq!(read, git::run(&fixture.main, &args).expect("run"));
}

#[test]
fn git_run_with_input_handles_stdin_larger_than_a_pipe_buffer() {
    let fixture = Fixture::new();
    let mut input = Vec::new();
    for index in 0..6000u32 {
        input.extend_from_slice(format!("deps/{index:0>60}\0").as_bytes());
    }
    let (sender, receiver) = mpsc::channel();
    let main = fixture.main;
    let _unused239 = thread::spawn(move || {
        let args = ["check-ignore", "-z", "--stdin"];
        drop(sender.send(git::run_with_input(&main, &args, &input)));
    });
    let result = receiver
        .recv_timeout(Duration::from_secs(60))
        .expect("git did not hang");
    let _output = result.expect("git succeeds");
}

#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn git_run_removes_a_worktree_whose_dir_name_is_not_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    let fixture = Fixture::new();
    let dir = fixture.main.join(OsStr::from_bytes(b"wt-\xff"));
    let add = [
        OsStr::new("worktree"),
        OsStr::new("add"),
        OsStr::new("--detach"),
        OsStr::new("--quiet"),
        dir.as_os_str(),
    ];
    let _unused240 = git::run(&fixture.main, &add).expect("add");
    let remove = [
        OsStr::new("worktree"),
        OsStr::new("remove"),
        OsStr::new("--force"),
        dir.as_os_str(),
    ];
    let _unused241 = git::run(&fixture.main, &remove).expect("remove");
    assert!(!dir.exists());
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

#[test]
fn prune_lists_downloads_unused_for_30_days_and_apply_deletes_them() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    let old = download(&roots, "old", &[("file", STALE)]);
    let recent = download(&roots, "recent", &[("file", host.now() - 29 * DAY)]);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.downloads.len(), 1);
    assert_eq!(plan.downloads[0].cache, downloads_of(&roots));
    assert_eq!(plan.downloads[0].bytes, 10);
    assert_eq!(entry_dirs(&plan), vec![old.clone()]);
    assert_eq!(plan.bytes(), 10);
    assert!(!plan.is_empty());
    let pruned = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert_eq!(entry_dirs(&pruned.plan), vec![old.clone()]);
    assert!(!old.exists());
    assert!(recent.exists(), "a download used within 30 days stays");
    assert!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .is_empty()
    );
}

#[test]
fn prune_download_age_moves_the_download_cutoff() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    let week = download(&roots, "week", &[("file", host.now() - 8 * DAY)]);
    let fresh = download(&roots, "fresh", &[("file", host.now() - 2 * DAY)]);
    let stale = download(&roots, "stale", &[("file", STALE)]);
    let default = ops::prune(&pool, &host, false, false, None).expect("default");
    assert_eq!(entry_dirs(&default.plan), vec![stale.clone()]);
    let dry = ops::prune(&pool, &host, false, false, Some(7)).expect("dry");
    let mut listed = entry_dirs(&dry.plan);
    listed.sort();
    let mut want = vec![week.clone(), stale.clone()];
    want.sort();
    assert_eq!(listed, want);
    assert!(week.exists() && stale.exists(), "a dry run deletes nothing");
    let applied = ops::prune(&pool, &host, true, false, Some(7)).expect("apply");
    assert_eq!(applied.plan.downloads[0].bytes, 20);
    assert!(!week.exists() && !stale.exists());
    assert!(fresh.exists(), "a download used within 7 days stays");
}

#[test]
fn prune_apply_keeps_download_touched_after_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    let old = download(&roots, "old", &[("file", STALE)]);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(entry_dirs(&plan), vec![old.clone()]);
    set_time(&old.join("file"), host.now());
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert_eq!(applied.used_downloads, vec![old.clone()]);
    assert!(old.join("file").exists());
}

#[test]
fn download_with_a_fresh_tmp_file_is_not_stale() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    let now = host.now();
    let writing = download(&roots, "writing", &[("file", STALE), ("tmp-1", now)]);
    let reading = download(&roots, "reading", &[("file", STALE), ("id-x", now)]);
    fs::create_dir_all(downloads_of(&roots).join("sha256").join("empty")).expect("empty");
    assert!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .is_empty()
    );
    let _unused242 = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert!(writing.join("file").exists());
    assert!(reading.join("file").exists());
    assert!(downloads_of(&roots).join("sha256").join("empty").exists());
}

#[test]
fn reclaim_drops_stale_downloads_before_free_slot_bases() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused243 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    let oldest = download(&roots, "zzz", &[("file", STALE)]);
    let older = download(&roots, "aaa", &[("file", STALE + DAY)]);
    let recent = download(&roots, "new", &[("file", host.now())]);
    host.script_space(&[LOW, LOW, OK]);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("low");
    assert!(reclaimed.removed);
    assert!(
        !oldest.exists(),
        "the least recently used download goes first"
    );
    assert!(older.exists(), "reclaim stops once disk recovers");
    assert!(recent.exists());
    assert!(base.exists(), "the free slot keeps its output base");
    assert!(
        reclaimed
            .warning
            .message
            .contains("removed 1 repository cache download(s)"),
        "{}",
        reclaimed.warning.message
    );
}

#[test]
fn prune_never_touches_repo_contents_cache() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    let contents = roots
        .join("cache")
        .join("repos")
        .join("v1")
        .join("contents")
        .join("abc");
    fs::create_dir_all(&contents).expect("contents");
    fs::write(contents.join("file"), "x").expect("file");
    set_time(&contents.join("file"), STALE);
    let old = download(&roots, "old", &[("file", STALE)]);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(entry_dirs(&plan), vec![old.clone()]);
    host.script_space(&[LOW]);
    let _unused244 = ops::reclaim_if_low(&pool, &host, None).expect("reclaim");
    assert!(!old.exists());
    assert!(contents.join("file").exists());
    host.script_space(&[OK]);
    let _unused245 = download(&roots, "again", &[("file", STALE)]);
    let _unused246 = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert!(!downloads_of(&roots).join("sha256").join("again").exists());
    assert!(contents.join("file").exists());
}

#[test]
fn prune_apply_deletes_no_downloads_after_a_signal() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    let old = download(&roots, "old", &[("file", STALE)]);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(entry_dirs(&plan), vec![old.clone()]);
    host.stop_after(0, 15);
    let error =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    let plan_error = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect_err("stopped");
    assert_eq!(plan_error.signal, Some(15i32));
    assert!(old.exists());
}

#[test]
fn a_hostile_global_git_config_does_not_break_add_or_release() {
    let fixture = Fixture::new();
    let hooks = fixture.cache.parent().expect("root").join("hooks");
    fs::create_dir_all(&hooks).expect("hooks");
    let config = hooks.join("gitconfig");
    fs::write(
        &config,
        format!(
            "[core]\n\thooksPath = {}\n[commit]\n\tgpgsign = true\n",
            hooks.display()
        ),
    )
    .expect("config");
    let mut command = capture::git(&fixture.main);
    let _unused247 = command.args(["config", "--get", "commit.gpgsign"]);
    let _unused248 = command.env("GIT_CONFIG_GLOBAL", &config);
    let _unused249 = dx_test_scratch::isolate_git(&mut command, &fixture.main);
    let output = capture::run_captured(&mut command, capture::DEFAULT_TIMEOUT).expect("git");
    assert!(output.stdout.is_empty(), "isolation overrides the config");
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/h")).expect("add");
    let _unused250 = ops::release(&pool, &host, &me, &added.path, false).expect("release");
}

#[cfg(unix)]
#[test]
fn prune_apply_removes_a_free_base_with_read_only_entries() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let base = fixture.cache.join("bazel-root").join("ro-base");
    host.roots
        .lock()
        .expect("roots")
        .push(base.parent().expect("root").to_path_buf());
    let dir = base.join("ro");
    fs::create_dir_all(&dir).expect("dir");
    fs::write(dir.join("f"), "x").expect("file");
    fs::set_permissions(dir.join("f"), Permissions::from_mode(0o444)).expect("f");
    fs::set_permissions(&dir, Permissions::from_mode(0o555)).expect("d");
    let _unused251 = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    assert!(dx_process::remove_tree(&base));
    assert!(!base.exists());
}

#[test]
fn missing_output_root_is_not_read_as_a_low_ancestor_disk() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    host.roots
        .lock()
        .expect("roots")
        .push(fixture.cache.join("no-such-root"));
    host.script_space(&[OK, DiskSpace::new(GIB, 50 * GIB)]);
    assert_eq!(ops::low_disk(&host, &fixture.cache), None);
}

#[test]
fn without_a_process_list_stop_server_still_shuts_down_and_reports_failure() {
    let host = FakeHost::new();
    host.ps_missing.store(true, Ordering::SeqCst);
    let path = PathBuf::from("/work/slot");
    assert!(!ops::stop_server(&host, &path));
    assert_eq!(host.shutdown_paths(), vec![path.clone()]);
    host.shutdown_fails.store(true, Ordering::SeqCst);
    assert!(ops::stop_server(&host, &path));
}

#[test]
fn an_add_writes_no_git_config_or_git_hook_into_the_main_checkout() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let config = fs::read(fixture.main.join(".git/config")).expect("config");
    let _unused252 = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(
        fs::read(fixture.main.join(".git/config")).expect("config"),
        config
    );
    assert!(
        !fixture
            .main
            .join(".git/hooks/reference-transaction")
            .exists()
    );
}

#[test]
fn an_add_removes_only_the_git_hook_dx_wrote() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let hook = fixture.main.join(".git/hooks/reference-transaction");
    fs::create_dir_all(hook.parent().expect("hooks dir")).expect("hooks dir");
    let theirs = "#!/bin/sh\n# a user's hook\nexit 0\n";
    fs::write(&hook, theirs).expect("hook");
    let _unused253 = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(fs::read_to_string(&hook).expect("hook"), theirs);
    fs::write(
        &hook,
        "#!/bin/sh\n# Written by dx worktree add, which rewrites it.\nexit 0\n",
    )
    .expect("hook");
    let added = ops::add(&pool, &host, &who("s2", 10), &create("feature/b")).expect("add");
    assert!(!hook.exists());
    assert!(added.warnings.is_empty(), "{:?}", added.warnings);
}

#[test]
fn bazel_clean_is_refused_only_in_a_slot() {
    let fixture = Fixture::new();
    let _unused254 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["config", "dx.primary", "protected"],
    )
    .expect("config");
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let words = |line: &str| {
        line.split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    for args in ["build //:all", "--output_base=/x build //...", "shutdown"] {
        assert_eq!(
            super::bazel::refusal(&added.path, &words(args)),
            None,
            "{args}"
        );
        assert_eq!(
            super::bazel::refusal(&fixture.main, &words(args)),
            None,
            "{args}"
        );
    }
    for args in [
        "clean",
        "--output_base=/x clean --async",
        "--output_base /x clean",
        "--host_jvm_args -Xmx1g clean",
    ] {
        assert_eq!(
            super::bazel::refusal(&added.path, &words(args)),
            Some(super::bazel::SLOT_CLEAN),
            "{args}"
        );
        assert_eq!(
            super::bazel::refusal(&fixture.main, &words(args)),
            None,
            "{args}"
        );
    }
}

#[test]
fn the_guard_tips_but_never_blocks_in_the_main_checkout() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let input = |cwd: &Path, command: &str| {
        serde_json::json!({
            "cwd": cwd, "session_id": "s1",
            "tool_input": {"command": command},
        })
    };
    let specific =
        |request: &serde_json::Value| match hook::guard(request, &who("s1", 10), &|_| None) {
            Guard::Rewrite(output) => output.get("hookSpecificOutput").cloned(),
            Guard::Allow => None,
            Guard::Block(line) => Some(serde_json::json!({ "blocked": line })),
        };
    let tip = Some(serde_json::json!({
        "hookEventName": "PreToolUse",
        "additionalContext": hook::MAIN_CHECKOUT_TIP,
    }));
    for command in [
        "git commit -m x",
        "git checkout x",
        "bazel build //x",
        "tools/dx test --affected",
    ] {
        assert_eq!(specific(&input(&fixture.main, command)), tip, "{command}");
        assert_eq!(specific(&input(&added.path, command)), None, "{command}");
    }
    for command in ["git status", "ls", "tools/dx worktree list"] {
        assert_eq!(specific(&input(&fixture.main, command)), None, "{command}");
    }
    let mut cursor = input(&fixture.main, "tools/dx test --affected");
    cursor["cursor_version"] = serde_json::json!("1");
    let merged = specific(&cursor).expect("rewrite");
    assert_eq!(
        merged.get("additionalContext"),
        Some(&serde_json::json!(hook::MAIN_CHECKOUT_TIP))
    );
    assert!(
        merged
            .pointer("/updatedInput/command")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|command| command.ends_with("\ntools/dx test --affected")),
        "{merged}"
    );
    let edit = serde_json::json!({
        "cwd": fixture.main,
        "tool_name": "Edit",
        "tool_input": {"file_path": "a.txt"},
    });
    assert_eq!(hook::guard(&edit, &who("s1", 1), &|_| None), Guard::Allow);
}

pub(crate) fn install_base(root: &Path, name: &str) -> PathBuf {
    let dir = root.join("install").join(name);
    fs::create_dir_all(dir.join("embedded_tools")).expect("install base");
    let mut open = File::options();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let _unused = open
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    #[cfg(not(windows))]
    let _unused = open.read(true);
    let file = open.open(&dir).expect("open");
    file.set_modified(
        time::SystemTime::now()
            .checked_sub(Duration::from_hours(2))
            .expect("in range"),
    )
    .expect("age");
    dir
}

#[test]
fn release_removes_the_output_base_of_its_slot_and_keeps_other_slots() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let base_a = output_base(&roots, "aaa", &first.path);
    let base_b = output_base(&roots, "bbb", &second.path);
    let _released = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    assert!(!base_a.exists(), "the released slot's output base goes");
    assert!(base_b.exists(), "a held slot's output base stays");
}

#[test]
fn release_keeps_the_output_base_whose_server_will_not_stop() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.live(10);
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let base = output_base(&roots, "aaa", &slot.path);
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: Some(slot.path.clone()),
        output_base: Some(base.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    host.stubborn(42);
    let _released = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
    assert!(base.exists(), "a running server owns the base");
}

#[test]
fn prune_removes_an_orphaned_output_base_and_keeps_one_a_server_runs() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let orphan = output_base(&roots, "orphan", &fixture.cache.join("gone-a"));
    let live = output_base(&roots, "live", &fixture.cache.join("gone-b"));
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 0,
        workspace: None,
        output_base: Some(live.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(!orphan.exists());
    assert!(live.exists());
}

#[test]
fn prune_drops_source_builds_of_gone_checkouts_and_lists_live_ones_with_bases() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let sources = fixture.cache.parent().expect("root").join("source");
    let build = |key: &str, checkout: &Path| {
        let dir = sources.join(key);
        fs::create_dir_all(dir.join("src")).expect("src");
        fs::write(dir.join("checkout"), checkout.to_string_lossy().as_bytes()).expect("checkout");
        let base = output_base(&roots, key, &dir.join("src"));
        (dir, base)
    };
    let (live, live_base) = build("live", &fixture.main);
    let gone_checkout = fixture.cache.join("gone");
    let (stale, stale_base) = build("stale", &gone_checkout);
    let (running, running_base) = build("running", &gone_checkout);
    let lock = File::create(running.join("lock")).expect("lock");
    lock.lock().expect("hold lock");

    let low = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    let listed: Vec<(&Path, ops::BaseOwner)> = low
        .bases
        .iter()
        .map(|base| (base.dir.as_path(), base.owner))
        .collect();
    assert_eq!(
        listed,
        [
            (stale_base.as_path(), ops::BaseOwner::Source),
            (stale.as_path(), ops::BaseOwner::Source),
        ]
    );
    let on_demand = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert!(on_demand.bases.iter().any(|base| base.dir == live_base));

    let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(!stale.exists() && !stale_base.exists());
    assert!(live.exists() && live_base.exists());
    assert!(running.exists() && running_base.exists());
}

#[test]
fn prune_removes_install_bases_no_server_uses() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let stale = install_base(&roots, "stale");
    let used = install_base(&roots, "used");
    let fresh = roots.join("install/fresh");
    fs::create_dir_all(&fresh).expect("fresh");
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 0,
        workspace: None,
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: Some(used.clone()),
    });
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.bases.len(), 1, "{:?}", plan.bases);
    assert_eq!(plan.bases[0].owner, ops::BaseOwner::Install);
    let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(!stale.exists());
    assert!(used.exists());
    assert!(
        fresh.exists(),
        "an install base touched within the hour stays"
    );
}

#[test]
fn prune_keeps_every_install_base_when_a_server_does_not_name_its_own() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let stale = install_base(&roots, "stale");
    host.serve(7, &fixture.cache.join("somewhere"));
    let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(stale.exists());
}

#[test]
fn release_stops_the_server_and_removes_the_output_base_of_its_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.live(10);
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let base = output_base(&roots, "aaa", &slot.path);
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: Some(slot.path.clone()),
        output_base: Some(base.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let _released = ops::release(&pool, &host, &me, &slot.path, false).expect("release");
    assert_eq!(host.shutdown_paths(), [slot.path]);
    assert!(host.servers().is_empty(), "the slot's server is stopped");
    assert!(!base.exists(), "the slot's output base is removed");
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

#[test]
fn prune_releases_a_clean_slot_whose_holder_is_gone_and_keeps_a_live_one() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (gone, gone_base) = held_slot_with_base(&fixture, &host, &pool, "feature/gone", "s1", 10);
    let (live, live_base) = held_slot_with_base(&fixture, &host, &pool, "feature/live", "s2", 20);
    let (dirty, dirty_base) =
        held_slot_with_base(&fixture, &host, &pool, "feature/dirty", "s3", 30);
    fs::write(dirty.join("wip.txt"), "x").expect("wip");
    host.serve(42, &gone);
    host.kill(10);
    host.kill(30);
    host.advance(ops::RELEASE_IDLE_SECS);
    host.build_in(&live_base);
    host.script_server(42, Some(true), Some(0), 0);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    let released: Vec<&PathBuf> = pruned.plan.releases.iter().map(|slot| &slot.path).collect();
    assert_eq!(released, vec![&gone]);
    assert!(
        pool.record(pool.slot_of(&gone).expect("slot"))
            .is_some_and(|record| !record.held)
    );
    assert!(
        host.servers().is_empty(),
        "the released slot's server is stopped"
    );
    assert!(
        !gone_base.exists(),
        "the released slot's output base is removed"
    );
    for (path, base) in [(&live, &live_base), (&dirty, &dirty_base)] {
        assert!(
            pool.record(pool.slot_of(path).expect("slot"))
                .is_some_and(|record| record.held)
        );
        assert!(base.exists());
    }
}

#[test]
fn prune_releases_an_idle_slot_and_keeps_one_whose_server_ran_recently() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (idle, idle_base) = held_slot_with_base(&fixture, &host, &pool, "feature/idle", "s1", 10);
    let (busy, busy_base) = held_slot_with_base(&fixture, &host, &pool, "feature/busy", "s2", 20);
    host.serve(21, &busy);
    host.kill(10);
    host.kill(20);
    host.advance(9 * 60 * 60);
    host.script_server(21, Some(false), Some(host.now() - 60), 0);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), vec![idle]);
    assert!(!idle_base.exists());
    assert!(
        busy_base.exists(),
        "a slot whose server ran a minute ago stays"
    );
    assert!(slot_held(&pool, &busy));
}

#[test]
fn prune_keeps_an_idle_slot_while_its_holder_runs() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/ci", "s1", 10);
    host.advance(9 * 60 * 60);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
    assert!(base.exists());
    host.kill(10);
    let later = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&later), vec![path]);
    assert!(!base.exists());
}

#[test]
fn prune_releases_a_live_holders_slot_unused_for_25_hours_with_no_process_in_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let held = run_dx_at(&pool, &host, &path);
    finish_dx_at(&host, held);
    host.advance(25 * 60 * 60);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), vec![path.clone()]);
    assert_eq!(pruned.plan.releases[0].idle_hours, 24);
    assert!(!slot_held(&pool, &path));
    assert!(!base.exists());
}

#[test]
fn prune_keeps_a_live_holders_slot_unused_for_23_hours() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let held = run_dx_at(&pool, &host, &path);
    finish_dx_at(&host, held);
    host.advance(23 * 60 * 60);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
    assert!(base.exists());
}

#[test]
fn prune_keeps_a_live_holders_old_slot_while_a_process_is_in_it_or_the_scan_cannot_tell() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.advance(25 * 60 * 60);
    host.blind.store(true, Ordering::SeqCst);
    let blind = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&blind), Vec::<PathBuf>::new());
    host.blind.store(false, Ordering::SeqCst);
    host.occupy(&path.join("sub"));
    let occupied = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&occupied), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
}

#[test]
fn prune_dry_run_lists_the_releases_without_applying_them() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (gone, base) = held_slot_with_base(&fixture, &host, &pool, "feature/gone", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let pruned = ops::prune(&pool, &host, false, false, None).expect("plan");
    assert_eq!(pruned.plan.releases.len(), 1);
    assert_eq!(pruned.plan.releases[0].path, gone);
    assert_eq!(pruned.plan.releases[0].idle_hours, 8);
    assert!(base.exists());
    assert!(
        pool.record(pool.slot_of(&gone).expect("slot"))
            .is_some_and(|record| record.held)
    );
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

#[test]
fn prune_keeps_a_slot_built_recently_after_its_server_exited() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    host.build_in(&base);
    host.advance(ops::STOP_GRACE_SECS);
    assert_eq!(host.servers().len(), 0);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
    assert!(base.exists());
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
    hold_busy_at(&base, &record, Duration::from_secs(5), command_clock).expect("busy gate")
}

pub(crate) fn finish_dx_at(host: &FakeHost, held: BusyHold) {
    COMMAND_CLOCK.with(|clock| clock.set(host.now()));
    drop(held);
}

#[test]
fn a_dx_command_in_a_slot_counts_as_activity_for_prune() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS * 2);
    let held = run_dx_at(&pool, &host, &path);
    finish_dx_at(&host, held);
    host.advance(ops::RELEASE_IDLE_SECS - 1);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
    host.advance(1);
    let later = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&later), vec![path]);
}

#[test]
fn a_long_dx_command_counts_as_activity_until_it_ends() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    let held = run_dx_at(&pool, &host, &path);
    host.advance(ops::RELEASE_IDLE_SECS * 2);
    finish_dx_at(&host, held);
    host.advance(60);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
}

#[test]
fn a_dx_command_in_a_released_slot_refuses() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let slot = pool.slot_of(&path).expect("slot");
    let seen = pool.record(slot).expect("record");
    let base = path.parent().expect("pool base").to_path_buf();
    let released = format!(
        "slot {slot} at {} was released; run dx worktree add <branch> to lease a slot",
        base.join(slot.to_string()).display()
    );
    let mut freed = seen.clone();
    freed.free();
    pool.write(&freed).expect("free");
    let waited = hold_busy_at(&base, &seen, Duration::from_secs(5), command_clock)
        .expect_err("released meanwhile");
    assert_eq!(waited.message(), released);
    pool.write(&seen).expect("lease again");
    let _unused = ops::release(&pool, &host, &who("s1", 10), &path, true).expect("release");
    host.advance(ops::RELEASE_LIVE_IDLE_SECS + 1);
    let free = pool.record(slot).expect("record");
    let stale = hold_busy_at(&base, &free, Duration::from_secs(5), command_clock)
        .expect_err("a released slot");
    assert_eq!(stale.message(), released);
}

#[test]
fn add_skips_a_free_slot_with_a_process_in_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused = ops::release(&pool, &host, &me, &first.path, false).expect("release");
    host.occupy(&first.path.join("src"));
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("second");
    assert_eq!(second.slot, 2);
    assert!(!slot_held(&pool, &first.path));
    host.vacate();
    let third = ops::add(&pool, &host, &me, &create("feature/c")).expect("third");
    assert_eq!(third.slot, first.slot);
}

pub(crate) fn probe_gate(host: &FakeHost, pool: &Pool, slot: u32) {
    *host.busy_probe.lock().expect("probe") = Some(pool.busy_path(slot));
}

pub(crate) fn probed(host: &FakeHost) -> Vec<bool> {
    host.probed.lock().expect("probed").clone()
}

#[test]
fn prune_holds_the_slot_gate_while_it_deletes_a_free_slot_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
    let base = output_base(&roots, "a", &added.path);
    host.serve(42, &added.path);
    probe_gate(&host, &pool, added.slot);
    let applied = ops::prune(&pool, &host, true, true, None).expect("apply");
    assert_eq!(applied.skipped_bases, Vec::<PruneKeptBase>::new());
    assert!(!base.exists());
    assert_eq!(probed(&host), vec![true, true]);
}

#[test]
fn prune_holds_the_slot_gate_while_it_deletes_a_free_slot_cache() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, _held, path) = cache_fixture(&fixture, &host, &pool);
    probe_gate(&host, &pool, pool.slot_of(&path).expect("slot"));
    let applied = ops::prune(&pool, &host, true, true, None).expect("apply");
    assert_eq!(applied.skipped_caches, Vec::<PruneSkippedCache>::new());
    assert!(!cache.exists());
    assert_eq!(probed(&host), vec![true]);
}

#[test]
fn low_disk_reclaim_holds_the_slot_gate_while_it_deletes_a_free_slot_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
    let base = output_base(&roots, "a", &added.path);
    host.serve(83, &added.path);
    host.script_space(&[LOW]);
    probe_gate(&host, &pool, added.slot);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("low disk");
    assert!(reclaimed.removed, "{}", reclaimed.warning.message);
    assert!(!base.exists());
    assert_eq!(probed(&host), vec![true, true]);
}

#[test]
fn prune_apply_skips_a_slot_a_dx_command_entered_after_the_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(released_paths_of(&plan), vec![path.clone()]);
    let held = run_dx_at(&pool, &host, &path);
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    finish_dx_at(&host, held);
    let skipped: Vec<(PathBuf, &str)> = applied
        .skipped_slots
        .iter()
        .map(|slot| (slot.path.clone(), slot.reason))
        .collect();
    assert_eq!(skipped, vec![(path.clone(), "busy")]);
    assert!(slot_held(&pool, &path));
    assert!(base.exists());
}

#[test]
fn prune_keeps_a_recently_active_slot_whose_short_lived_holder_exited() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::STOP_GRACE_SECS + 1);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
    assert!(base.exists());
    host.advance(ops::RELEASE_IDLE_SECS);
    let later = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(!slot_held(&pool, &path));
    assert_eq!(released_paths(&later), vec![path]);
}

#[test]
fn prune_keeps_an_idle_slot_with_a_process_inside() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    host.occupy(&path.join("sub"));
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
    host.vacate();
    let later = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&later), vec![path]);
}

#[test]
fn prune_keeps_idle_slots_when_the_host_cannot_see_processes() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    host.blind.store(true, Ordering::SeqCst);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
}

#[test]
fn prune_keeps_an_idle_slot_with_unpushed_commits() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    fs::write(path.join("b.txt"), "new\n").expect("write");
    let _unused1 = dx_test_scratch::git(&path, &path, &["add", "."]).unwrap();
    let _unused2 =
        dx_test_scratch::git(&path, &path, &["commit", "--quiet", "-m", "local"]).unwrap();
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
}

#[test]
fn prune_apply_rechecks_a_slot_that_changed_after_the_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (built, built_base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let (dirty, _dirty_base) = held_slot_with_base(&fixture, &host, &pool, "feature/b", "s2", 20);
    let (entered, _entered_base) =
        held_slot_with_base(&fixture, &host, &pool, "feature/c", "s3", 30);
    let (idle, idle_base) = held_slot_with_base(&fixture, &host, &pool, "feature/d", "s4", 40);
    for pid in [10, 20, 30, 40] {
        host.kill(pid);
    }
    host.advance(ops::RELEASE_IDLE_SECS);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    let mut planned: Vec<PathBuf> = plan.releases.iter().map(|slot| slot.path.clone()).collect();
    planned.sort();
    let mut all = vec![built.clone(), dirty.clone(), entered.clone(), idle.clone()];
    all.sort();
    assert_eq!(planned, all);
    host.build_in(&built_base);
    fs::write(dirty.join("wip.txt"), "x").expect("wip");
    host.occupy(&entered);
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    let mut skipped: Vec<(PathBuf, &str)> = applied
        .skipped_slots
        .iter()
        .map(|slot| (slot.path.clone(), slot.reason))
        .collect();
    skipped.sort();
    let mut expected = vec![
        (built.clone(), "in use"),
        (dirty.clone(), "in use"),
        (entered.clone(), "in use"),
    ];
    expected.sort();
    assert_eq!(skipped, expected);
    for path in [&built, &dirty, &entered] {
        assert!(slot_held(&pool, path), "{}", path.display());
    }
    assert!(built_base.exists());
    assert!(!slot_held(&pool, &idle));
    assert!(!idle_base.exists());
}

#[test]
fn prune_apply_skips_a_slot_leased_again_after_the_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(plan.releases.len(), 1);
    let mut record = plan.releases[0].record.clone();
    record.session = Some("s9".to_owned());
    pool.write(&record).expect("write");
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert_eq!(applied.skipped_slots.len(), 1);
    assert_eq!(applied.skipped_slots[0].reason, "leased again");
    assert!(slot_held(&pool, &path));
    assert!(base.exists());
}

#[test]
fn a_release_counts_only_the_output_bases_it_deletes() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(plan.releases.len(), 1);
    assert_eq!(plan.releases[0].bytes, 4096);
    assert!(host.disk_paths().contains(&base));
    assert!(!host.disk_paths().contains(&path));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_process_holding_a_file_open_in_a_slot_is_found() {
    use process::{Command, Stdio};
    let slot = tempfile::tempdir().expect("slot");
    let elsewhere = tempfile::tempdir().expect("elsewhere");
    #[cfg(target_os = "linux")]
    let scan = || scan_own_namespace(process::id());
    #[cfg(target_os = "macos")]
    let scan = || super::host::SYSTEM.processes();
    assert_ne!(scan().inside(slot.path()), Some(true));
    let log = File::create(slot.path().join("out.log")).expect("log");
    let mut child = Command::new("sleep")
        .arg("60")
        .current_dir(elsewhere.path())
        .stdin(Stdio::null())
        .stdout(log)
        .spawn()
        .expect("spawn");
    let found = scan().inside(slot.path());
    child.kill().expect("kill");
    let _unused = child.wait().expect("wait");
    assert_eq!(found, Some(true));
    assert_ne!(scan().inside(slot.path()), Some(true));
}

#[cfg(target_os = "linux")]
pub(crate) fn scan_own_namespace(caller: u32) -> Processes {
    let proc_root = Path::new("/proc");
    fs::read_link(proc_root.join("self").join("ns").join("pid")).map_or_else(
        |_| Processes::unknown(),
        |namespace| super::host::linux_scan(proc_root, caller, namespace.as_os_str()),
    )
}

#[cfg(target_os = "linux")]
#[test]
fn add_reuses_the_released_slot_its_callers_shell_sits_in_and_never_grows_past_the_limit() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _second = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    host.max_slots.store(2, Ordering::SeqCst);
    let shell = ShellIn::start(&first.path);
    *host.scan_as.lock().expect("scan as") = Some(shell.caller);
    let mut neighbour = process::Command::new("sleep")
        .arg("600")
        .current_dir(&first.path)
        .spawn()
        .expect("neighbour");
    let full = ops::add(&pool, &host, &me, &create("feature/c")).expect_err("full");
    neighbour.kill().expect("kill");
    let _waited = neighbour.wait().expect("wait");
    assert_eq!(full.code, "pool_full");
    assert_eq!(pool.records().len(), 2);
    assert!(!pool.slot_path(3).exists());
    let again = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    assert_eq!(again.slot, first.slot);
    assert_eq!(pool.records().len(), 2);
}

#[cfg(target_os = "linux")]
#[test]
fn prune_and_surplus_deletion_count_the_callers_shell_as_live() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (idle, _) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let (other, _) = held_slot_with_base(&fixture, &host, &pool, "feature/b", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let shell = ShellIn::start(&idle);
    *host.scan_as.lock().expect("scan as") = Some(shell.caller);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(!released_paths(&pruned).contains(&idle));
    assert!(slot_held(&pool, &idle));
    host.live(10);
    let me = who("s1", 10);
    for path in [&idle, &other] {
        let _unused = ops::release(&pool, &host, &me, path, true).expect("release");
    }
    host.max_slots.store(1, Ordering::SeqCst);
    let again = ops::add(&pool, &host, &me, &existing("feature/b")).expect("b");
    assert_eq!(again.path, other);
    assert!(
        idle.exists(),
        "the slot the caller's shell sits in is not deleted"
    );
    assert!(pool.record(pool.slot_of(&idle).expect("slot")).is_some());
}

pub(crate) fn block(host: &FakeHost, path: &Path, blocker: Blocker) {
    match blocker {
        Blocker::Occupied => host.occupy(&path.join("src")),
        Blocker::Doubtful => host.doubtful.store(true, Ordering::SeqCst),
        Blocker::Blind => host.blind.store(true, Ordering::SeqCst),
        Blocker::Dirty => fs::write(path.join("wip.txt"), "x").expect("wip"),
        Blocker::Ignored => {
            let common = dx_test_scratch::git(
                path,
                path,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )
            .unwrap();
            let info = PathBuf::from(common.trim()).join("info");
            fs::create_dir_all(&info).expect("info");
            fs::write(info.join("exclude"), "scratch.log\n").expect("exclude");
            fs::write(path.join("scratch.log"), "x").expect("ignored");
        }
        Blocker::NoGit => fs::remove_file(path.join(".git")).expect("no .git"),
        Blocker::Operation => {
            let admin =
                dx_test_scratch::git(path, path, &["rev-parse", "--absolute-git-dir"]).unwrap();
            fs::create_dir_all(PathBuf::from(admin.trim()).join("rebase-merge")).expect("rebase");
        }
        Blocker::Unpushed => {
            let _unused =
                dx_test_scratch::git(path, path, &["checkout", "--quiet", "--detach"]).unwrap();
            fs::write(path.join("local.txt"), "x").expect("local");
            let _unused1 = dx_test_scratch::git(path, path, &["add", "local.txt"]).unwrap();
            let _unused2 =
                dx_test_scratch::git(path, path, &["commit", "--quiet", "-m", "local only"])
                    .unwrap();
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

#[test]
fn every_slot_deletion_keeps_a_slot_in_use_or_dirty() {
    let cases = [
        (Blocker::Occupied, "in use"),
        (Blocker::Doubtful, "in use"),
        (Blocker::Blind, "in use"),
        (Blocker::Dirty, "dirty"),
        (Blocker::Ignored, "ignored files"),
        (Blocker::NoGit, "no checkout"),
        (Blocker::Operation, "operation in progress"),
        (Blocker::Unpushed, "unpushed"),
    ];
    for (blocker, reason) in cases {
        for via_add in [false, true] {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let host = FakeHost::new();
            let (first, kept) = stale_pair(&pool, &host);
            let slot = pool.slot_of(&kept).expect("slot");
            block(&host, &kept, blocker);
            if via_add {
                let again =
                    ops::add(&pool, &host, &who("s1", 10), &existing("feature/a")).expect("a");
                assert_eq!(again.path, first, "{blocker:?}");
            } else {
                let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
                let skipped: Vec<(u32, &str)> = pruned
                    .skipped_slots
                    .iter()
                    .filter(|skipped| skipped.slot == slot)
                    .map(|skipped| (skipped.slot, skipped.reason))
                    .collect();
                assert_eq!(skipped, vec![(slot, reason)], "{blocker:?}");
            }
            assert!(kept.exists(), "{blocker:?} via add {via_add}");
            assert!(pool.record(slot).is_some(), "{blocker:?} via add {via_add}");
        }
    }
}

#[test]
fn a_broken_slot_in_use_is_not_deleted() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path, _base) = idle_slot_with_base(&fixture, &host, &pool);
    host.stick(&path);
    let _unused = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(pool.record(slot.slot).expect("record").health.broken);
    host.unstick();
    host.occupy(&path.join("src"));
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune again");
    assert_eq!(pruned.skipped_slots.len(), 1);
    assert_eq!(pruned.skipped_slots[0].reason, "in use");
    assert!(pool.record(slot.slot).expect("record").health.broken);
    host.vacate();
    let _unused2 = ops::prune(&pool, &host, true, false, None).expect("prune once free");
    assert!(pool.record(slot.slot).is_none());
}

#[test]
fn a_slot_that_failed_to_delete_counts_against_the_limit_until_it_is_gone() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path, _base) = idle_slot_with_base(&fixture, &host, &pool);
    host.stick(&path);
    let _unused = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(pool.record(slot.slot).expect("record").health.broken);
    host.max_slots.store(2, Ordering::SeqCst);
    host.live(11);
    let me = who("s2", 11);
    let _held = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let full = ops::add(&pool, &host, &me, &create("feature/c")).expect_err("full");
    assert_eq!(full.code, "pool_full");
    assert_eq!(pool.records().len(), 2);
    host.unstick();
    let _added = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    assert_eq!(pool.records().len(), 2);
    assert!(
        pool.record(slot.slot)
            .is_none_or(|record| !record.health.broken)
    );
}

#[test]
fn every_external_teardown_keeps_a_worktree_with_work_in_it() {
    let cases = [
        (Blocker::Dirty, "dirty", "dirty_slot"),
        (Blocker::Ignored, "ignored files", "ignored_files"),
        (Blocker::NoGit, "no checkout", "not_a_checkout"),
        (
            Blocker::Operation,
            "operation in progress",
            "operation_in_progress",
        ),
        (Blocker::Unpushed, "unpushed", "unpushed_commits"),
    ];
    for (blocker, reason, code) in cases {
        for via_release in [false, true] {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let host = FakeHost::new();
            outlive_grace(&host);
            let hand = upstream_deleted_checkout(&fixture);
            let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
            assert_eq!(plan.externals.len(), 1, "{blocker:?}");
            block(&host, &hand, blocker);
            if via_release {
                let refused =
                    ops::release(&pool, &host, &who("s1", 10), &hand, false).expect_err("kept");
                assert_eq!(refused.code, code, "{blocker:?}");
            } else {
                let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
                    .expect("apply")
                    .kept;
                let reasons: Vec<(&Path, &str)> = kept
                    .iter()
                    .map(|item| (item.path.as_path(), item.reason))
                    .collect();
                assert_eq!(reasons, vec![(hand.as_path(), reason)], "{blocker:?}");
            }
            assert!(
                hand.join("t.txt").exists(),
                "{blocker:?} via release {via_release}"
            );
        }
    }
}

#[test]
fn prune_keeps_an_external_worktree_on_a_branch_touched_within_the_grace_period() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let admin = PathBuf::from(
        dx_test_scratch::git(&hand, &hand, &["rev-parse", "--absolute-git-dir"])
            .unwrap()
            .trim(),
    );
    let removable = |seen: &FakeHost| {
        ops::prune_plan(&pool, seen, ops::Trigger::LowDisk)
            .expect("plan")
            .externals
            .len()
    };
    assert_eq!(removable(&host), 1);
    for touched in [
        hand.join("t.txt"),
        admin.join("index"),
        admin.join("logs/HEAD"),
    ] {
        let before = fs::metadata(&touched)
            .expect("meta")
            .modified()
            .expect("mtime");
        set_time(&touched, host.now() - 60);
        let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
        assert_eq!(
            kept_reason(&plan, &hand),
            Some("recent"),
            "{}",
            touched.display()
        );
        File::options()
            .write(true)
            .open(&touched)
            .expect("open")
            .set_modified(before)
            .expect("restore");
        assert_eq!(removable(&host), 1, "{}", touched.display());
    }
}

#[test]
fn prune_keeps_an_external_worktree_that_turns_dirty_while_its_server_stops() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1);
    host.ps_missing.store(true, Ordering::SeqCst);
    let wip = hand.join("wip.txt");
    *host.on_shutdown.lock().expect("hook") = Some(Box::new(move || {
        fs::write(wip, "x").expect("wip");
    }));
    let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
        .expect("apply")
        .kept;
    let reasons: Vec<&str> = kept.iter().map(|item| item.reason).collect();
    assert_eq!(reasons, vec!["dirty"]);
    assert!(hand.join("wip.txt").exists());
}

#[test]
fn every_external_teardown_keeps_a_worktree_in_use_or_in_doubt() {
    for blocker in [Blocker::Occupied, Blocker::Doubtful, Blocker::Blind] {
        for via_release in [false, true] {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let host = FakeHost::new();
            outlive_grace(&host);
            let hand = upstream_deleted_checkout(&fixture);
            let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
            assert_eq!(plan.externals.len(), 1, "{blocker:?}");
            block(&host, &hand, blocker);
            if via_release {
                let refused =
                    ops::release(&pool, &host, &who("s1", 10), &hand, true).expect_err("in use");
                assert_eq!(refused.code, "busy", "{blocker:?}");
            } else {
                let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
                    .expect("apply")
                    .kept;
                let reasons: Vec<(&Path, &str)> = kept
                    .iter()
                    .map(|item| (item.path.as_path(), item.reason))
                    .collect();
                assert_eq!(reasons, vec![(hand.as_path(), "in use")], "{blocker:?}");
            }
            assert!(
                hand.join("t.txt").exists(),
                "{blocker:?} via release {via_release}"
            );
        }
    }
}

#[test]
fn prune_rescans_each_slot_right_before_deleting_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (first, second) = stale_pair(&pool, &host);
    let occupied = Arc::clone(&host.occupied);
    let entered = vec![first.join("src"), second.join("src")];
    *host.on_remove.lock().expect("hook") = Some(Box::new(move || {
        occupied.lock().expect("occupied").extend(entered);
    }));
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    let skipped: Vec<&str> = pruned
        .skipped_slots
        .iter()
        .map(|skipped| skipped.reason)
        .collect();
    assert_eq!(skipped, vec!["in use"]);
    assert_eq!(
        [&first, &second]
            .iter()
            .filter(|path| path.exists())
            .count(),
        1
    );
}

#[test]
fn a_doubtful_scan_never_reuses_a_slot_with_work_in_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    for added in [&first, &second] {
        let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
    }
    fs::write(first.path.join("wip.txt"), "x").expect("wip");
    host.doubtful.store(true, Ordering::SeqCst);
    let again = ops::add(&pool, &host, &me, &existing("feature/a")).expect("a again");
    assert_eq!(again.path, second.path);
    assert!(first.path.join("wip.txt").exists());
    let _unused = ops::release(&pool, &host, &me, &again.path, true).expect("release");
    fs::write(second.path.join("notes.txt"), "y").expect("notes");
    host.max_slots.store(2, Ordering::SeqCst);
    let full = ops::add(&pool, &host, &me, &existing("feature/b")).expect_err("full");
    assert_eq!(full.code, "pool_full");
    assert!(first.path.join("wip.txt").exists());
    assert!(second.path.join("notes.txt").exists());
}

#[test]
fn a_doubtful_scan_reuses_only_a_slot_whose_ignored_files_are_disposable() {
    let fixture = Fixture::new();
    include_user_bazelrc(&fixture);
    fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let added: Vec<PathBuf> = ["feature/a", "feature/b", "feature/c"]
        .into_iter()
        .map(|name| {
            ops::add(&pool, &host, &me, &create(name))
                .expect("add")
                .path
        })
        .collect();
    for path in &added {
        let _unused = ops::release(&pool, &host, &me, path, true).expect("release");
    }
    fs::write(added[0].join("local.txt"), "x").expect("local");
    let _unused1 = dx_test_scratch::git(&added[0], &added[0], &["add", "local.txt"]).unwrap();
    let _unused2 = dx_test_scratch::git(
        &added[0],
        &added[0],
        &["commit", "--quiet", "-m", "local only"],
    )
    .unwrap();
    let common = fixture.main.join(".git").join("info");
    fs::create_dir_all(&common).expect("info");
    fs::write(common.join("exclude"), "scratch.log\n").expect("exclude");
    fs::write(added[1].join("scratch.log"), "y").expect("ignored");
    host.doubtful.store(true, Ordering::SeqCst);
    let again = ops::add(&pool, &host, &me, &create("feature/d")).expect("d");
    assert_eq!(again.path, added[2]);
    assert!(added[0].join("local.txt").exists());
    assert!(added[1].join("scratch.log").exists());
}

#[test]
fn the_generated_preset_does_not_keep_a_slot() {
    let fixture = Fixture::new();
    ignore_dx_local(&fixture);
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("preset/a")).expect("a");
    let preset = first.path.join(state::PRESET);
    fs::create_dir_all(preset.parent().expect("dir")).expect("dx dir");
    fs::write(&preset, "common --config=generated\n").expect("preset");
    assert_eq!(
        keep(&host, &pool.main, &first.path),
        None,
        "dx rewrites the preset on its next run"
    );
    let released = ops::release(&pool, &host, &me, &first.path, false).expect("release");
    assert!(!released.already_free);
}

#[test]
fn reuse_keeps_user_data_under_dx_local_and_edited_include_copies() {
    let fixture = Fixture::new();
    include_user_bazelrc(&fixture);
    ignore_dx_local(&fixture);
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let local = |slot: &Path, name: &str| {
        let dir = state::local_dir(slot);
        fs::create_dir_all(&dir).expect("local");
        fs::write(dir.join(name), "x").expect("entry");
    };
    let cases = [
        Leftover::Local(state::FUZZ),
        Leftover::Local("notes"),
        Leftover::Copy("common --config=mine\n"),
        Leftover::Copy(MAIN_BAZELRC),
        Leftover::MainCopyGone,
    ];
    for (index, leftover) in cases.into_iter().enumerate() {
        fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
        let first = ops::add(&pool, &host, &me, &create(&format!("case-{index}/a"))).expect("a");
        for name in [
            state::LAUNCHER,
            state::SYNC_LOCK,
            state::FINGERPRINT,
            state::REMOTE_CACHE_LAST_RUN,
        ] {
            local(&first.path, name);
        }
        let _unused = ops::release(&pool, &host, &me, &first.path, true).expect("release");
        assert_eq!(
            keep(&host, &pool.main, &first.path),
            None,
            "case {index}: dx state and an unchanged include copy are disposable"
        );
        match leftover {
            Leftover::Local(name) => local(&first.path, name),
            Leftover::Copy(text) => {
                fs::write(first.path.join("user.bazelrc"), text).expect("edit");
            }
            Leftover::MainCopyGone => {
                fs::remove_file(fixture.main.join("user.bazelrc")).expect("gone");
            }
        }
        let again = ops::add(&pool, &host, &me, &create(&format!("case-{index}/b"))).expect("b");
        assert_ne!(again.path, first.path, "case {index}");
        let _unused1 = ops::release(&pool, &host, &me, &again.path, true).expect("release b");
        assert!(
            keep(&host, &pool.main, &first.path).is_some(),
            "case {index}"
        );
        assert!(first.path.join("user.bazelrc").exists(), "case {index}");
    }
}

#[cfg(unix)]
#[test]
fn reuse_keeps_a_slot_whose_include_copy_links_to_an_endless_file() {
    let fixture = Fixture::new();
    include_user_bazelrc(&fixture);
    fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    let copy = first.path.join("user.bazelrc");
    fs::remove_file(&copy).expect("drop the copy");
    symlink("/dev/zero", &copy).expect("link");
    assert!(keep(&host, &pool.main, &first.path).is_some());
    let again = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    assert_ne!(again.path, first.path);
}

#[cfg(unix)]
#[test]
fn a_slot_whose_include_sources_in_main_are_links_is_reused() {
    let fixture = Fixture::new();
    include_files(&fixture, "user.bazelrc\ntool.cfg\n");
    let dotfiles = dx_test_scratch::scratch("dx-wt-dotfiles-").unwrap();
    for (name, text) in [("user.bazelrc", MAIN_BAZELRC), ("tool.cfg", "level = 3\n")] {
        let source = dotfiles.path().join(name);
        fs::write(&source, text).expect("dotfile");
        symlink(&source, fixture.main.join(name)).expect("link");
    }
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    assert_eq!(keep(&host, &pool.main, &first.path), None);
    let again = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    assert_eq!(again.path, first.path);
}

#[cfg(unix)]
#[test]
fn add_copies_user_bazelrc_only_from_a_bounded_regular_file() {
    let fixture = Fixture::new();
    include_user_bazelrc(&fixture);
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let source = fixture.main.join("user.bazelrc");
    symlink("/dev/zero", &source).expect("link");
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    assert!(!added.path.join("user.bazelrc").exists());
    fs::remove_file(&source).expect("unlink");
    fs::write(&source, "#".repeat(2 << 20)).expect("large");
    let _refused = ops::add(&pool, &host, &me, &create("feature/b")).expect_err("too large");
}

#[test]
fn reuse_keeps_a_slot_with_a_real_directory_named_like_a_bazel_link() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    let workspace = first
        .path
        .file_name()
        .and_then(|name| name.to_str())
        .expect("slot name");
    for name in [
        "bazel-bin",
        "bazel-out",
        "bazel-testlogs",
        &format!("bazel-{workspace}"),
    ] {
        let dir = first.path.join(name);
        fs::create_dir_all(&dir).expect("dir");
        fs::write(dir.join("result"), "x").expect("file");
        assert!(keep(&host, &pool.main, &first.path).is_some(), "{name}");
        fs::remove_dir_all(&dir).expect("clear");
    }
}

#[test]
fn add_scans_the_processes_once() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    for name in ["feature/a", "feature/b", "feature/c"] {
        let added = ops::add(&pool, &host, &me, &create(name)).expect("add");
        let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
        host.occupy(&added.path);
    }
    host.scans.store(0, Ordering::SeqCst);
    let added = ops::add(&pool, &host, &me, &create("feature/d")).expect("d");
    assert_eq!(added.slot, 4);
    assert_eq!(host.scans.load(Ordering::SeqCst), 1);
}

#[test]
fn prune_releases_no_slot_while_an_unreadable_process_runs() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (first, _) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let (second, _) = held_slot_with_base(&fixture, &host, &pool, "feature/b", "s2", 20);
    host.kill(10);
    host.kill(20);
    host.advance(ops::RELEASE_IDLE_SECS);
    host.doubtful.store(true, Ordering::SeqCst);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &first) && slot_held(&pool, &second));
}

#[test]
fn prune_never_deletes_the_base_of_a_slot_an_add_leases_at_the_same_time() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
    let base = output_base(&roots, "a", &added.path);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(plan.bases.len(), 1);
    let start = Arc::new(Barrier::new(2));
    let leasing = Arc::clone(&start);
    *host.on_scan.lock().expect("hook") = Some(Box::new(move || {
        let _leasing = leasing.wait();
    }));
    let (applied, leased) = thread::scope(|scope| {
        let pruner = scope.spawn(|| {
            let _ready = start.wait();
            let lock = pool.lock().expect("lock");
            ops::prune_apply(&pool, &host, &plan, &lock).expect("apply")
        });
        let late_add =
            scope.spawn(|| ops::add(&pool, &host, &me, &existing("feature/a")).expect("lease"));
        (
            pruner.join().expect("pruner"),
            late_add.join().expect("adder"),
        )
    });
    assert_eq!(leased.slot, added.slot);
    assert!(slot_held(&pool, &added.path));
    let reasons: Vec<&str> = applied
        .skipped_bases
        .iter()
        .map(|kept| kept.reason)
        .collect();
    assert_eq!(reasons, vec!["held"]);
    assert!(base.exists());
}

#[test]
fn an_add_during_a_slot_deletion_waits_for_the_pool() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
    let base = output_base(&roots, "a", &added.path);
    let mut racer = pool.clone();
    racer.lock_wait = Duration::ZERO;
    let (sender, receiver) = mpsc::channel();
    *host.on_remove.lock().expect("hook") = Some(Box::new(move || {
        let other = FakeHost::new();
        other.live(20);
        let outcome = ops::add(&racer, &other, &who("s2", 20), &create("feature/b"))
            .map(|lease| lease.slot)
            .map_err(|error| error.code);
        sender.send(outcome).expect("send");
    }));
    let applied = ops::prune(&pool, &host, true, true, None).expect("apply");
    assert!(
        applied.skipped_bases.is_empty(),
        "{:?}",
        applied.skipped_bases
    );
    assert!(!base.exists());
    assert_eq!(receiver.recv().expect("raced"), Err("pool_busy"));
    assert!(!slot_held(&pool, &added.path));
}

#[test]
fn a_dx_command_waiting_on_the_slot_gate_refuses_once_the_slot_is_released() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let slot = pool.slot_of(&path).expect("slot");
    let seen = pool.record(slot).expect("record");
    let base = path.parent().expect("pool base").to_path_buf();
    let released = format!(
        "slot {slot} at {} was released; run dx worktree add <branch> to lease a slot",
        base.join(slot.to_string()).display()
    );
    let gate = pool.busy_path(slot);
    let quiet = pool.try_quiet(slot).expect("quiet").expect("free");
    let let_go = Arc::new(AtomicBool::new(false));
    let seen_let_go = Arc::clone(&let_go);
    let (ready_tx, ready) = mpsc::channel();
    let waiter = thread::spawn(move || {
        let locked = lease::acquire_shared_at(&gate, Duration::ZERO).is_err();
        ready_tx.send(locked).expect("ready");
        let outcome = hold_busy_at(&base, &seen, Duration::from_secs(60), command_clock)
            .err()
            .map(|error| error.message().to_owned());
        (outcome, seen_let_go.load(Ordering::SeqCst))
    });
    assert!(
        ready.recv().expect("ready"),
        "the command found the gate held"
    );
    let mut freed = pool.record(slot).expect("record");
    freed.free();
    pool.write(&freed).expect("free");
    let_go.store(true, Ordering::SeqCst);
    drop(quiet);
    let (outcome, finished_after_let_go) = waiter.join().expect("waiter");
    assert!(
        finished_after_let_go,
        "the command finished before the gate was let go"
    );
    assert_eq!(outcome, Some(released));
}

#[test]
fn current_branch_reads_head_without_starting_git() {
    let scratch = tempfile::tempdir().expect("tempdir");
    let gitdir = scratch.path().join("meta");
    fs::create_dir_all(&gitdir).expect("gitdir");
    let checkout = scratch.path().join("slot");
    fs::create_dir_all(&checkout).expect("checkout");
    fs::write(checkout.join(".git"), "gitdir: ../meta\n").expect("pointer");
    fs::write(gitdir.join("HEAD"), "ref: refs/heads/feature/a\n").expect("head");
    assert_eq!(git::current_branch(&checkout).as_deref(), Some("feature/a"));
    fs::write(gitdir.join("HEAD"), format!("{}\n", "a".repeat(40))).expect("detach");
    assert_eq!(git::current_branch(&checkout), None);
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
    let name = format!("metadata/{fork}/bazel-{version}-linux-x86_64");
    dx_test_scratch::write(&downloads, &name, hash).unwrap();
    dx_test_scratch::write(&downloads, &format!("sha256/{hash}/bin/bazel"), "bin").unwrap();
    set_time(&downloads.join(&name), STALE);
    downloads.join("sha256").join(hash)
}

fn bazel_rows(plan: &ops::PrunePlan) -> Vec<PathBuf> {
    plan.bases
        .iter()
        .filter(|base| base.owner == ops::BaseOwner::Bazel)
        .map(|base| base.dir.clone())
        .collect()
}

#[test]
fn prune_drops_bazel_versions_no_checkout_names() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, home) = bazelisk_host(&fixture, "fork/9.4.0-dx14\n");
    let pinned = bazel_binary(&home, "fork", "9.4.0-dx14", "aa");
    let old = bazel_binary(&home, "fork", "9.4.0-dx13", "bb");
    let upstream = bazel_binary(&home, "bazelbuild", "8.1.0", "cc");
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(bazel_rows(&plan), vec![old.clone(), upstream.clone()]);
    assert!(old.exists(), "a dry run deletes nothing");
    let _unused1 = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert!(pinned.join("bin/bazel").exists());
    assert!(!old.exists() && !upstream.exists());
    assert!(
        !home
            .join("downloads/metadata/bazelbuild/bazel-8.1.0-linux-x86_64")
            .exists(),
        "bazelisk downloads a dropped version again"
    );
    assert_eq!(
        bazel_rows(&ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan")),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn every_checkout_of_every_pool_keeps_its_bazel_version() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, home) = bazelisk_host(&fixture, "9.1.0\n");
    let me = who("s1", 10);
    host.live(10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    fs::write(slot.path.join(".bazelversion"), "9.2.0\n").expect("slot pin");
    let main_pin = bazel_binary(&home, "bazelbuild", "9.1.0", "aa");
    let slot_pin = bazel_binary(&home, "bazelbuild", "9.2.0", "bb");
    let unnamed = bazel_binary(&home, "bazelbuild", "9.3.0", "cc");
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(bazel_rows(&plan), vec![unnamed]);
    assert!(main_pin.exists() && slot_pin.exists());
    fs::remove_file(slot.path.join(".bazelversion")).expect("unpin");
    let latest = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(
        bazel_rows(&latest),
        vec![slot_pin],
        "no .bazelversion keeps the newest release"
    );
    fs::write(slot.path.join(".bazelversion"), "last_green\n").expect("unknown pin");
    let unknown = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert!(
        bazel_rows(&unknown).is_empty(),
        "a version dx cannot resolve keeps every binary"
    );
}

#[test]
fn prune_apply_keeps_a_bazel_version_pinned_after_the_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, home) = bazelisk_host(&fixture, "9.1.0\n");
    let old = bazel_binary(&home, "bazelbuild", "9.0.0", "bb");
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(bazel_rows(&plan), vec![old.clone()]);
    fs::write(fixture.main.join(".bazelversion"), "9.0.0\n").expect("repin");
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert_eq!(applied.skipped_bases.len(), 1);
    assert_eq!(applied.skipped_bases[0].reason, "pinned");
    assert!(old.join("bin/bazel").exists());
}

#[test]
fn reclaim_drops_unpinned_bazel_versions_while_the_disk_is_low() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, home) = bazelisk_host(&fixture, "9.1.0\n");
    let pinned = bazel_binary(&home, "bazelbuild", "9.1.0", "aa");
    let old = bazel_binary(&home, "bazelbuild", "9.0.0", "bb");
    host.script_space(&[OK]);
    assert!(
        ops::reclaim_if_low(&pool, &host, None)
            .expect("reclaim")
            .is_none()
    );
    assert!(old.exists());
    host.script_space(&[LOW]);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("low");
    assert!(reclaimed.removed);
    assert!(!old.exists());
    assert!(pinned.exists());
    assert!(
        reclaimed
            .warning
            .message
            .contains("removed 1 Bazel version(s) no checkout names"),
        "{}",
        reclaimed.warning.message
    );
}
