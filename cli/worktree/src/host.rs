use super::bazelisk::Bazelisk;
use core::cell::OnceCell;
use core::iter;
use core::mem;
use core::time::Duration;
use dx_os_sys::exit;
use dx_os_sys::host;
#[cfg(target_os = "macos")]
use dx_os_sys::macos::{Unread, all_pids, open_paths, parent_and_name};
#[cfg(target_os = "linux")]
use dx_os_sys::process::acts_for;
use dx_path::host::Os;
use dx_path::lookup;
use dx_process::{rc, slot_pool};
use dx_process_core::procs;
#[cfg(target_os = "linux")]
use std::collections::HashSet;
use std::env;
#[cfg(target_os = "linux")]
use std::ffi::OsStr;
use std::ffi::OsString;
use std::fs;
use std::fs::Metadata;
#[cfg(target_os = "linux")]
use std::io;
#[cfg(target_os = "linux")]
use std::io::ErrorKind;
#[cfg(target_os = "linux")]
use std::os::unix::fs::MetadataExt as _;
use std::path::{Component, Path, PathBuf};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process;
use std::thread;
use std::time;
use std::time::SystemTime;

use dx_process_core::lifecycle::{
    CapturePolicy, ChildOutcome, CleanupBudget, Descendants, EnvPolicy, SpawnSpec, run_within_until,
};

pub(crate) use dx_process::DiskSpace;

pub const MAX_SLOTS_ENV: &str = "DX_WORKTREE_MAX_SLOTS";
const DEFAULT_MAX_SLOTS: usize = 24;

const INSTALL_BASE_MIN_AGE: Duration = Duration::from_secs(3600);

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(15);

const EXIT_WAIT: Duration = Duration::from_secs(5);

#[cfg(any(target_os = "linux", target_os = "macos"))]
const LINEAGE_LIMIT: usize = 4096;

pub const SYSTEM: System = System;

const DEFAULT_RAM_PERCENT: u64 = 25;

const ROOTS_FILE: &str = "output-roots";

#[cfg(target_os = "linux")]
const INIT_PID_NAMESPACE: &str = "pid:[4026531836]";

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Server {
    pub heap_ceiling: Option<Heap>,
    pub install_base: Option<PathBuf>,
    pub output_base: Option<PathBuf>,
    pub output_user_root: Option<PathBuf>,
    pub pid: u32,
    pub rss_bytes: u64,
    pub workspace: Option<PathBuf>,
}

impl Server {
    #[must_use]
    #[inline]
    pub const fn new(
        pid: u32,
        rss_bytes: u64,
        workspace: Option<PathBuf>,
        output_base: Option<PathBuf>,
        output_user_root: Option<PathBuf>,
    ) -> Self {
        Self {
            heap_ceiling: None,
            install_base: None,
            output_base,
            output_user_root,
            pid,
            rss_bytes,
            workspace,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Heap {
    Bytes(u64),
    RamPercent(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutputBase {
    pub dir: PathBuf,
    pub workspace: PathBuf,
}

pub trait Host: Sync {
    fn base_last_used(&self, dir: &Path) -> Option<u64>;
    fn bazel_shutdown(&self, workspace: &Path) -> bool;
    fn bazelisk(&self) -> Option<Bazelisk>;
    fn boot_id(&self) -> Option<String>;

    fn config_output_roots(&self) -> Vec<PathBuf>;

    fn disk_bytes(&self, path: &Path) -> u64;

    fn disk_cache(&self) -> Option<PathBuf>;
    fn disk_space(&self, path: &Path) -> Option<DiskSpace>;
    fn interrupted(&self) -> Option<i32>;
    #[inline]
    fn linger_wait(&self) -> Duration {
        EXIT_WAIT
    }
    #[inline]
    fn pause(&self, step: Duration) {
        thread::sleep(step);
    }
    #[inline]
    fn max_slots(&self) -> usize {
        DEFAULT_MAX_SLOTS
    }
    fn memory_available(&self) -> Option<u64>;
    fn memory_total(&self) -> Option<u64>;
    fn now(&self) -> u64;
    fn output_roots(&self, servers: &[Server]) -> Vec<PathBuf>;
    fn process_alive(&self, pid: u32) -> bool;
    fn process_start(&self, pid: u32) -> Option<String>;
    fn processes(&self) -> Processes;
    #[must_use]
    fn remove_tree(&self, path: &Path) -> bool;
    fn server_footprint(&self, server: &Server) -> u64;
    fn server_idle(&self, server: &Server) -> Option<bool>;
    fn server_last_used(&self, server: &Server) -> Option<u64>;
    fn servers(&self) -> Vec<Server>;
    #[inline]
    fn servers_checked(&self) -> Option<Vec<Server>> {
        self.servers_known().then(|| self.servers())
    }
    fn servers_known(&self) -> bool;
    fn shutdown_server(&self, server: &Server) -> bool;
    fn slot_rc(&self, checkout: &Path) -> Vec<String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Download {
    pub bytes: u64,
    pub cache: PathBuf,
    pub dir: PathBuf,
    pub used: u64,
}

impl Download {
    #[must_use]
    #[inline]
    pub const fn new(bytes: u64, cache: PathBuf, dir: PathBuf, used: u64) -> Self {
        Self {
            bytes,
            cache,
            dir,
            used,
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct System;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Seen {
    Foreign(Foreign),
    Paths(Vec<PathBuf>),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Foreign {
    pub ids: Option<(u32, Vec<u32>)>,
    pub mounts: Vec<Mounted>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Mounted {
    pub path: PathBuf,
    pub writable: bool,
}

impl Mounted {
    #[must_use]
    #[inline]
    pub const fn new(path: PathBuf, writable: bool) -> Self {
        Self { path, writable }
    }

    fn reaches(&self, root: &Path, home: Option<&Path>) -> bool {
        self.path.starts_with(root)
            || (self.writable
                && root.starts_with(&self.path)
                && !home.is_some_and(|dir| dir.starts_with(&self.path)))
    }
}

impl Foreign {
    #[must_use]
    #[inline]
    pub fn new(uid: u32, groups: Vec<u32>, mounts: Vec<Mounted>) -> Self {
        Self {
            ids: (uid != 0).then_some((uid, groups)),
            mounts,
        }
    }
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    Anywhere,
    Foreign,
    Skip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Processes {
    ancestors: Vec<Seen>,
    seen: Option<Vec<Seen>>,
}

impl Processes {
    #[must_use]
    #[inline]
    pub fn inside(&self, dir: &Path) -> Option<bool> {
        verdict(self.seen.as_ref()?.iter().chain(&self.ancestors), dir)
    }

    #[must_use]
    #[inline]
    pub fn inside_besides_ancestors(&self, dir: &Path) -> Option<bool> {
        verdict(self.seen.as_ref()?.iter(), dir)
    }

    #[must_use]
    #[inline]
    pub const fn known(seen: Vec<Seen>) -> Self {
        Self {
            seen: Some(seen),
            ancestors: Vec::new(),
        }
    }

    #[must_use]
    #[inline]
    pub const fn unknown() -> Self {
        Self {
            seen: None,
            ancestors: Vec::new(),
        }
    }

    #[must_use]
    #[inline]
    pub fn with_ancestors(self, ancestors: Vec<Seen>) -> Self {
        Self { ancestors, ..self }
    }
}

pub(crate) struct Snapshot<'host> {
    host: &'host dyn Host,
    taken: OnceCell<Processes>,
}

impl<'host> Snapshot<'host> {
    pub(crate) fn inside(&self, dir: &Path) -> Option<bool> {
        self.taken().inside(dir)
    }

    pub(crate) fn inside_besides_ancestors(&self, dir: &Path) -> Option<bool> {
        self.taken().inside_besides_ancestors(dir)
    }

    pub(crate) fn new(host: &'host dyn Host) -> Self {
        Self {
            host,
            taken: OnceCell::new(),
        }
    }

    fn taken(&self) -> &Processes {
        self.taken.get_or_init(|| self.host.processes())
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
type Found = Vec<(u32, Seen)>;

#[cfg(target_os = "linux")]
struct OwnMounts<'own> {
    mounts: &'own [Mount],
    namespace: Option<&'own Path>,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mount {
    device: String,
    layers: Vec<PathBuf>,
    point: PathBuf,
    root: PathBuf,
    writable: bool,
}

#[cfg(target_os = "linux")]
impl Mount {
    fn same_place(&self, other: &Self) -> bool {
        self.device == other.device && self.point == other.point && self.root == other.root
    }
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy)]
struct ProcOwner {
    file_uid: Option<u32>,
    permitted: Option<u64>,
    real_uid: Option<u32>,
    uid: u32,
}

#[cfg(target_os = "linux")]
impl ProcOwner {
    fn read(proc_dir: &Path) -> Option<Self> {
        let uid = fs::metadata(proc_dir).ok()?.uid();
        let status = proc_dir.join("status");
        let text = fs::read_to_string(&status).ok();
        Some(Self {
            uid,
            real_uid: text.as_deref().and_then(parse_real_uid),
            file_uid: fs::metadata(&status).ok().map(|meta| meta.uid()),
            permitted: text.as_deref().and_then(parse_cap_prm),
        })
    }

    fn same_user(&self, own: &Self) -> bool {
        acts_for(self.uid, self.real_uid, own.uid)
    }

    fn shielded_from(&self, own: &Self) -> bool {
        let non_dumpable = self.file_uid.is_some_and(|uid| uid != self.uid);
        let more_capable = self
            .permitted
            .zip(own.permitted)
            .is_some_and(|(theirs, mine)| theirs & !mine != 0);
        non_dumpable || more_capable
    }
}

impl Host for System {
    #[inline]
    fn base_last_used(&self, dir: &Path) -> Option<u64> {
        output_base_used(dir)
    }

    #[inline]
    fn bazel_shutdown(&self, workspace: &Path) -> bool {
        let Some(bazel) = find_bazel() else {
            return false;
        };
        let spec = shutdown_spec(&bazel, rc::current().startup_opts(), workspace);
        run_within_until(&spec, CleanupBudget::STANDARD, &dx_process_core::interrupted)
            .is_ok_and(|outcome| {
                matches!(outcome, ChildOutcome::Finished { exit, stderr: _stderr, stdout: _stdout } if exit.code() == Some(0i32))
            })
    }

    #[inline]
    fn bazelisk(&self) -> Option<Bazelisk> {
        super::bazelisk::from_env(&|name| env::var(name).ok(), Os::host())
    }

    #[inline]
    fn boot_id(&self) -> Option<String> {
        procs::boot_id()
    }

    #[inline]
    fn config_output_roots(&self) -> Vec<PathBuf> {
        let mut roots = default_output_roots(&|name| env::var(name).ok(), Os::host());
        if let Ok(workspace) = env::current_dir() {
            let mut files = vec![workspace.join(".bazelrc")];
            if let Some(home) = home(&|name| env::var(name).ok()) {
                files.push(home.join(".bazelrc"));
            }
            for root in rc_output_roots(files, &workspace) {
                if !roots.contains(&root) {
                    roots.push(root);
                }
            }
        }
        roots
    }

    #[inline]
    fn disk_bytes(&self, path: &Path) -> u64 {
        let stop: &dyn Fn() -> Option<i32> = &dx_process_core::interrupted;
        if cfg!(unix)
            && let Some(bytes) = du_bytes(path, stop)
        {
            return bytes;
        }
        if stop().is_some() {
            return 0;
        }
        walk_bytes(path, stop)
    }

    #[inline]
    fn disk_cache(&self) -> Option<PathBuf> {
        rc::current().bazel_disk_cache.clone()
    }

    #[inline]
    fn disk_space(&self, path: &Path) -> Option<DiskSpace> {
        dx_process::disk_space(path)
    }

    #[inline]
    fn interrupted(&self) -> Option<i32> {
        dx_process_core::interrupted()
    }

    #[inline]
    fn max_slots(&self) -> usize {
        env::var(MAX_SLOTS_ENV)
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or(DEFAULT_MAX_SLOTS)
    }

    #[inline]
    fn memory_available(&self) -> Option<u64> {
        slot_pool::memory_available()
    }

    #[inline]
    fn memory_total(&self) -> Option<u64> {
        slot_pool::available_memory()
    }

    #[inline]
    fn now(&self) -> u64 {
        SystemTime::now()
            .duration_since(time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs())
    }

    #[inline]
    fn output_roots(&self, servers: &[Server]) -> Vec<PathBuf> {
        let mut roots = self.config_output_roots();
        for server in servers.iter().cloned() {
            if let Some(root) = server.output_user_root
                && !roots.contains(&root)
            {
                roots.push(root);
            }
        }
        if let Some(cache) = rc::user_cache_dir(&|name| env::var(name).ok()) {
            let file = cache.join("dx").join(ROOTS_FILE);
            let nested = rc::current().nested_shared.as_deref();
            for root in remember_roots(&file, &roots, servers, nested) {
                if !roots.contains(&root) {
                    roots.push(root);
                }
            }
        }
        roots
    }

    #[inline]
    fn process_alive(&self, pid: u32) -> bool {
        procs::pid_alive(pid)
    }

    #[inline]
    fn process_start(&self, pid: u32) -> Option<String> {
        procs::start_time(pid)
    }

    #[inline]
    fn processes(&self) -> Processes {
        scan()
    }

    #[inline]
    fn remove_tree(&self, path: &Path) -> bool {
        dx_process::remove_tree(path)
    }

    #[inline]
    fn server_footprint(&self, server: &Server) -> u64 {
        server
            .rss_bytes
            .saturating_add(swap_bytes(server.pid))
            .saturating_add(descendant_bytes(Path::new("/proc"), server.pid))
    }

    #[inline]
    fn server_idle(&self, server: &Server) -> Option<bool> {
        output_base_idle(server.output_base.as_deref()?)
    }

    #[inline]
    fn server_last_used(&self, server: &Server) -> Option<u64> {
        output_base_used(server.output_base.as_deref()?)
    }

    #[inline]
    fn servers(&self) -> Vec<Server> {
        #[cfg(unix)]
        {
            parse_servers(&list_servers().unwrap_or_default())
        }
        #[cfg(windows)]
        {
            procs::command_lines()
                .into_iter()
                .filter_map(|info| {
                    server_from(info.pid, info.rss_bytes, &info.command_line, Os::host())
                })
                .collect()
        }
    }

    #[inline]
    fn servers_checked(&self) -> Option<Vec<Server>> {
        #[cfg(unix)]
        {
            list_servers().map(|text| parse_servers(&text))
        }
        #[cfg(windows)]
        {
            Some(self.servers())
        }
    }

    #[inline]
    fn servers_known(&self) -> bool {
        #[cfg(unix)]
        {
            list_servers().is_some()
        }
        #[cfg(windows)]
        {
            true
        }
    }

    #[inline]
    fn shutdown_server(&self, server: &Server) -> bool {
        let Some(bazel) = find_bazel() else {
            return false;
        };
        let Some(argv) = shutdown_argv(&bazel, rc::current().startup_opts(), server) else {
            return false;
        };
        let cwd = server
            .workspace
            .clone()
            .filter(|dir| dir.is_dir())
            .or_else(|| server.output_user_root.clone())
            .unwrap_or_else(|| PathBuf::from("/"));
        let spec = SpawnSpec::new(
            argv,
            CapturePolicy::new(1 << 16i32),
            cwd,
            Descendants::Detachable,
            EnvPolicy::Inherited { extra: Vec::new() },
            SHUTDOWN_TIMEOUT,
        );
        let stop: &dyn Fn() -> Option<i32> = &dx_process_core::interrupted;
        drop(run_within_until(&spec, CleanupBudget::STANDARD, stop));
        if stop().is_some() {
            return !self.process_alive(server.pid);
        }
        exit::wait_gone(server.pid, EXIT_WAIT).unwrap_or(false)
    }

    #[inline]
    fn slot_rc(&self, checkout: &Path) -> Vec<String> {
        let lane = slot_pool::worktree_lane(&|name| env::var(name).ok());
        rc::BazelRcPolicy::real(checkout, Some(lane), None).slot_rc()
    }
}

#[must_use]
#[inline]
pub fn hold(server: &Server, total: u64, idle: Option<bool>, footprint: u64) -> u64 {
    if idle == Some(true) {
        return footprint;
    }
    let percent = match server.heap_ceiling {
        Some(Heap::Bytes(bytes)) => return bytes,
        Some(Heap::RamPercent(percent)) => percent,
        None => DEFAULT_RAM_PERCENT,
    };
    total.saturating_mul(percent).checked_div(100).unwrap_or(0)
}

#[must_use]
#[inline]
pub fn nested(server: &Server) -> bool {
    server.output_user_root.as_deref().is_some_and(|root| {
        let text = root.to_string_lossy();
        let parts: Vec<&str> = text
            .split(['/', '\\'])
            .filter(|part| !part.is_empty())
            .collect();
        match *parts.as_slice() {
            [.., "nested", "u"] => true,
            [.., drive, home, "u"] => is_drive(drive) && is_windows_home(home),
            _ => false,
        }
    })
}

const fn is_drive(part: &str) -> bool {
    matches!(*part.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic())
}

fn is_windows_home(part: &str) -> bool {
    part.strip_prefix('n')
        .is_some_and(|hash| hash.len() == 6 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

#[must_use]
#[inline]
pub fn same_path(left: &Path, right: &Path) -> bool {
    path_key(left) == path_key(right)
}

pub(crate) fn path_key(path: &Path) -> String {
    normalize(&resolved(path), Os::host())
}

pub(crate) fn resolved(path: &Path) -> PathBuf {
    for ancestor in path.ancestors() {
        if let Ok(real) = fs::canonicalize(ancestor) {
            let tail = path
                .strip_prefix(ancestor)
                .unwrap_or_else(|_| Path::new(""));
            return if tail.as_os_str().is_empty() {
                real
            } else {
                real.join(tail)
            };
        }
    }
    path.to_path_buf()
}

fn normalize(path: &Path, os: Os) -> String {
    let text = dx_path::posix(&dx_path::without_verbatim(path));
    let trimmed = text.trim_end_matches('/').to_owned();
    if os == Os::Windows {
        trimmed.to_lowercase()
    } else {
        trimmed
    }
}

fn flag_value(args: &str, flag: &str, os: Os) -> Option<PathBuf> {
    if os == Os::Windows {
        windows_flag_value(args, flag)
    } else {
        ps_flag_value(args, flag)
    }
}

fn windows_flag_value(line: &str, flag: &str) -> Option<PathBuf> {
    let key = format!("{flag}=");
    let value = windows_args(line)
        .into_iter()
        .find_map(|arg| arg.strip_prefix(&key).map(str::to_owned))?;
    non_empty_path(&value)
}

fn ps_flag_value(args: &str, flag: &str) -> Option<PathBuf> {
    let (_, rest) = args.split_once(&format!(" {flag}="))?;
    let value = rest.split_once(" --").map_or(rest, |(value, _)| value);
    non_empty_path(value)
}

fn non_empty_path(value: &str) -> Option<PathBuf> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

fn windows_args(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut arg = String::new();
    let mut in_arg = false;
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                let mut count = 1usize;
                while chars.next_if_eq(&'\\').is_some() {
                    count = count.saturating_add(1);
                }
                in_arg = true;
                if chars.next_if_eq(&'"').is_some() {
                    arg.extend(iter::repeat_n('\\', count >> 1));
                    if count.is_multiple_of(2) {
                        quoted = !quoted;
                    } else {
                        arg.push('"');
                    }
                } else {
                    arg.extend(iter::repeat_n('\\', count));
                }
            }
            '"' => {
                quoted = !quoted;
                in_arg = true;
            }
            ' ' | '\t' if !quoted => {
                if in_arg {
                    args.push(mem::take(&mut arg));
                    in_arg = false;
                }
            }
            _ => {
                arg.push(ch);
                in_arg = true;
            }
        }
    }
    if in_arg {
        args.push(arg);
    }
    args
}

pub(crate) fn server_from(pid: u32, rss_bytes: u64, args: &str, os: Os) -> Option<Server> {
    let padded = format!(" {}", args.trim_start());
    if !padded.contains("A-server.jar") {
        return None;
    }
    let tokens = if os == Os::Windows {
        windows_args(&padded)
    } else {
        padded.split_whitespace().map(str::to_owned).collect()
    };
    Some(Server {
        heap_ceiling: heap_ceiling(&tokens),
        install_base: flag_value(&padded, "--install_base", os),
        output_base: flag_value(&padded, "--output_base", os),
        output_user_root: flag_value(&padded, "--output_user_root", os),
        pid,
        rss_bytes,
        workspace: flag_value(&padded, "--workspace_directory", os),
    })
}

fn heap_ceiling(tokens: &[String]) -> Option<Heap> {
    let mut bytes = None;
    let mut percent = None;
    for token in tokens.iter().take_while(|token| *token != "-jar") {
        if let Some(size) = token.strip_prefix("-Xmx") {
            bytes = jvm_size(size).or(bytes);
        }
        if let Some(value) = token.strip_prefix("-XX:MaxRAMPercentage=") {
            percent = value
                .split('.')
                .next()
                .and_then(|whole| whole.parse::<u64>().ok())
                .filter(|whole| *whole <= 100)
                .or(percent);
        }
    }
    bytes
        .map(Heap::Bytes)
        .or_else(|| percent.map(Heap::RamPercent))
}

fn jvm_size(text: &str) -> Option<u64> {
    let lower = text.to_ascii_lowercase();
    let (digits, shift) = [("k", 10u32), ("m", 20), ("g", 30), ("t", 40)]
        .iter()
        .find_map(|&(unit, shift)| lower.strip_suffix(unit).map(|digits| (digits, shift)))
        .unwrap_or((lower.as_str(), 0));
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits
        .parse::<u64>()
        .ok()?
        .checked_mul(1u64.checked_shl(shift)?)
}

#[cfg(unix)]
pub(crate) fn parse_servers(text: &str) -> Vec<Server> {
    let mut servers = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        let mut parts = line.splitn(3, char::is_whitespace);
        let (Some(pid), Some(rss), Some(args)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(pid_value), Ok(rss_value)) = (pid.parse::<u32>(), rss.parse::<u64>()) else {
            continue;
        };
        servers.extend(server_from(
            pid_value,
            rss_value.saturating_mul(1024),
            args,
            Os::host(),
        ));
    }
    servers
}

fn real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

fn read_output_base(dir: PathBuf) -> Option<OutputBase> {
    // The Bazel client creates `lock` before the server writes the marker.
    let shaped = dir.join("lock").is_file() || real_dir(&dir.join("execroot"));
    if !shaped {
        return None;
    }
    let text = fs::read_to_string(dir.join("DO_NOT_BUILD_HERE")).ok()?;
    let workspace = text.trim();
    (!workspace.is_empty()).then(|| OutputBase {
        workspace: PathBuf::from(workspace),
        dir,
    })
}

fn push_new(bases: &mut Vec<OutputBase>, base: OutputBase) {
    if !bases.iter().any(|known| known.dir == base.dir) {
        bases.push(base);
    }
}

pub(crate) fn scan_output_bases(roots: &[PathBuf]) -> Vec<OutputBase> {
    let mut bases: Vec<OutputBase> = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for base in entries
            .flatten()
            .filter_map(|entry| read_output_base(entry.path()))
        {
            push_new(&mut bases, base);
        }
    }
    bases.sort_by(|left, right| left.dir.cmp(&right.dir));
    bases
}

pub(crate) fn find_output_bases(roots: &[PathBuf], depth: usize) -> Vec<OutputBase> {
    let mut bases: Vec<OutputBase> = Vec::new();
    let mut pending: Vec<(PathBuf, usize)> = roots.iter().map(|root| (root.clone(), 1)).collect();
    while let Some((dir, level)) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let path = entry.path();
            match read_output_base(path.clone()) {
                Some(base) => push_new(&mut bases, base),
                None if level < depth => pending.push((path, level.saturating_add(1))),
                None => {}
            }
        }
    }
    bases.sort_by(|left, right| left.dir.cmp(&right.dir));
    bases
}

pub(crate) fn linked_output_bases(workspaces: &[PathBuf]) -> Vec<OutputBase> {
    let mut bases: Vec<OutputBase> = Vec::new();
    for workspace in workspaces {
        let Ok(entries) = fs::read_dir(workspace) else {
            continue;
        };
        let physical = fs::canonicalize(workspace).ok();
        let tops: Vec<&Path> = iter::once(workspace.as_path())
            .chain(physical.as_deref())
            .collect();
        for entry in entries.flatten() {
            let linked = entry.file_name().to_string_lossy().starts_with("bazel-")
                && entry.file_type().is_ok_and(|kind| kind.is_symlink());
            let Some(target) = linked.then(|| fs::read_link(entry.path()).ok()).flatten() else {
                continue;
            };
            let target = workspace.join(target);
            if target.components().any(|part| part == Component::ParentDir) {
                continue;
            }
            let base = target
                .ancestors()
                .find(|dir| dir.file_name().is_some_and(|name| name == "execroot"))
                .and_then(Path::parent)
                .filter(|dir| real_dirs_below(&tops, dir))
                .and_then(|dir| read_output_base(dir.to_path_buf()));
            if let Some(found) = base {
                push_new(&mut bases, found);
            }
        }
    }
    bases.sort_by(|left, right| left.dir.cmp(&right.dir));
    bases
}

fn real_dirs_below(tops: &[&Path], dir: &Path) -> bool {
    // Like the walk, a base inside the slot must not sit below a symlink such as a linked `.tmp`.
    let stop = tops
        .iter()
        .copied()
        .find(|top| dir.starts_with(top))
        .or_else(|| dir.parent());
    stop.is_some_and(|stop| {
        dir != stop
            && dir
                .ancestors()
                .take_while(|step| *step != stop)
                .all(real_dir)
    })
}

pub(crate) fn scan_install_bases(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut installs: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root.join("install")) else {
            continue;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            let settled = entry
                .metadata()
                .ok()
                .filter(Metadata::is_dir)
                .and_then(|meta| meta.modified().ok())
                .and_then(|time| time.elapsed().ok())
                .is_some_and(|age| age >= INSTALL_BASE_MIN_AGE);
            if settled && !installs.contains(&dir) {
                installs.push(dir);
            }
        }
    }
    installs.sort();
    installs
}

#[must_use]
#[inline]
pub fn has_output_base(roots: &[PathBuf], workspace: &Path) -> bool {
    scan_output_bases(roots)
        .iter()
        .any(|base| same_path(&base.workspace, workspace))
}

pub(crate) fn download_store(root: &Path) -> PathBuf {
    root.join("cache")
        .join("repos")
        .join("v1")
        .join("content_addressable")
}

pub(crate) fn download_used(dir: &Path) -> Option<u64> {
    let entries = fs::read_dir(dir).ok()?;
    let mut newest = None;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        newest = newest.max(Some(seconds(&meta)));
    }
    newest
}

fn seconds(meta: &Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(time::UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_secs())
}

pub(crate) fn scan_downloads(roots: &[PathBuf], stop: &dyn Fn() -> Option<i32>) -> Vec<Download> {
    let mut downloads: Vec<Download> = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for root in roots {
        let cache = download_store(root);
        if seen.contains(&cache) {
            continue;
        }
        seen.push(cache.clone());
        let Ok(algos) = fs::read_dir(&cache) else {
            continue;
        };
        for algo in algos.flatten() {
            if !algo.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let Ok(keys) = fs::read_dir(algo.path()) else {
                continue;
            };
            for key in keys.flatten() {
                if stop().is_some() {
                    return downloads;
                }
                if !key.file_type().is_ok_and(|kind| kind.is_dir()) {
                    continue;
                }
                let dir = key.path();
                let Some(used) = download_used(&dir) else {
                    continue;
                };
                downloads.push(Download {
                    bytes: walk_bytes(&dir, stop),
                    dir,
                    cache: cache.clone(),
                    used,
                });
            }
        }
    }
    downloads.sort_by(|left, right| left.dir.cmp(&right.dir));
    downloads.dedup_by(|left, right| left.dir == right.dir);
    downloads
}

fn walk_bytes(path: &Path, stop: &dyn Fn() -> Option<i32>) -> u64 {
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

fn shutdown_spec(bazel: &Path, opts: &[&str], workspace: &Path) -> SpawnSpec {
    let mut argv: Vec<OsString> = vec![bazel.as_os_str().to_owned()];
    argv.extend(opts.iter().map(OsString::from));
    argv.push("--noblock_for_lock".into());
    argv.push("shutdown".into());
    SpawnSpec::new(
        argv,
        CapturePolicy::new(1 << 16i32),
        workspace.to_path_buf(),
        Descendants::Detachable,
        EnvPolicy::Inherited { extra: Vec::new() },
        SHUTDOWN_TIMEOUT,
    )
}

fn du_bytes(path: &Path, stop: &dyn Fn() -> Option<i32>) -> Option<u64> {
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

#[cfg(target_os = "linux")]
pub(crate) fn parse_vm_swap(status: &str) -> Option<u64> {
    status_bytes(status, "VmSwap:")
}

#[cfg(target_os = "linux")]
fn status_bytes(status: &str, field: &str) -> Option<u64> {
    let line = status.lines().find_map(|line| line.strip_prefix(field))?;
    let kib = line.split_whitespace().next()?.parse::<u64>().ok()?;
    Some(kib.saturating_mul(1024))
}

#[cfg(target_os = "linux")]
pub(crate) fn descendant_bytes(proc_root: &Path, pid: u32) -> u64 {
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
const fn descendant_bytes(_proc_root: &Path, _pid: u32) -> u64 {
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

pub(crate) fn shutdown_argv(
    bazel: &Path,
    startup_opts: &[&str],
    server: &Server,
) -> Option<Vec<OsString>> {
    let base = server.output_base.as_deref()?;
    let root = server.output_user_root.as_deref()?;
    let mut argv: Vec<OsString> = vec![bazel.as_os_str().to_owned()];
    argv.extend(startup_opts.iter().map(OsString::from));
    let mut flag = |name: &str, value: &Path| {
        let mut arg = OsString::from(format!("--{name}="));
        arg.push(value.as_os_str());
        argv.push(arg);
    };
    flag("output_user_root", root);
    flag("output_base", base);
    argv.push("--noblock_for_lock".into());
    argv.push("shutdown".into());
    Some(argv)
}

fn output_base_idle(base: &Path) -> Option<bool> {
    host::server_idle(&base.join("lock"))
}

fn output_base_used(base: &Path) -> Option<u64> {
    ["lock", "command.log"]
        .iter()
        .filter_map(|name| fs::metadata(base.join(name)).ok())
        .map(|meta| seconds(&meta))
        .max()
}

#[cfg(target_os = "linux")]
fn swap_bytes(pid: u32) -> u64 {
    fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()
        .and_then(|text| parse_vm_swap(&text))
        .unwrap_or(0)
}

#[cfg(not(target_os = "linux"))]
fn swap_bytes(_pid: u32) -> u64 {
    0
}

#[cfg(unix)]
fn may_enter(uid: u32, groups: &[u32], dir: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    dir.ancestors().all(|step| {
        fs::metadata(step).map_or(true, |meta| {
            mode_lets_in(meta.mode(), (meta.uid(), meta.gid()), uid, groups)
        })
    })
}

#[cfg(unix)]
fn mode_lets_in(mode: u32, (owner, group): (u32, u32), uid: u32, groups: &[u32]) -> bool {
    let need = if owner == uid {
        0o100
    } else if groups.contains(&group) {
        0o010
    } else {
        0o001
    };
    mode & need == need
}

#[cfg(not(unix))]
const fn may_enter(_uid: u32, _groups: &[u32], _dir: &Path) -> bool {
    true
}

fn verdict<'seen>(seen: impl Iterator<Item = &'seen Seen>, dir: &Path) -> Option<bool> {
    let home = env::var_os("HOME").map(|home| resolved(Path::new(&home)));
    verdict_at(seen, dir, home.as_deref())
}

fn verdict_at<'seen>(
    seen: impl Iterator<Item = &'seen Seen>,
    dir: &Path,
    home: Option<&Path>,
) -> Option<bool> {
    let root = resolved(dir);
    let mut unknown = false;
    for found in seen {
        match *found {
            Seen::Paths(ref paths) if paths.iter().any(|path| path.starts_with(&root)) => {
                return Some(true);
            }
            Seen::Foreign(ref other) => {
                if other
                    .mounts
                    .iter()
                    .any(|mounted| mounted.reaches(&root, home))
                {
                    return Some(true);
                }
                if other
                    .ids
                    .as_ref()
                    .is_some_and(|&(uid, ref groups)| may_enter(uid, groups, &root))
                {
                    unknown = true;
                }
            }
            Seen::Unknown => unknown = true,
            Seen::Paths(_) => {}
        }
    }
    (!unknown).then_some(false)
}

#[cfg(unix)]
fn list_servers() -> Option<String> {
    list_servers_with("ps")
}

#[cfg(unix)]
fn list_servers_with(ps: &str) -> Option<String> {
    dx_process::probe(ps, ["-eo", "pid=,rss=,args="])
}

fn home(env_get: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    dx_path::host::home_with(env_get).map(PathBuf::from)
}

fn user_name(env_get: &dyn Fn(&str) -> Option<String>) -> String {
    env_get("USER")
        .or_else(|| env_get("USERNAME"))
        .unwrap_or_default()
}

pub(crate) fn remember_roots(
    file: &Path,
    known: &[PathBuf],
    servers: &[Server],
    skip: Option<&Path>,
) -> Vec<PathBuf> {
    let text = fs::read_to_string(file).unwrap_or_default();
    let listed: Vec<PathBuf> = text.lines().map(PathBuf::from).collect();
    let mut remembered: Vec<PathBuf> = listed
        .iter()
        .filter(|root| root.is_dir())
        .cloned()
        .collect();
    let seen = servers.iter().flat_map(|server| {
        let parent = server
            .output_base
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        server.output_user_root.clone().into_iter().chain(parent)
    });
    for root in seen {
        let covered = known.contains(&root)
            || remembered.contains(&root)
            || skip.is_some_and(|dir| root.starts_with(dir));
        if !covered && root.is_absolute() && root.parent().is_some() && root.is_dir() {
            remembered.push(root);
        }
    }
    if remembered != listed {
        let mut lines = String::new();
        for root in &remembered {
            lines.push_str(&root.to_string_lossy());
            lines.push('\n');
        }
        let _unused = dx_atomic_fs::write_scratch(file, lines.as_bytes());
    }
    remembered
}

#[inline]
pub fn default_output_roots(env_get: &dyn Fn(&str) -> Option<String>, os: Os) -> Vec<PathBuf> {
    let user = user_name(env_get);
    let mut roots = Vec::new();
    if let Some(cache) = rc::user_cache_dir(env_get) {
        roots.push(cache.join("bazel").join(format!("_bazel_{user}")));
    }
    if os == Os::Windows
        && let Some(home) = home(env_get)
    {
        roots.push(home.join(format!("_bazel_{user}")));
    }
    roots.push(PathBuf::from(format!("/private/var/tmp/_bazel_{user}")));
    roots
}

#[inline]
pub fn rc_output_roots(files: Vec<PathBuf>, workspace: &Path) -> Vec<PathBuf> {
    let mut pending = files;
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut roots = Vec::new();
    while let Some(file) = pending.pop() {
        if seen.contains(&file) || seen.len() > 64 {
            continue;
        }
        seen.push(file.clone());
        let Some(text) = rc::read_file(&file) else {
            continue;
        };
        for line in text.lines() {
            let tokens = rc::tokenize(line);
            let mut words = tokens.iter().map(String::as_str);
            match words.next() {
                Some("startup") => {
                    while let Some(token) = words.next() {
                        if token.starts_with('#') {
                            break;
                        }
                        let root = match token {
                            "--output_user_root" => words.next(),
                            _ => token.strip_prefix("--output_user_root="),
                        };
                        if let Some(output_root) = root.map(|dir| workspace.join(dir))
                            && !roots.contains(&output_root)
                        {
                            roots.push(output_root);
                        }
                    }
                }
                Some("import" | "try-import") => {
                    let Some(path) = words.next() else { continue };
                    pending.push(path.strip_prefix("%workspace%").map_or_else(
                        || PathBuf::from(path),
                        |rest| workspace.join(rest.trim_start_matches(['/', '\\'])),
                    ));
                }
                _ => {}
            }
        }
    }
    roots
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn lineage(pid: u32, parent: impl Fn(u32) -> Option<u32>) -> impl Iterator<Item = u32> {
    iter::successors(Some(pid), move |current| {
        parent(*current).filter(|next| *next != 0 && next != current)
    })
    .take(LINEAGE_LIMIT)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn by_lineage(found: impl Iterator<Item = (u32, Seen)>, ancestors: &[u32]) -> Processes {
    let (lineage_seen, others): (Found, Found) =
        found.partition(|&(pid, _)| ancestors.contains(&pid));
    let seen_only = |pairs: Found| pairs.into_iter().map(|(_, seen)| seen).collect();
    Processes::known(seen_only(others)).with_ancestors(seen_only(lineage_seen))
}

#[cfg(target_os = "linux")]
fn scan() -> Processes {
    linux_scan(
        Path::new("/proc"),
        process::id(),
        INIT_PID_NAMESPACE.as_ref(),
    )
}

#[cfg(target_os = "linux")]
pub(crate) fn linux_scan(proc_root: &Path, caller: u32, whole: &OsStr) -> Processes {
    let own_dir = proc_root.join("self");
    if !fs::read_link(own_dir.join("ns").join("pid"))
        .is_ok_and(|namespace| namespace.as_os_str() == whole)
    {
        return Processes::unknown();
    }
    let Ok(own_mountinfo) = fs::read_to_string(own_dir.join("mountinfo")) else {
        return Processes::unknown();
    };
    if !lists_every_process(&own_mountinfo, proc_root) {
        return Processes::unknown();
    }
    let caller_dir = proc_root.join(caller.to_string());
    let Some(own) = ProcOwner::read(&caller_dir) else {
        return Processes::unknown();
    };
    let own_mounts = parse_mounts(&own_mountinfo);
    let own_namespace = fs::read_link(own_dir.join("ns").join("mnt")).ok();
    let Ok(entries) = fs::read_dir(proc_root) else {
        return Processes::unknown();
    };
    let ancestors: Vec<u32> = lineage(caller, |pid| linux_parent(proc_root, pid))
        .skip(1)
        .collect();
    let found = entries
        .flatten()
        .filter_map(|entry| {
            let file_name = entry.file_name();
            let name = file_name.to_str()?;
            name.bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| name.parse::<u32>().ok())
                .flatten()
        })
        .filter(|pid| *pid != caller)
        .filter_map(|pid| {
            let mounts = OwnMounts {
                mounts: &own_mounts,
                namespace: own_namespace.as_deref(),
            };
            Some((pid, linux_seen(proc_root, pid, &own, &mounts)?))
        });
    by_lineage(found, &ancestors)
}

#[cfg(target_os = "linux")]
fn lists_every_process(mountinfo: &str, proc_root: &Path) -> bool {
    mountinfo
        .lines()
        .filter_map(|line| {
            let (mount, filesystem) = line.split_once(" - ")?;
            let point = mount.split(' ').nth(4)?;
            let mut fields = filesystem.split(' ');
            let kind = fields.next()?;
            let options = fields.nth(1)?;
            (kind == "proc" && Path::new(point) == proc_root).then_some(options)
        })
        .next_back()
        .is_some_and(|options| {
            options
                .split(',')
                .filter_map(|option| option.strip_prefix("hidepid="))
                .all(|level| matches!(level, "0" | "off"))
        })
}

#[cfg(target_os = "linux")]
fn linux_parent(proc_root: &Path, pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).ok()?;
    procs::parse_stat_parent(&stat).map(|(parent, _)| parent)
}

#[cfg(target_os = "linux")]
fn parse_mounts(mountinfo: &str) -> Vec<Mount> {
    mountinfo
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(' ');
            let device = fields.nth(2)?.to_owned();
            let root = PathBuf::from(unescape_mount(fields.next()?));
            let point = PathBuf::from(unescape_mount(fields.next()?));
            let options = fields.next()?;
            let (_, filesystem) = line.split_once(" - ")?;
            let mut described = filesystem.split(' ');
            let kind = described.next().unwrap_or_default();
            let super_options = described.nth(1).unwrap_or_default();
            let writable = [options, super_options]
                .iter()
                .all(|list| !list.split(',').any(|option| option == "ro"));
            let layers = if kind == "overlay" {
                overlay_layers(super_options)
            } else {
                Vec::new()
            };
            Some(Mount {
                device,
                layers,
                point,
                root,
                writable,
            })
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn overlay_layers(super_options: &str) -> Vec<PathBuf> {
    super_options
        .split(',')
        .filter_map(|option| option.split_once('='))
        .filter(|&(key, _)| {
            matches!(
                key,
                "lowerdir" | "lowerdir+" | "upperdir" | "workdir" | "datadir+"
            )
        })
        .flat_map(|(_, dirs)| dirs.split(':'))
        .filter(|dir| dir.starts_with('/'))
        .map(|dir| PathBuf::from(unescape_mount(dir)))
        .collect()
}

#[cfg(target_os = "linux")]
fn unescape_mount(field: &str) -> String {
    let mut out = Vec::with_capacity(field.len());
    let mut rest = field.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        let decoded = tail.get(..3).filter(|_| byte == b'\\').and_then(octal_byte);
        if let Some(value) = decoded {
            out.push(value);
            rest = tail.get(3..).unwrap_or_default();
        } else {
            out.push(byte);
            rest = tail;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(target_os = "linux")]
fn octal_byte(digits: &[u8]) -> Option<u8> {
    digits.iter().try_fold(0u8, |value, digit| {
        let step = digit.checked_sub(b'0').filter(|step| *step < 8)?;
        value.checked_mul(8)?.checked_add(step)
    })
}

#[cfg(target_os = "linux")]
fn host_paths(theirs: &[Mount], own: &[Mount]) -> Vec<Mounted> {
    let mirrored = |mount: &Mount| own.iter().any(|host| host.same_place(mount));
    let cloned = theirs
        .iter()
        .any(|mount| mount.point == Path::new("/") && mirrored(mount));
    theirs
        .iter()
        .filter(|mount| !(cloned && mirrored(mount)))
        .flat_map(|mount| {
            on_host(&mount.device, &mount.root, own)
                .map(|path| Mounted::new(path, mount.writable))
                .into_iter()
                .chain(
                    mount
                        .layers
                        .iter()
                        .map(|layer| Mounted::new(layer.clone(), false)),
                )
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn on_host(device: &str, inner: &Path, own: &[Mount]) -> Option<PathBuf> {
    own.iter()
        .filter(|host| host.device == device)
        .filter_map(|host| Some((host, inner.strip_prefix(&host.root).ok()?)))
        .max_by_key(|&(host, _)| host.root.components().count())
        .map(|(host, rest)| host.point.join(rest))
}

#[cfg(target_os = "linux")]
fn seen_from_host(path: &Path, theirs: &[Mount], own: &[Mount]) -> Option<PathBuf> {
    let mount = theirs
        .iter()
        .filter(|mount| path.starts_with(&mount.point))
        .max_by_key(|mount| mount.point.components().count())?;
    let rest = path.strip_prefix(&mount.point).ok()?;
    on_host(&mount.device, &mount.root.join(rest), own)
}

#[cfg(target_os = "linux")]
fn their_mounts(proc_dir: &Path, own: &OwnMounts<'_>) -> io::Result<Option<Vec<Mount>>> {
    let namespace = fs::read_link(proc_dir.join("ns").join("mnt")).ok();
    if namespace.is_some() && namespace.as_deref() == own.namespace {
        return Ok(None);
    }
    let mountinfo = fs::read_to_string(proc_dir.join("mountinfo"))?;
    Ok(Some(parse_mounts(&mountinfo)))
}

#[cfg(target_os = "linux")]
fn other_mounts(theirs: &[Mount], own: &OwnMounts<'_>) -> Vec<Mounted> {
    host_paths(theirs, own.mounts)
        .into_iter()
        .map(|mounted| Mounted::new(resolved(&mounted.path), mounted.writable))
        .collect()
}

#[cfg(target_os = "linux")]
fn linux_seen(proc_root: &Path, pid: u32, own: &ProcOwner, mounts: &OwnMounts<'_>) -> Option<Seen> {
    let proc_dir = proc_root.join(pid.to_string());
    match linux_paths(&proc_dir) {
        Ok(None) => None,
        Ok(Some(paths)) => Some(match their_mounts(&proc_dir, mounts) {
            Ok(None) => Seen::Paths(paths),
            Ok(Some(theirs)) => {
                let mut found: Vec<PathBuf> = paths
                    .into_iter()
                    .map(|path| {
                        seen_from_host(&path, &theirs, mounts.mounts)
                            .map_or(path, |host| resolved(&host))
                    })
                    .collect();
                found.extend(
                    other_mounts(&theirs, mounts)
                        .into_iter()
                        .map(|mounted| mounted.path),
                );
                Seen::Paths(found)
            }
            Err(error) if error.kind() == ErrorKind::NotFound => return None,
            Err(_) => Seen::Unknown,
        }),
        Err(error) => {
            let target = ProcOwner::read(&proc_dir);
            match linux_fault(error.kind(), target.as_ref(), own) {
                Fault::Skip => None,
                Fault::Anywhere => Some(Seen::Unknown),
                Fault::Foreign => {
                    let uid = target?.uid;
                    let read = fs::read_to_string(proc_dir.join("status"))
                        .map(|status| parse_groups(&status));
                    match read.and_then(|ids| Ok((ids, their_mounts(&proc_dir, mounts)?))) {
                        Ok((ids, theirs)) => {
                            let found = theirs
                                .map(|seen| other_mounts(&seen, mounts))
                                .unwrap_or_default();
                            Some(Seen::Foreign(Foreign::new(uid, ids, found)))
                        }
                        Err(failure) if failure.kind() == ErrorKind::NotFound => None,
                        Err(_) => Some(Seen::Unknown),
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn parse_groups(status: &str) -> Vec<u32> {
    let field = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .unwrap_or_default()
    };
    field("Gid:")
        .split_whitespace()
        .nth(1)
        .into_iter()
        .chain(field("Groups:").split_whitespace())
        .filter_map(|group| group.parse().ok())
        .collect()
}

#[cfg(target_os = "linux")]
fn parse_real_uid(status: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

#[cfg(target_os = "linux")]
fn parse_cap_prm(status: &str) -> Option<u64> {
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("CapPrm:"))?;
    u64::from_str_radix(line.trim(), 16).ok()
}

#[cfg(target_os = "linux")]
fn linux_paths(proc_dir: &Path) -> io::Result<Option<Vec<PathBuf>>> {
    if fs::read_to_string(proc_dir.join("comm"))?.trim() == "git" {
        return Ok(None);
    }
    match task_paths(proc_dir) {
        Err(error) if error.kind() == ErrorKind::NotFound => thread_paths(proc_dir).map(Some),
        found => found.map(Some),
    }
}

#[cfg(target_os = "linux")]
fn thread_paths(proc_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for task in fs::read_dir(proc_dir.join("task"))? {
        match task_paths(&task?.path()) {
            Ok(found) => paths.extend(found),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    if paths.is_empty() {
        return Err(ErrorKind::NotFound.into());
    }
    Ok(paths)
}

#[cfg(target_os = "linux")]
fn task_paths(task_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = vec![fs::read_link(task_dir.join("cwd"))?];
    for fd in fs::read_dir(task_dir.join("fd"))? {
        match fs::read_link(fd?.path()) {
            Ok(path) => paths.push(path),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    let maps = fs::read_to_string(task_dir.join("maps"))?;
    paths.extend(maps.lines().filter_map(mapped_path));
    Ok(paths)
}

#[cfg(target_os = "linux")]
fn linux_fault(kind: ErrorKind, owner: Option<&ProcOwner>, own: &ProcOwner) -> Fault {
    let Some(target) = owner else {
        return Fault::Skip;
    };
    if kind == ErrorKind::NotFound {
        return Fault::Skip;
    }
    if kind != ErrorKind::PermissionDenied {
        return Fault::Anywhere;
    }
    if !target.same_user(own) {
        Fault::Foreign
    } else if target.uid == own.uid && target.shielded_from(own) {
        Fault::Skip
    } else {
        Fault::Anywhere
    }
}

#[cfg(target_os = "linux")]
fn mapped_path(line: &str) -> Option<PathBuf> {
    let path = line.splitn(6, char::is_whitespace).nth(5)?.trim_start();
    path.starts_with('/').then(|| PathBuf::from(path))
}

#[cfg(target_os = "macos")]
fn scan() -> Processes {
    let Some(pids) = all_pids() else {
        return Processes::unknown();
    };
    let caller = process::id();
    let parent = |pid: u32| parent_and_name(i32::try_from(pid).ok()?).map(|(ppid, _)| ppid);
    let ancestors: Vec<u32> = lineage(caller, parent).skip(1).collect();
    let found = pids.into_iter().filter_map(|pid| {
        let number = u32::try_from(pid).ok().filter(|number| *number != caller)?;
        if parent_and_name(pid).is_some_and(|(_, name)| name == "git") {
            return None;
        }
        match open_paths(pid) {
            Ok(paths) => Some((number, Seen::Paths(paths))),
            Err(Unread::Foreign { gid, uid }) => Some((
                number,
                Seen::Foreign(Foreign::new(uid, vec![gid], Vec::new())),
            )),
            Err(Unread::Gone) => None,
            Err(_) => Some((number, Seen::Unknown)),
        }
    });
    by_lineage(found, &ancestors)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
const fn scan() -> Processes {
    Processes::unknown()
}

fn find_bazel() -> Option<PathBuf> {
    lookup::find_in(
        &env::var_os("PATH")?,
        &["bazel", "bazelisk", "bazel.exe", "bazelisk.exe"],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remember_roots_keeps_custom_roots_until_they_are_gone() {
        let dir = dx_test_scratch::scratch("dx-worktree-host-").expect("dir");
        let root = dx_path::without_verbatim(&fs::canonicalize(dir.path()).expect("canonical"));
        let file = root.join("roots");
        let default = root.join("default");
        let custom = root.join("custom");
        let user_root = root.join("user");
        let nested = root.join("nested");
        for made in [&default, &custom, &user_root, &nested.join("out")] {
            fs::create_dir_all(made).expect("root");
        }
        let servers = [
            Server::new(1, 0, None, Some(default.join("abc")), None),
            Server::new(2, 0, None, Some(custom.join("base")), None),
            Server::new(
                3,
                0,
                None,
                Some(user_root.join("abc")),
                Some(user_root.clone()),
            ),
            Server::new(4, 0, None, Some(nested.join("out").join("b")), None),
        ];
        let known = [default];
        let found = remember_roots(&file, &known, &servers, Some(&nested));
        assert_eq!(found, [custom.clone(), user_root.clone()]);
        assert_eq!(remember_roots(&file, &known, &[], Some(&nested)), found);
        fs::remove_dir(&custom).expect("gone");
        assert_eq!(
            remember_roots(&file, &known, &[], None),
            std::slice::from_ref(&user_root)
        );
        assert_eq!(
            fs::read_to_string(&file).expect("file"),
            format!("{}\n", user_root.display())
        );
    }
    use core::cell::Cell;
    use core::slice;
    use std::fs::File;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    use std::process;
    use std::process::Command;
    fn rooted(path: &str) -> PathBuf {
        resolved(&Path::new("/").join(path.trim_start_matches('/')))
    }

    #[test]
    fn default_output_roots_follow_the_user_cache_dir() {
        let roots = |pairs: &'static [(&'static str, &'static str)]| {
            default_output_roots(
                &|name| {
                    pairs
                        .iter()
                        .find(|&&(key, _)| key == name)
                        .map(|&(_, value)| value.to_owned())
                },
                Os::host(),
            )
        };
        let paths = |items: &[&str]| items.iter().map(PathBuf::from).collect::<Vec<_>>();
        let home_root: &[&str] = if Os::host() == Os::Windows {
            &["/h/_bazel_u"]
        } else {
            &[]
        };
        let with_home = |mut head: Vec<&'static str>| {
            head.extend_from_slice(home_root);
            head.push("/private/var/tmp/_bazel_u");
            paths(&head)
        };
        assert_eq!(
            roots(&[("USER", "u"), ("XDG_CACHE_HOME", "/x"), ("HOME", "/h")]),
            with_home(vec!["/x/bazel/_bazel_u"])
        );
        assert_eq!(
            roots(&[("USER", "u"), ("HOME", "/h")])[0],
            PathBuf::from("/h/.cache/bazel/_bazel_u")
        );
        assert_eq!(
            roots(&[("USER", "u")]),
            paths(&["/private/var/tmp/_bazel_u"])
        );
    }

    #[test]
    fn server_from_reads_a_windows_command_line() {
        let line = r"C:\jdk\bin\java.exe -jar C:\i\A-server.jar --output_base=C:\x --workspace_directory=C:\w";
        let server = server_from(9, 5, line, Os::Windows).expect("server");
        assert_eq!(server.pid, 9);
        assert_eq!(server.rss_bytes, 5);
        assert_eq!(server.workspace, Some(PathBuf::from(r"C:\w")));
        assert_eq!(server.output_base, Some(PathBuf::from(r"C:\x")));
        assert!(server_from(9, 5, r"C:\other.exe", Os::Windows).is_none());
    }

    #[test]
    fn the_last_heap_flag_before_the_jar_is_the_ceiling() {
        let ceiling = |line: &str| {
            server_from(1, 0, line, Os::host())
                .expect("server")
                .heap_ceiling
        };
        for (line, want) in [
            (
                "bazel(a) -Xmx2g -Xms1g -Xmx512m -jar /i/A-server.jar -Xmx9g",
                Some(Heap::Bytes(512 << 20i32)),
            ),
            (
                "bazel(a) -XX:MaxRAMPercentage=50 -Xmx8G -XX:MaxRAMPercentage=25 -jar /i/A-server.jar",
                Some(Heap::Bytes(8 << 30i32)),
            ),
            (
                "bazel(a) -XX:MaxRAMPercentage=62.5 -Xmxjunk -jar /i/A-server.jar",
                Some(Heap::RamPercent(62)),
            ),
            (
                "bazel(a) -Xmx1t -Xmx4096 -Xmx64k -jar /i/A-server.jar",
                Some(Heap::Bytes(64 << 10i32)),
            ),
            (
                "bazel(a) -Xmx -XX:MaxRAMPercentage=101 -jar /i/A-server.jar",
                None,
            ),
            ("bazel(a) -jar /i/A-server.jar --host_jvm_args=-Xmx2g", None),
        ] {
            assert_eq!(ceiling(line), want, "{line}");
        }
    }

    #[test]
    fn a_windows_command_line_names_its_heap_ceiling() {
        let line = r#"C:\jdk\bin\java.exe "-Xmx3g" -XX:MaxRAMPercentage=40 -jar C:\i\A-server.jar --output_base=C:\x"#;
        assert_eq!(
            heap_ceiling(&windows_args(line)),
            Some(Heap::Bytes(3 << 30i32))
        );
        let server = server_from(
            9,
            5,
            r"C:\jdk\bin\java.exe -Xmx6g -jar C:\i\A-server.jar",
            Os::Windows,
        )
        .expect("server");
        assert_eq!(server.heap_ceiling, Some(Heap::Bytes(6 << 30i32)));
    }

    #[test]
    fn a_busy_server_holds_its_ceiling_and_an_idle_one_its_footprint() {
        const GIB: u64 = 1 << 30i32;
        let mut server = Server::new(1, GIB, None, None, None);
        assert_eq!(hold(&server, 32 * GIB, Some(false), 3 * GIB), 8 * GIB);
        assert_eq!(hold(&server, 32 * GIB, None, 3 * GIB), 8 * GIB);
        assert_eq!(hold(&server, 32 * GIB, Some(true), 3 * GIB), 3 * GIB);
        server.heap_ceiling = Some(Heap::RamPercent(50));
        assert_eq!(hold(&server, 32 * GIB, Some(false), 3 * GIB), 16 * GIB);
        server.heap_ceiling = Some(Heap::Bytes(6 * GIB));
        assert_eq!(hold(&server, 32 * GIB, Some(false), 3 * GIB), 6 * GIB);
        assert_eq!(hold(&server, 32 * GIB, Some(true), 7 * GIB), 7 * GIB);
    }

    #[test]
    fn a_server_rooted_where_the_nested_harness_puts_it_is_nested() {
        let rooted = |root: &str| Server::new(1, 0, None, None, Some(PathBuf::from(root)));
        for root in [
            "/home/u/.cache/bazel/_bazel_u/abc/execroot/_main/_tmp/f00/nested/u",
            "/tmp/t/nested/u",
            r"C:\n1a2b3c\u",
            r"\\?\D:\nABCDEF\u",
        ] {
            assert!(nested(&rooted(root)), "{root}");
        }
        for root in [
            "/home/u/.cache/bazel/_bazel_u",
            "/home/u/.cache/bazel/_bazel_u/abc/execroot/_main/_tmp/f00/root/u",
            "/tmp/t/nested/u/x",
            r"C:\n1a2b3c\v",
            r"C:\n1a2b3\u",
            r"C:\x\n1a2b3c\u",
            r"C:\m1a2b3c\u",
        ] {
            assert!(!nested(&rooted(root)), "{root}");
        }
        assert!(!nested(&Server::new(1, 0, None, None, None)));
    }

    #[test]
    fn windows_command_lines_keep_quoted_paths_with_spaces() {
        let line = r#"C:\jdk\bin\java.exe -jar C:\i\A-server.jar "--output_base=C:\Users\John Smith\base" --workspace_directory="C:\my repo\w" --output_user_root=C:\root"#;
        assert_eq!(
            windows_flag_value(line, "--output_base"),
            Some(PathBuf::from(r"C:\Users\John Smith\base"))
        );
        assert_eq!(
            windows_flag_value(line, "--workspace_directory"),
            Some(PathBuf::from(r"C:\my repo\w"))
        );
        assert_eq!(
            windows_flag_value(line, "--output_user_root"),
            Some(PathBuf::from(r"C:\root"))
        );
        assert_eq!(windows_flag_value(line, "--missing"), None);
    }

    #[test]
    fn windows_args_follow_the_c_runtime_quoting_rules() {
        assert_eq!(
            windows_args(r#""C:\Program Files\java.exe" -a "b c" d\"e "f\\" g\\\"h"#),
            vec![
                r"C:\Program Files\java.exe",
                "-a",
                "b c",
                "d\"e",
                r"f\",
                "g\\\"h",
            ]
        );
    }

    #[test]
    fn a_writable_mount_of_the_whole_home_does_not_hold_every_slot() {
        let slot = &rooted("/home/me/.cache/dx/worktrees/rules_dx/3");
        let home = &rooted("/home/me");
        let seen = |mounted: &str| {
            vec![Seen::Foreign(Foreign::new(
                0,
                Vec::new(),
                vec![Mounted::new(rooted(mounted), true)],
            ))]
        };
        let verdict = |mounted: &str| verdict_at(seen(mounted).iter(), slot, Some(home));
        assert_eq!(verdict("/home"), Some(false));
        assert_eq!(verdict("/home/me"), Some(false));
        assert_eq!(verdict("/home/me/.cache/dx/worktrees/rules_dx"), Some(true));
        assert_eq!(
            verdict("/home/me/.cache/dx/worktrees/rules_dx/3"),
            Some(true)
        );
    }

    #[test]
    fn an_unreadable_process_means_the_scan_cannot_tell() {
        let root = &rooted("/pool/3");
        let inside = || Seen::Paths(vec![rooted("/pool/3/src/a.rs")]);
        let outside = || Seen::Paths(vec![rooted("/pool/30")]);
        let verdict = |seen: Vec<Seen>| Processes::known(seen).inside(root);
        assert_eq!(verdict(vec![outside()]), Some(false));
        assert_eq!(verdict(vec![outside(), Seen::Unknown]), None);
        assert_eq!(verdict(vec![Seen::Unknown, inside()]), Some(true));
        assert_eq!(verdict(Vec::new()), Some(false));
        assert_eq!(Processes::unknown().inside(root), None);
        assert_eq!(Processes::unknown().inside_besides_ancestors(root), None);
    }

    #[test]
    fn only_the_besides_ancestors_question_leaves_out_ancestors() {
        let root = &rooted("/pool/3");
        let shell = Processes::known(Vec::new())
            .with_ancestors(vec![Seen::Paths(vec![rooted("/pool/3/src")])]);
        assert_eq!(shell.inside(root), Some(true));
        assert_eq!(shell.inside_besides_ancestors(root), Some(false));
        let unreadable = Processes::known(Vec::new()).with_ancestors(vec![Seen::Unknown]);
        assert_eq!(unreadable.inside(root), None);
        assert_eq!(unreadable.inside_besides_ancestors(root), Some(false));
    }

    #[test]
    fn paths_compare_across_separators_and_trailing_slashes() {
        assert!(same_path(Path::new("/a/b/"), Path::new("/a/b")));
        assert!(same_path(Path::new("C:\\a\\b"), Path::new("C:/a/b")));
        assert!(!same_path(Path::new("/a/b"), Path::new("/a/c")));
        assert!(same_path(Path::new("\\\\?\\C:\\a\\b"), Path::new("C:/a/b")));
        assert_eq!(
            normalize(Path::new("\\\\?\\UNC\\srv\\s\\x"), Os::host()),
            normalize(Path::new("//srv/s/x"), Os::host())
        );
    }

    #[test]
    fn normalize_folds_case_only_on_windows() {
        let path = Path::new("/A/B/");
        assert_eq!(normalize(path, Os::Windows), "/a/b");
        assert_eq!(normalize(path, Os::Linux), "/A/B");
        assert_eq!(normalize(path, Os::Macos), "/A/B");
    }

    #[test]
    fn server_from_tokenizes_per_os() {
        let line = r#"java "-Xmx3g" -jar /i/A-server.jar --output_base=/x"#;
        let windows = server_from(1, 0, line, Os::Windows).expect("server");
        assert_eq!(windows.heap_ceiling, Some(Heap::Bytes(3 << 30i32)));
        let unix = server_from(1, 0, line, Os::Linux).expect("server");
        assert_eq!(unix.heap_ceiling, None);
    }

    #[test]
    fn output_roots_add_the_home_root_only_on_windows() {
        let env = |name: &str| match name {
            "USER" => Some("u".to_owned()),
            "HOME" | "USERPROFILE" => Some("/h".to_owned()),
            _ => None,
        };
        let home = PathBuf::from("/h/_bazel_u");
        assert!(default_output_roots(&env, Os::Windows).contains(&home));
        assert!(!default_output_roots(&env, Os::Linux).contains(&home));
        assert!(!default_output_roots(&env, Os::Macos).contains(&home));
    }

    #[test]
    fn paths_compare_through_symlinks_even_when_the_tail_is_gone() {
        let scratch = dx_test_scratch::scratch("dx-wt-links-").unwrap();
        let real = scratch.path().join("real");
        let link = scratch.path().join("link");
        fs::create_dir_all(real.join("x")).expect("real");
        dx_testing::link_dir(&real, &link).expect("link");
        assert!(same_path(&link.join("x"), &real.join("x")));
        fs::remove_dir(real.join("x")).expect("remove");
        assert!(same_path(&link.join("x"), &real.join("x")));
        assert!(same_path(&link.join("x").join("y"), &real.join("x/y")));
        assert!(!same_path(&link.join("x"), &real.join("y")));
        assert!(same_path(Path::new("/gone/a/b"), Path::new("/gone/a/b/")));
        assert!(!same_path(Path::new("/gone/a/b"), Path::new("/gone/a/c")));
    }

    #[test]
    fn output_bases_are_found_by_their_workspace_marker() {
        let scratch = dx_test_scratch::scratch("dx-wt-bases-").unwrap();
        let root = scratch.path().join("root");
        fs::create_dir_all(root.join("install")).expect("install");
        fs::create_dir_all(root.join("aaa")).expect("base");
        fs::write(root.join("aaa").join("DO_NOT_BUILD_HERE"), "/gone/ws\n").expect("marker");
        fs::write(root.join("aaa").join("lock"), "").expect("lock");
        let bases = scan_output_bases(&[root.clone(), root.clone(), scratch.path().join("none")]);
        assert_eq!(
            bases,
            vec![OutputBase {
                dir: root.join("aaa"),
                workspace: PathBuf::from("/gone/ws"),
            }]
        );
    }

    #[test]
    fn a_marker_without_lock_or_execroot_is_not_an_output_base() {
        let scratch = dx_test_scratch::scratch("dx-wt-shape-").unwrap();
        let root = scratch.path().join("root");
        for name in ["bare", "built"] {
            fs::create_dir_all(root.join(name)).expect("dir");
            fs::write(root.join(name).join("DO_NOT_BUILD_HERE"), "/gone/ws\n").expect("marker");
        }
        fs::create_dir_all(root.join("built").join("execroot")).expect("execroot");
        let found: Vec<PathBuf> = find_output_bases(slice::from_ref(&root), 2)
            .into_iter()
            .map(|base| base.dir)
            .collect();
        assert_eq!(found, vec![root.join("built")]);
    }

    #[test]
    fn walked_size_counts_files_and_skips_symlink_targets() {
        let scratch = dx_test_scratch::scratch("dx-wt-size-").unwrap();
        let dir = scratch.path().join("d");
        fs::create_dir_all(dir.join("sub")).expect("dirs");
        fs::write(dir.join("a"), vec![0u8; 100]).expect("a");
        fs::write(dir.join("sub").join("b"), vec![0u8; 50]).expect("b");
        assert!(walk_bytes(&dir, &|| None) >= 150);
        assert_eq!(walk_bytes(&dir.join("missing"), &|| None), 0);
    }

    #[test]
    fn walk_bytes_returns_early_when_stopped() {
        let scratch = dx_test_scratch::scratch("dx-wt-stop-walk-").unwrap();
        let dir = scratch.path().join("d");
        for sub in ["one", "two"] {
            fs::create_dir_all(dir.join(sub)).expect("dir");
            fs::write(dir.join(sub).join("f"), vec![0u8; 100]).expect("file");
        }
        let calls = Cell::new(0u32);
        let stop = || {
            calls.set(calls.get().saturating_add(1u32));
            (calls.get() > 1u32).then_some(15i32)
        };
        let full = walk_bytes(&dir, &|| None);
        assert_eq!(full, 200);
        assert!(walk_bytes(&dir, &stop) < full);
    }

    fn aged(path: &Path, secs: u64) {
        let file = File::options().write(true).open(path).expect("open");
        file.set_modified(
            time::UNIX_EPOCH
                .checked_add(Duration::from_secs(secs))
                .expect("time"),
        )
        .expect("set time");
    }

    fn download(root: &Path, key: &str, files: &[(&str, u64)]) -> PathBuf {
        let dir = download_store(root).join("sha256").join(key);
        fs::create_dir_all(&dir).expect("entry");
        for &(name, secs) in files {
            fs::write(dir.join(name), vec![0u8; 10]).expect("file");
            aged(&dir.join(name), secs);
        }
        dir
    }

    #[test]
    fn downloads_are_found_with_their_newest_file_time() {
        let scratch = dx_test_scratch::scratch("dx-wt-downloads-").unwrap();
        let root = scratch.path().join("root");
        let old = download(&root, "aaa", &[("file", 100)]);
        let reading = download(&root, "bbb", &[("file", 100), ("id-x", 500)]);
        let writing = download(&root, "ccc", &[("file", 100), ("tmp-1", 900)]);
        fs::create_dir_all(download_store(&root).join("sha256").join("empty")).expect("dir");
        let found = scan_downloads(
            &[root.clone(), root.clone(), scratch.path().join("none")],
            &|| None,
        );
        let cache = download_store(&root);
        assert_eq!(
            found,
            vec![
                Download {
                    dir: old,
                    cache: cache.clone(),
                    used: 100,
                    bytes: 10,
                },
                Download {
                    dir: reading.clone(),
                    cache: cache.clone(),
                    used: 500,
                    bytes: 20,
                },
                Download {
                    dir: writing,
                    cache,
                    used: 900,
                    bytes: 20,
                },
            ]
        );
        aged(&reading.join("file"), 700);
        assert_eq!(download_used(&reading), Some(700));
        assert_eq!(download_used(&reading.join("gone")), None);
    }

    #[test]
    fn a_root_without_a_repository_cache_has_no_downloads() {
        let scratch = dx_test_scratch::scratch("dx-wt-no-downloads-").unwrap();
        let root = scratch.path().join("root");
        fs::create_dir_all(root.join("cache").join("repos").join("v1").join("contents"))
            .expect("contents");
        assert_eq!(scan_downloads(&[root], &|| None), Vec::<Download>::new());
    }

    #[test]
    fn scan_downloads_stops_when_the_stop_probe_fires() {
        let scratch = dx_test_scratch::scratch("dx-wt-stop-downloads-").unwrap();
        let root = scratch.path().join("root");
        let _unused3 = download(&root, "aaa", &[("file", 100)]);
        let _unused4 = download(&root, "bbb", &[("file", 100)]);
        assert_eq!(scan_downloads(slice::from_ref(&root), &|| None).len(), 2);
        assert_eq!(
            scan_downloads(&[root], &|| Some(15i32)),
            Vec::<Download>::new()
        );
    }

    #[test]
    fn the_workspace_shutdown_never_waits_for_a_lock_and_keeps_the_server_detachable() {
        let spec = shutdown_spec(Path::new("/bin/bazel"), &["--nohome_rc"], Path::new("/w"));
        assert_eq!(
            spec.argv,
            [
                "/bin/bazel",
                "--nohome_rc",
                "--noblock_for_lock",
                "shutdown"
            ]
        );
        assert_eq!(spec.timeout, SHUTDOWN_TIMEOUT);
        assert_eq!(spec.cwd, Path::new("/w"));
        assert!(matches!(spec.descendants, Descendants::Detachable));
    }

    #[test]
    fn shutdown_targets_the_servers_own_base_and_never_waits_for_its_lock() {
        let server = Server {
            pid: 7,
            rss_bytes: 0,
            workspace: Some(PathBuf::from("/w")),
            output_base: Some(PathBuf::from("/r/abc")),
            output_user_root: Some(PathBuf::from("/r")),
            heap_ceiling: None,
            install_base: None,
        };
        let argv = shutdown_argv(Path::new("/bin/bazel"), &["--nohome_rc"], &server).expect("argv");
        let texts: Vec<String> = argv
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            texts,
            [
                "/bin/bazel",
                "--nohome_rc",
                "--output_user_root=/r",
                "--output_base=/r/abc",
                "--noblock_for_lock",
                "shutdown",
            ]
        );
        let no_base = Server {
            output_base: None,
            ..server.clone()
        };
        assert!(shutdown_argv(Path::new("/bin/bazel"), &[], &no_base).is_none());
        let no_root = Server {
            output_user_root: None,
            install_base: None,
            ..server
        };
        assert!(shutdown_argv(Path::new("/bin/bazel"), &[], &no_root).is_none());
    }

    #[test]
    fn a_missing_lock_file_is_unknown_and_use_follows_the_newest_file() {
        let scratch = dx_test_scratch::scratch("dx-wt-used-").unwrap();
        let base = scratch.path().join("base");
        fs::create_dir_all(&base).expect("base");
        assert_eq!(output_base_idle(&base), None);
        assert_eq!(output_base_used(&base), None);
        fs::write(base.join("lock"), "").expect("lock");
        fs::write(base.join("command.log"), "").expect("log");
        aged(&base.join("lock"), 100);
        aged(&base.join("command.log"), 300);
        assert_eq!(output_base_used(&base), Some(300));
        let server = Server {
            pid: 1,
            rss_bytes: 0,
            workspace: None,
            output_base: None,
            output_user_root: None,
            heap_ceiling: None,
            install_base: None,
        };
        assert_eq!(SYSTEM.server_idle(&server), None);
        assert_eq!(SYSTEM.server_last_used(&server), None);
    }

    #[test]
    fn this_process_is_alive_and_a_reaped_child_is_not() {
        let host = SYSTEM;
        assert!(host.process_alive(process::id()));
        let mut child = if Os::host() == Os::Windows {
            Command::new("cmd").args(["/C", "exit 0"]).spawn()
        } else {
            Command::new("true").spawn()
        }
        .expect("spawn");
        let pid = child.id();
        let _unused5 = child.wait().expect("wait");
        assert!(!host.process_alive(pid));
    }

    fn absolute(path: &str) -> String {
        if Os::host() == Os::Windows {
            format!("C:{path}")
        } else {
            path.to_owned()
        }
    }

    #[test]
    fn rc_output_roots_read_startup_lines_and_imports() {
        let dir = dx_test_scratch::scratch("dx-worktree-host-").expect("dir");
        let (big, other) = (absolute("/mnt/big/bazel"), absolute("/mnt/other"));
        fs::write(
            dir.path().join(".bazelrc"),
            format!(
                "build --foo\nstartup --output_user_root={big} # c\nimport %workspace%/extra.rc\n"
            ),
        )
        .expect("rc");
        fs::write(
            dir.path().join("extra.rc"),
            format!("startup --output_user_root={other}\n"),
        )
        .expect("extra");
        let mut roots = rc_output_roots(vec![dir.path().join(".bazelrc")], dir.path());
        roots.sort();
        assert_eq!(roots, vec![PathBuf::from(big), PathBuf::from(other)]);
    }

    #[test]
    fn rc_output_roots_join_relative_startup_roots_to_the_workspace() {
        let dir = dx_test_scratch::scratch("dx-worktree-host-").expect("dir");
        fs::write(
            dir.path().join(".bazelrc"),
            "startup --output_user_root=cache/bazel\nstartup --output_user_root=\"cache/other\"\n",
        )
        .expect("rc");
        let roots = rc_output_roots(vec![dir.path().join(".bazelrc")], dir.path());
        assert_eq!(
            roots,
            vec![
                dir.path().join("cache/bazel"),
                dir.path().join("cache/other")
            ]
        );
    }

    #[test]
    fn rc_output_roots_keep_quoted_paths_with_spaces() {
        let dir = dx_test_scratch::scratch("dx-worktree-host-").expect("dir");
        let (mine, other) = (absolute("/tmp/my cache"), absolute("/tmp/other cache"));
        fs::write(
            dir.path().join(".bazelrc"),
            format!("startup --output_user_root=\"{mine}\"\nimport \"%workspace%/my rc\"\n"),
        )
        .expect("rc");
        fs::write(
            dir.path().join("my rc"),
            format!("startup --output_user_root \"{other}\" # note\n"),
        )
        .expect("extra");
        let mut roots = rc_output_roots(vec![dir.path().join(".bazelrc")], dir.path());
        roots.sort();
        assert_eq!(roots, vec![PathBuf::from(mine), PathBuf::from(other)]);
    }

    #[cfg(unix)]
    mod unix {
        use super::*;

        #[test]
        fn servers_are_read_from_ps_lines_with_paths_that_hold_spaces() {
            let text = "  10 2048 /usr/bin/other --workspace_directory=/x\n\
     4242 1024 bazel(app) -Xmx4g -jar /i/A-server.jar --max_idle_secs=300 --output_user_root=/home/u/.cache/bazel/_bazel_u --output_base=/home/u/.cache/bazel/_bazel_u/abc --workspace_directory=/home/u/my repo/slot --default_system_javabase=/jdk\n\
     77 notanumber bazel(app) A-server.jar\n";
            let servers = parse_servers(text);
            assert_eq!(servers.len(), 1);
            assert_eq!(servers[0].pid, 4242);
            assert_eq!(servers[0].rss_bytes, 1024 * 1024);
            assert_eq!(
                servers[0].workspace,
                Some(PathBuf::from("/home/u/my repo/slot"))
            );
            assert_eq!(
                servers[0].output_base,
                Some(PathBuf::from("/home/u/.cache/bazel/_bazel_u/abc"))
            );
            assert_eq!(
                servers[0].output_user_root,
                Some(PathBuf::from("/home/u/.cache/bazel/_bazel_u"))
            );
        }

        #[test]
        fn another_users_process_counts_when_it_mounts_or_may_enter_the_directory() {
            use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
            let scratch = dx_test_scratch::scratch("dx-wt-foreign-").unwrap();
            let slot = resolved(&scratch.path().join("pool/3"));
            fs::create_dir_all(&slot).expect("slot");
            let meta = fs::metadata(&slot).expect("meta");
            let owner = meta.uid();
            let stranger = owner + 1;
            let verdict =
                |foreign: Foreign| Processes::known(vec![Seen::Foreign(foreign)]).inside(&slot);
            let mounting = |uid: u32| {
                Foreign::new(uid, Vec::new(), vec![Mounted::new(slot.join("src"), false)])
            };
            let plain = |uid: u32, groups: Vec<u32>| Foreign::new(uid, groups, Vec::new());
            fs::set_permissions(&slot, fs::Permissions::from_mode(0o700)).expect("private");
            assert_eq!(verdict(mounting(0)), Some(true));
            assert_eq!(verdict(mounting(stranger)), Some(true));
            assert_eq!(verdict(plain(0, Vec::new())), Some(false));
            assert_eq!(verdict(plain(stranger, vec![meta.gid()])), Some(false));
            assert_eq!(verdict(plain(owner, Vec::new())), None);
            fs::set_permissions(&slot, fs::Permissions::from_mode(0o710)).expect("group");
            assert_eq!(verdict(plain(stranger, Vec::new())), Some(false));
            fs::set_permissions(&slot, fs::Permissions::from_mode(0o600)).expect("closed");
            assert_eq!(verdict(plain(owner, Vec::new())), Some(false));
            assert_eq!(
                verdict(Foreign::new(
                    0,
                    Vec::new(),
                    vec![Mounted::new(scratch.path().to_path_buf(), true)]
                )),
                Some(true)
            );
            assert_eq!(
                verdict(Foreign::new(
                    0,
                    Vec::new(),
                    vec![Mounted::new(scratch.path().to_path_buf(), false)]
                )),
                Some(false)
            );
            assert_eq!(
                verdict(Foreign::new(
                    0,
                    Vec::new(),
                    vec![Mounted::new(slot.clone(), false)]
                )),
                Some(true)
            );
            let sibling = slot.with_file_name("30");
            assert_eq!(
                verdict(Foreign::new(
                    0,
                    Vec::new(),
                    vec![
                        Mounted::new(sibling.clone(), true),
                        Mounted::new(sibling.join("src"), true)
                    ]
                )),
                Some(false)
            );
            fs::set_permissions(&slot, fs::Permissions::from_mode(0o755)).expect("restore");
        }

        #[test]
        fn another_user_lets_itself_in_through_the_execute_bit_of_its_class() {
            let owner = (1000, 1000);
            let cases = [
                (0o700, 1000, &[][..], true),
                (0o600, 1000, &[], false),
                (0o710, 2000, &[1000][..], true),
                (0o701, 2000, &[1000][..], false),
                (0o711, 2000, &[], true),
                (0o751, 2000, &[1000][..], true),
                (0o704, 2000, &[], false),
                (0o770, 2000, &[], false),
                (0o755, 2000, &[], true),
            ];
            for (mode, uid, groups, want) in cases {
                assert_eq!(
                    mode_lets_in(mode, owner, uid, groups),
                    want,
                    "{mode:o} {uid}"
                );
            }
        }

        #[test]
        fn du_stops_when_the_stop_probe_fires() {
            let scratch = dx_test_scratch::scratch("dx-wt-stop-du-").unwrap();
            assert_eq!(du_bytes(scratch.path(), &|| Some(15i32)), None);
        }

        #[test]
        fn du_measures_a_tree_when_not_stopped() {
            let scratch = dx_test_scratch::scratch("dx-wt-du-").unwrap();
            fs::write(scratch.path().join("f"), vec![1u8; 64 * 1024]).expect("file");
            assert!(du_bytes(scratch.path(), &|| None).is_some_and(|bytes| bytes > 0));
        }

        #[test]
        fn a_huge_rss_saturates_instead_of_overflowing() {
            let text = "4242 18446744073709551615 bazel(app) -jar /i/A-server.jar --workspace_directory=/x\n";
            let servers = parse_servers(text);
            assert_eq!(servers.len(), 1);
            assert_eq!(servers[0].rss_bytes, u64::MAX);
        }

        #[test]
        fn a_missing_ps_is_unknown_not_empty() {
            let listed = list_servers_with("dx-no-such-ps");
            assert_eq!(listed, None);
        }

        #[test]
        fn rc_output_roots_skip_an_rc_that_links_to_a_device() {
            let dir = dx_test_scratch::scratch("dx-worktree-host-").expect("dir");
            fs::write(
                dir.path().join(".bazelrc"),
                "import %workspace%/zero.rc\nstartup --output_user_root=cache/bazel\n",
            )
            .expect("rc");
            symlink("/dev/zero", dir.path().join("zero.rc")).expect("zero");
            let roots = rc_output_roots(vec![dir.path().join(".bazelrc")], dir.path());
            assert_eq!(roots, vec![dir.path().join("cache/bazel")]);
        }
    }

    #[cfg(target_os = "linux")]
    mod linux {
        use super::*;
        use crate::tests::scan_own_namespace;
        use std::process::Stdio;

        const OWN: ProcOwner = ProcOwner {
            uid: 1000,
            real_uid: Some(1000),
            file_uid: Some(1000),
            permitted: Some(0),
        };

        struct FakeProc {
            root: PathBuf,
        }

        impl FakeProc {
            fn caller(&self, pid: u32, parent: u32, cwd: Option<&Path>) -> PathBuf {
                let dir = self.process(pid, parent, cwd);
                symlink(pid.to_string(), self.root.join("self")).expect("self");
                dir
            }

            fn mount(&self, dir: &Path, options: &str) {
                let mounts = format!(
                    "1 0 8:1 / / rw - ext4 /dev/sda1 rw\n22 1 0:5 / {} rw,nosuid - proc proc {options}\n",
                    self.root.display()
                );
                fs::write(dir.join("mountinfo"), mounts).expect("mountinfo");
            }

            fn process(&self, pid: u32, parent: u32, cwd: Option<&Path>) -> PathBuf {
                let dir = self.root.join(pid.to_string());
                fs::create_dir_all(dir.join("fd")).expect("fds");
                fs::write(dir.join("comm"), "app\n").expect("comm");
                fs::write(dir.join("maps"), "").expect("maps");
                fs::write(dir.join("stat"), format!("{pid} (app) S {parent} 1 1 0\n"))
                    .expect("stat");
                fs::write(
                    dir.join("status"),
                    "Uid:\t1000\t1000\t1000\t1000\nCapPrm:\t0\n",
                )
                .expect("status");
                fs::create_dir_all(dir.join("ns")).expect("ns");
                symlink(INIT_PID_NAMESPACE, dir.join("ns").join("pid")).expect("ns");
                if let Some(target) = cwd {
                    symlink(target, dir.join("cwd")).expect("cwd");
                }
                self.mount(&dir, "rw");
                dir
            }
        }

        #[test]
        fn a_process_working_below_a_directory_is_found() {
            let dir = dx_test_scratch::scratch("dx-worktree-host-").expect("dir");
            let sub = dir.path().join("sub");
            fs::create_dir_all(&sub).expect("sub");
            let scan = || scan_own_namespace(process::id());
            assert_ne!(scan().inside(dir.path()), Some(true));
            let mut child = Command::new("cat")
                .stdin(Stdio::piped())
                .current_dir(&sub)
                .spawn()
                .expect("spawn");
            let found = scan().inside(dir.path());
            child.kill().expect("kill");
            let _unused1 = child.wait().expect("wait");
            assert_eq!(found, Some(true));
            assert_ne!(scan().inside(dir.path()), Some(true));
        }

        #[test]
        fn mounts_outside_the_own_namespace_map_back_to_host_directories() {
            let own = parse_mounts(
                "1 0 259:5 / / rw - ext4 /dev/sda1 rw\n2 1 259:6 / /home rw - ext4 /dev/sda2 rw\n",
            );
            let theirs = parse_mounts(
                "1 0 0:90 / / rw - overlay overlay rw\n\
                 2 1 259:6 /me/wt /workspace rw - ext4 /dev/sda2 rw\n\
                 3 1 259:5 /srv/my\\040dir /data rw - ext4 /dev/sda1 rw\n\
                 4 1 259:6 / /home rw - ext4 /dev/sda2 rw\n",
            );
            assert_eq!(
                host_paths(&theirs, &own),
                vec![
                    Mounted::new(PathBuf::from("/home/me/wt"), true),
                    Mounted::new(PathBuf::from("/srv/my dir"), true),
                    Mounted::new(PathBuf::from("/home"), true)
                ]
            );
            assert_eq!(host_paths(&own, &own), Vec::<Mounted>::new());
            let sandboxed = parse_mounts(
                "1 0 259:5 / / rw - ext4 /dev/sda1 rw\n\
                 2 1 259:6 / /home rw - ext4 /dev/sda2 rw\n\
                 3 1 0:40 / /tmp rw - tmpfs tmpfs rw\n",
            );
            assert_eq!(host_paths(&sandboxed, &own), Vec::<Mounted>::new());
        }

        #[test]
        fn a_container_mount_maps_through_the_host_mount_with_the_longest_root() {
            let own = parse_mounts(
                "1 0 259:5 /@ / rw - btrfs /dev/sda1 rw\n\
                 2 1 259:5 / /mnt/pool rw - btrfs /dev/sda1 rw\n\
                 3 1 259:5 /@home /home rw - btrfs /dev/sda1 rw\n",
            );
            let theirs = parse_mounts(
                "1 0 0:90 / / rw - overlay overlay rw\n\
                 2 1 259:5 /@home/me/wt /workspace rw - btrfs /dev/sda1 rw\n",
            );
            assert_eq!(
                host_paths(&theirs, &own),
                vec![Mounted::new(PathBuf::from("/home/me/wt"), true)]
            );
        }

        #[test]
        fn an_overlay_with_a_layer_inside_the_worktree_holds_it() {
            let own = parse_mounts("1 0 259:5 / / rw - ext4 /dev/sda1 rw\n");
            let worktree = Path::new("/home/me/.cache/dx/worktrees/app/3");
            let verdict = |options: &str| {
                let theirs =
                    parse_mounts(&format!("1 0 0:90 / / rw - overlay overlay rw,{options}\n"));
                Processes::known(vec![Seen::Foreign(Foreign::new(
                    0,
                    Vec::new(),
                    host_paths(&theirs, &own),
                ))])
                .inside(worktree)
            };
            let cases = [
                (
                    "lowerdir=/var/lib/x/l1:/home/me/.cache/dx/worktrees/app/3/out",
                    true,
                ),
                (
                    "lowerdir=/var/lib/x/l1,upperdir=/home/me/.cache/dx/worktrees/app/3/up",
                    true,
                ),
                (
                    "lowerdir=/var/lib/x/l1,upperdir=/var/lib/x/up,workdir=/home/me/.cache/dx/worktrees/app/3/w",
                    true,
                ),
                (
                    "lowerdir=/home/me/.cache/dx/worktrees/app/3/my\\054dir",
                    true,
                ),
                (
                    "lowerdir=/home/me:/var/lib/x/l1,upperdir=/var/lib/x/up,workdir=/var/lib/x/w",
                    false,
                ),
                ("lowerdir=l/ABC:l/DEF,upperdir=/var/lib/x/up", false),
            ];
            for (options, want) in cases {
                assert_eq!(verdict(options), Some(want), "{options}");
            }
        }

        #[test]
        fn a_read_only_bind_of_a_parent_does_not_hold_the_worktree() {
            let own = parse_mounts("1 0 259:5 / / rw,relatime - ext4 /dev/sda1 rw\n");
            let protect_home = parse_mounts(
                "1 0 259:5 / / rw,relatime - ext4 /dev/sda1 rw\n\
                 2 1 259:5 /home /home ro,nosuid,nodev,relatime - ext4 /dev/sda1 rw\n",
            );
            let read_only_fs = parse_mounts(
                "1 0 259:5 / / rw,relatime - ext4 /dev/sda1 rw\n\
                 2 1 259:5 /home /home rw,relatime - ext4 /dev/sda1 ro\n",
            );
            let container = parse_mounts(
                "1 0 0:90 / / rw - overlay overlay rw\n\
                 2 1 259:5 /home /home rw,relatime - ext4 /dev/sda1 rw\n",
            );
            let worktree = Path::new("/home/me/.cache/dx/worktrees/app/3");
            let elsewhere = Path::new("/srv/other-home");
            let verdict = |theirs: &[Mount]| {
                let seen = [Seen::Foreign(Foreign::new(
                    0,
                    Vec::new(),
                    host_paths(theirs, &own),
                ))];
                verdict_at(seen.iter(), worktree, Some(elsewhere))
            };
            assert_eq!(verdict(&protect_home), Some(false));
            assert_eq!(verdict(&read_only_fs), Some(false));
            assert_eq!(verdict(&container), Some(true));
        }

        #[test]
        fn the_groups_are_read_from_the_status_text() {
            let status =
                "Uid:\t1001\t1001\t1001\t1001\nGid:\t1001\t1002\t1002\t1002\nGroups:\t4 27 1001 \n";
            assert_eq!(parse_groups(status), vec![1002, 4, 27, 1001]);
            assert_eq!(parse_groups("Name:\tx\n"), Vec::<u32>::new());
        }

        #[test]
        fn a_denied_process_is_judged_by_its_owner() {
            let denied = ErrorKind::PermissionDenied;
            let foreign = ProcOwner {
                uid: 1001,
                real_uid: Some(1001),
                file_uid: Some(1001),
                ..OWN
            };
            let non_dumpable = ProcOwner {
                file_uid: Some(0),
                ..OWN
            };
            let more_capable = ProcOwner {
                permitted: Some(1u64 << 35u32),
                ..OWN
            };
            let unreadable_status = ProcOwner {
                file_uid: None,
                permitted: None,
                ..OWN
            };
            let sudo = ProcOwner {
                uid: 0,
                real_uid: Some(1000),
                file_uid: Some(0),
                permitted: Some(u64::MAX),
            };
            let root_owned = ProcOwner {
                real_uid: Some(0),
                ..sudo
            };
            let cases = [
                (denied, Some(&OWN), &OWN, Fault::Anywhere),
                (denied, Some(&unreadable_status), &OWN, Fault::Anywhere),
                (denied, Some(&foreign), &OWN, Fault::Foreign),
                (denied, Some(&non_dumpable), &OWN, Fault::Skip),
                (denied, Some(&more_capable), &OWN, Fault::Skip),
                (denied, Some(&more_capable), &more_capable, Fault::Anywhere),
                (denied, Some(&sudo), &OWN, Fault::Anywhere),
                (denied, Some(&root_owned), &OWN, Fault::Foreign),
                (ErrorKind::NotFound, Some(&OWN), &OWN, Fault::Skip),
                (ErrorKind::Other, Some(&OWN), &OWN, Fault::Anywhere),
                (ErrorKind::Other, None, &OWN, Fault::Skip),
            ];
            for (kind, target, own, want) in cases {
                assert_eq!(linux_fault(kind, target, own), want, "{kind:?} {target:?}");
            }
        }

        #[test]
        fn the_scan_leaves_out_the_caller_and_sets_its_ancestors_apart() {
            let scratch = dx_test_scratch::scratch("dx-wt-lineage-").unwrap();
            let released = scratch.path().join("pool/3");
            let other = scratch.path().join("pool/4");
            fs::create_dir_all(&released).expect("released");
            fs::create_dir_all(&other).expect("other");
            let proc = FakeProc {
                root: scratch.path().join("proc"),
            };
            let _init = proc.process(1, 0, Some(Path::new("/")));
            let _shell = proc.process(50, 1, Some(&released));
            let _dx = proc.caller(100, 50, Some(&other));
            let _neighbour = proc.process(200, 1, Some(&other.join("src")));
            let scan = linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref());
            assert_eq!(scan.inside_besides_ancestors(&released), Some(false));
            assert_eq!(scan.inside(&released), Some(true));
            assert_eq!(scan.inside(&other), Some(true));
            fs::remove_dir_all(proc.root.join("200")).expect("neighbour exits");
            assert_eq!(
                linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&other),
                Some(false)
            );
            let _child = proc.process(101, 100, Some(&released));
            let with_child = linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref());
            assert_eq!(with_child.inside_besides_ancestors(&released), Some(true));
        }

        #[test]
        fn a_mount_through_a_symlink_counts_where_the_link_points() {
            let scratch = dx_test_scratch::scratch("dx-wt-mountlink-").unwrap();
            let slot = resolved(&scratch.path().join("pool/3"));
            fs::create_dir_all(slot.join("src")).expect("slot");
            let link = scratch.path().join("alias");
            symlink(&slot, &link).expect("alias");
            let proc = FakeProc {
                root: scratch.path().join("proc"),
            };
            let _init = proc.process(1, 0, Some(Path::new("/")));
            let _dx = proc.caller(100, 1, Some(Path::new("/")));
            let container = proc.process(200, 1, Some(Path::new("/")));
            fs::write(
                container.join("mountinfo"),
                format!(
                    "1 0 0:90 / / rw - overlay overlay rw\n2 1 8:1 {} /work rw - ext4 /dev/sda1 rw\n",
                    link.join("src").display()
                ),
            )
            .expect("container mounts");
            assert_eq!(
                linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&slot),
                Some(true)
            );
        }

        #[test]
        fn an_own_process_in_another_mount_namespace_counts_where_its_paths_lead_on_the_host() {
            let scratch = dx_test_scratch::scratch("dx-wt-ownns-").unwrap();
            let slot = resolved(&scratch.path().join("pool/3"));
            fs::create_dir_all(slot.join("src")).expect("slot");
            let proc = FakeProc {
                root: scratch.path().join("proc"),
            };
            let _init = proc.process(1, 0, Some(Path::new("/")));
            let _dx = proc.caller(100, 1, Some(Path::new("/")));
            let pool = scratch.path().join("pool");
            let cases = [
                (
                    "/src/3/src",
                    format!("2 1 8:1 {} /src rw - ext4 /dev/sda1 rw\n", pool.display()),
                    true,
                ),
                (
                    "/src/30",
                    format!("2 1 8:1 {} /src rw - ext4 /dev/sda1 rw\n", pool.display()),
                    false,
                ),
                (
                    "/",
                    format!(
                        "2 1 8:1 {0} {0} rw - ext4 /dev/sda1 rw\n",
                        scratch.path().display()
                    ),
                    false,
                ),
            ];
            for (cwd, binds, want) in cases {
                let container = proc.process(200, 1, Some(Path::new(cwd)));
                fs::write(
                    container.join("mountinfo"),
                    format!("1 0 0:90 / / rw - overlay overlay rw\n{binds}"),
                )
                .expect("container mounts");
                assert_eq!(
                    linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&slot),
                    Some(want),
                    "{cwd}"
                );
                fs::remove_dir_all(&container).expect("exit");
            }
        }

        #[test]
        fn a_scan_from_inside_a_pid_namespace_cannot_tell() {
            let scratch = dx_test_scratch::scratch("dx-wt-pidns-").unwrap();
            let free = scratch.path().join("pool/3");
            fs::create_dir_all(&free).expect("free");
            let proc = FakeProc {
                root: scratch.path().join("proc"),
            };
            let _init = proc.process(1, 0, Some(Path::new("/")));
            let dx = proc.caller(100, 1, Some(Path::new("/")));
            assert_eq!(
                linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&free),
                Some(false)
            );
            let namespace = dx.join("ns").join("pid");
            fs::remove_file(&namespace).expect("host namespace");
            symlink("pid:[4026532999]", &namespace).expect("sandbox namespace");
            assert_eq!(
                linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&free),
                None
            );
            fs::remove_file(&namespace).expect("sandbox namespace");
            assert_eq!(
                linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&free),
                None
            );
        }

        #[test]
        fn the_namespace_is_read_from_this_process_not_from_its_pid() {
            let scratch = dx_test_scratch::scratch("dx-wt-selfns-").unwrap();
            let free = scratch.path().join("pool/3");
            fs::create_dir_all(&free).expect("free");
            let proc = FakeProc {
                root: scratch.path().join("proc"),
            };
            let _init = proc.process(1, 0, Some(Path::new("/")));
            let _host_pid = proc.process(100, 1, Some(Path::new("/")));
            let own = proc.root.join("self");
            fs::create_dir_all(own.join("ns")).expect("self");
            symlink("pid:[4026532999]", own.join("ns").join("pid")).expect("sandbox namespace");
            proc.mount(&own, "rw");
            assert_eq!(
                linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&free),
                None
            );
        }

        #[test]
        fn a_proc_mount_that_hides_processes_cannot_tell() {
            let scratch = dx_test_scratch::scratch("dx-wt-hidepid-").unwrap();
            let free = scratch.path().join("pool/3");
            fs::create_dir_all(&free).expect("free");
            let proc = FakeProc {
                root: scratch.path().join("proc"),
            };
            let _init = proc.process(1, 0, Some(Path::new("/")));
            let dx = proc.caller(100, 1, Some(Path::new("/")));
            let cases = [
                ("rw", Some(false)),
                ("rw,hidepid=0", Some(false)),
                ("rw,hidepid=off", Some(false)),
                ("rw,hidepid=1", None),
                ("rw,hidepid=2,gid=10", None),
                ("rw,hidepid=invisible", None),
                ("rw,hidepid=noaccess", None),
                ("rw,hidepid=ptraceable", None),
            ];
            for (options, want) in cases {
                proc.mount(&dx, options);
                assert_eq!(
                    linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&free),
                    want,
                    "{options}"
                );
            }
            fs::write(dx.join("mountinfo"), "1 0 8:1 / / rw - ext4 /dev/sda1 rw\n")
                .expect("no proc");
            assert_eq!(
                linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&free),
                None
            );
        }

        #[test]
        fn the_real_uid_is_read_from_the_status_text() {
            let status = "Name:\tsudo\nUid:\t1000\t0\t0\t0\nGid:\t1000\t1000\t1000\t1000\n";
            assert_eq!(parse_real_uid(status), Some(1000));
            assert_eq!(parse_real_uid("Uid:\tx\n"), None);
            assert_eq!(parse_real_uid("Name:\tx\n"), None);
        }

        #[test]
        fn a_process_whose_only_live_thread_works_in_a_directory_blocks_release() {
            let scratch = dx_test_scratch::scratch("dx-wt-threads-").unwrap();
            let slot = scratch.path().join("pool/3");
            fs::create_dir_all(slot.join("src")).expect("slot");
            let proc_root = scratch.path().join("proc");
            let proc_dir = proc_root.join("77");
            let leader = proc_dir.join("task/77");
            let worker = proc_dir.join("task/78");
            fs::create_dir_all(&leader).expect("leader");
            fs::create_dir_all(worker.join("fd")).expect("worker fds");
            fs::write(proc_dir.join("comm"), "app\n").expect("comm");
            fs::write(worker.join("maps"), "").expect("maps");
            fs::write(proc_dir.join("mountinfo"), "").expect("mountinfo");
            symlink(slot.join("src"), worker.join("cwd")).expect("cwd");
            let mounts = OwnMounts {
                mounts: &[],
                namespace: None,
            };
            let seen = linux_seen(&proc_root, 77, &OWN, &mounts)
                .into_iter()
                .collect();
            assert_eq!(Processes::known(seen).inside(&slot), Some(true));
            fs::remove_file(worker.join("cwd")).expect("thread exits");
            assert_eq!(linux_seen(&proc_root, 77, &OWN, &mounts), None);
        }

        #[test]
        fn the_capability_mask_is_read_from_the_status_text() {
            let status = "Name:\tsystemd\nCapInh:\t0000000800000000\nCapPrm:\t0000000800000000\n";
            assert_eq!(parse_cap_prm(status), Some(1u64 << 35u32));
            assert_eq!(parse_cap_prm("CapPrm:\tzz\n"), None);
            assert_eq!(parse_cap_prm("Name:\tx\n"), None);
        }

        #[test]
        fn the_own_process_reads_as_its_own_user_and_not_shielded() {
            let own = ProcOwner::read(Path::new("/proc/self")).expect("own");
            assert_eq!(own.file_uid, Some(own.uid));
            assert!(own.permitted.is_some());
            assert!(!own.shielded_from(&own));
        }

        #[test]
        fn a_git_process_working_in_a_directory_is_ignored() {
            let dir = dx_test_scratch::scratch("dx-worktree-host-").expect("dir");
            let bin = dx_test_scratch::scratch("dx-worktree-host-").expect("bin");
            let git = bin.path().join("git");
            symlink("/bin/cat", &git).expect("link");
            let mut child = Command::new(&git)
                .stdin(Stdio::piped())
                .current_dir(dir.path())
                .spawn()
                .expect("spawn");
            let found = scan().inside(dir.path());
            child.kill().expect("kill");
            let _unused2 = child.wait().expect("wait");
            assert_ne!(found, Some(true));
        }

        #[test]
        fn a_huge_vm_swap_saturates_instead_of_overflowing() {
            assert_eq!(
                parse_vm_swap("VmSwap:\t18446744073709551615 kB\n"),
                Some(u64::MAX)
            );
        }

        #[test]
        fn a_server_footprint_counts_every_process_below_it() {
            let scratch = dx_test_scratch::scratch("dx-wt-tree-").unwrap();
            let root = scratch.path();
            let process = |pid: u32, tasks: &[(u32, &str)], status: &str| {
                for &(tid, children) in tasks {
                    let task = root.join(format!("{pid}/task/{tid}"));
                    fs::create_dir_all(&task).expect("task");
                    fs::write(task.join("children"), children).expect("children");
                }
                fs::create_dir_all(root.join(pid.to_string())).expect("pid");
                fs::write(root.join(format!("{pid}/status")), status).expect("status");
            };
            process(
                10,
                &[(10, ""), (11, "20 "), (12, "21")],
                "VmRSS:\t9999 kB\n",
            );
            process(20, &[(20, "30")], "VmRSS:\t100 kB\nVmSwap:\t10 kB\n");
            process(21, &[(21, "")], "VmRSS:\t200 kB\n");
            process(30, &[(30, "")], "VmRSS:\t1 kB\nVmSwap:\t2 kB\n");
            assert_eq!(descendant_bytes(root, 10), 313 * 1024);
            assert_eq!(descendant_bytes(root, 21), 0);
            assert_eq!(descendant_bytes(root, 99), 0);
        }

        #[test]
        fn vm_swap_is_read_in_bytes() {
            let status = "Name:\tjava\nVmRSS:\t  2048 kB\nVmSwap:\t   512 kB\nThreads:\t9\n";
            assert_eq!(parse_vm_swap(status), Some(512 * 1024));
            assert_eq!(parse_vm_swap("VmSwap:\t0 kB\n"), Some(0));
            assert_eq!(parse_vm_swap("Name:\tjava\n"), None);
        }

        #[test]
        fn the_idle_probe_ignores_flock() {
            let scratch = dx_test_scratch::scratch("dx-wt-idle-").unwrap();
            let base = scratch.path().join("base");
            fs::create_dir_all(&base).expect("base");
            let lock = base.join("lock");
            fs::write(&lock, "").expect("lock");
            assert_eq!(output_base_idle(&base), Some(true));

            let flocked = File::open(&lock).expect("open");
            flocked.try_lock().expect("flock");
            assert_eq!(output_base_idle(&base), Some(true));
            drop(flocked);
            assert_eq!(output_base_idle(&base), Some(true));
        }
    }
}
