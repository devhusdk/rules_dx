use core::iter;
use core::mem;
use core::time::Duration;
use dx_os_sys::host;
#[cfg(target_os = "macos")]
use dx_os_sys::macos::{Unread, all_pids, open_paths, parent_and_name};
use dx_path::lookup;
use dx_process::rc;
use dx_process_core::procs;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::fs::Metadata;
#[cfg(target_os = "linux")]
use std::io;
#[cfg(target_os = "linux")]
use std::io::ErrorKind;
#[cfg(target_os = "linux")]
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::thread;
use std::time;
use std::time::Instant;
use std::time::SystemTime;

use dx_process_core::lifecycle::{
    CapturePolicy, ChildOutcome, CleanupBudget, Descendants, EnvPolicy, SpawnSpec, run_within_until,
};

/// The `Server` struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// The `install_base` field.
    pub install_base: Option<PathBuf>,
    /// The `output_base` field.
    pub output_base: Option<PathBuf>,
    /// The `output_user_root` field.
    pub output_user_root: Option<PathBuf>,
    /// The `pid` field.
    pub pid: u32,
    /// The `rss_bytes` field.
    pub rss_bytes: u64,
    /// The `workspace` field.
    pub workspace: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutputBase {
    pub dir: PathBuf,
    pub workspace: PathBuf,
}

pub(crate) use dx_process::DiskSpace;

/// The `MAX_SLOTS_ENV` constant.
pub const MAX_SLOTS_ENV: &str = "DX_WORKTREE_MAX_SLOTS";
const DEFAULT_MAX_SLOTS: usize = 24;

/// The `Host` trait.
pub trait Host {
    /// The last time a command used the output base `dir`.
    fn base_last_used(&self, dir: &Path) -> Option<u64>;
    /// The `bazel_shutdown` function.
    fn bazel_shutdown(&self, workspace: &Path) -> bool;
    /// The `boot_id` function.
    fn boot_id(&self) -> Option<String>;

    /// The `config_output_roots` function.
    fn config_output_roots(&self) -> Vec<PathBuf>;

    /// The `disk_bytes` function.
    fn disk_bytes(&self, path: &Path) -> u64;

    /// The `disk_cache` function.
    fn disk_cache(&self) -> Option<PathBuf>;
    /// The `disk_space` function.
    fn disk_space(&self, path: &Path) -> Option<DiskSpace>;
    /// The `interrupted` function.
    fn interrupted(&self) -> Option<i32>;
    /// The `max_slots` function.
    #[inline]
    fn max_slots(&self) -> usize {
        DEFAULT_MAX_SLOTS
    }
    /// The `now` function.
    fn now(&self) -> u64;
    /// The `output_roots` function.
    fn output_roots(&self, servers: &[Server]) -> Vec<PathBuf>;
    /// The `process_alive` function.
    fn process_alive(&self, pid: u32) -> bool;
    /// Whether a process works in or holds a file below `dir`; `None` when the host cannot tell.
    fn process_in(&self, dir: &Path) -> Option<bool>;
    /// The `process_start` function.
    fn process_start(&self, pid: u32) -> Option<String>;
    /// The `remove_tree` function.
    #[must_use]
    fn remove_tree(&self, path: &Path) -> bool;
    /// The `server_footprint` function.
    fn server_footprint(&self, server: &Server) -> u64;
    /// The `server_idle` function.
    fn server_idle(&self, server: &Server) -> Option<bool>;
    /// The `server_last_used` function.
    fn server_last_used(&self, server: &Server) -> Option<u64>;
    /// The `servers` function.
    fn servers(&self) -> Vec<Server>;
    /// The `servers_known` function.
    fn servers_known(&self) -> bool;
    /// The `shutdown_server` function.
    fn shutdown_server(&self, server: &Server) -> bool;
}

/// The `same_path` function.
#[must_use]
#[inline]
pub fn same_path(left: &Path, right: &Path) -> bool {
    normalize(&resolved(left)) == normalize(&resolved(right))
}

pub(crate) fn resolved(path: &Path) -> PathBuf {
    for ancestor in path.ancestors() {
        if let Ok(real) = fs::canonicalize(ancestor) {
            let tail = path.strip_prefix(ancestor).unwrap_or(Path::new(""));
            return if tail.as_os_str().is_empty() {
                real
            } else {
                real.join(tail)
            };
        }
    }
    path.to_path_buf()
}

fn normalize(path: &Path) -> String {
    let text = dx_path::posix(&dx_path::without_verbatim(path));
    let trimmed = text.trim_end_matches('/').to_owned();
    if cfg!(windows) {
        trimmed.to_lowercase()
    } else {
        trimmed
    }
}

fn flag_value(args: &str, flag: &str) -> Option<PathBuf> {
    if cfg!(windows) {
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
                let mut count = 1;
                while chars.next_if_eq(&'\\').is_some() {
                    count += 1;
                }
                in_arg = true;
                if chars.next_if_eq(&'"').is_some() {
                    arg.extend(iter::repeat_n('\\', count / 2));
                    if count % 2 == 1 {
                        arg.push('"');
                    } else {
                        quoted = !quoted;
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

pub(crate) fn server_from(pid: u32, rss_bytes: u64, args: &str) -> Option<Server> {
    let padded = format!(" {}", args.trim_start());
    if !padded.contains("A-server.jar") {
        return None;
    }
    Some(Server {
        install_base: flag_value(&padded, "--install_base"),
        output_base: flag_value(&padded, "--output_base"),
        output_user_root: flag_value(&padded, "--output_user_root"),
        pid,
        rss_bytes,
        workspace: flag_value(&padded, "--workspace_directory"),
    })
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
        servers.extend(server_from(pid_value, rss_value.saturating_mul(1024), args));
    }
    servers
}

pub(crate) fn scan_output_bases(roots: &[PathBuf]) -> Vec<OutputBase> {
    let mut bases: Vec<OutputBase> = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            let Ok(text) = fs::read_to_string(dir.join("DO_NOT_BUILD_HERE")) else {
                continue;
            };
            let workspace = text.trim();
            if workspace.is_empty() || bases.iter().any(|base| base.dir == dir) {
                continue;
            }
            bases.push(OutputBase {
                dir,
                workspace: PathBuf::from(workspace),
            });
        }
    }
    bases.sort_by(|left, right| left.dir.cmp(&right.dir));
    bases
}

const INSTALL_BASE_MIN_AGE: Duration = Duration::from_secs(3600);

/// The `scan_install_bases` function.
pub(crate) fn scan_install_bases(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut installs: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root.join("install")) else {
            continue;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            let settled = entry
                .metadata()
                .ok()
                .filter(std::fs::Metadata::is_dir)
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

/// The `has_output_base` function.
#[must_use]
#[inline]
pub fn has_output_base(roots: &[PathBuf], workspace: &Path) -> bool {
    scan_output_bases(roots)
        .iter()
        .any(|base| same_path(&base.workspace, workspace))
}

/// The `Download` struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    /// The `bytes` field.
    pub bytes: u64,
    /// The `cache` field.
    pub cache: PathBuf,
    /// The `dir` field.
    pub dir: PathBuf,
    /// The `used` field.
    pub used: u64,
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
    let mut total = 0;
    for entry in entries.flatten() {
        if stop().is_some() {
            break;
        }
        total += walk_bytes(&entry.path(), stop);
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
        CapturePolicy::new(1 << 16_i32),
        workspace.to_path_buf(),
        Descendants::Detachable,
        EnvPolicy::Inherited { extra: Vec::new() },
        SHUTDOWN_TIMEOUT,
    )
}

fn du_bytes(path: &Path, stop: &dyn Fn() -> Option<i32>) -> Option<u64> {
    let spec = SpawnSpec::new(
        vec!["du".into(), "-sk".into(), path.as_os_str().to_owned()],
        CapturePolicy::new(1 << 20_i32),
        env::current_dir().unwrap_or_else(|_| PathBuf::from("/")),
        Descendants::Owned,
        EnvPolicy::Inherited { extra: Vec::new() },
        Duration::from_secs(3600),
    );
    let ChildOutcome::Finished { stdout, .. } =
        run_within_until(&spec, CleanupBudget::STANDARD, stop).ok()?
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
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmSwap:"))?;
    let kib = line.split_whitespace().next()?.parse::<u64>().ok()?;
    Some(kib.saturating_mul(1024))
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

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(15);

const EXIT_WAIT: Duration = Duration::from_secs(5);

/// The `SystemHost` struct.
pub struct SystemHost;

#[cfg(any(target_os = "linux", target_os = "macos"))]
enum Seen {
    Paths(Vec<PathBuf>),
    Skip,
    Unknown,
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
    env_get("HOME")
        .or_else(|| env_get("USERPROFILE"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn user_name(env_get: &dyn Fn(&str) -> Option<String>) -> String {
    env_get("USER")
        .or_else(|| env_get("USERNAME"))
        .unwrap_or_default()
}

/// The `default_output_roots` function.
#[inline]
pub fn default_output_roots(env_get: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let user = user_name(env_get);
    let mut roots = Vec::new();
    if let Some(cache) = dx_process::rc::user_cache_dir(env_get) {
        roots.push(cache.join("bazel").join(format!("_bazel_{user}")));
    }
    if cfg!(windows)
        && let Some(home) = home(env_get)
    {
        roots.push(home.join(format!("_bazel_{user}")));
    }
    roots.push(PathBuf::from(format!("/private/var/tmp/_bazel_{user}")));
    roots
}

/// The `rc_output_roots` function.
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
        let Ok(text) = fs::read_to_string(&file) else {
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
                    pending.push(match path.strip_prefix("%workspace%") {
                        Some(rest) => workspace.join(rest.trim_start_matches(['/', '\\'])),
                        None => PathBuf::from(path),
                    });
                }
                _ => {}
            }
        }
    }
    roots
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn verdict(scans: impl IntoIterator<Item = Seen>, root: &Path) -> Option<bool> {
    let mut unknown = false;
    for seen in scans {
        match seen {
            Seen::Paths(paths) if paths.iter().any(|path| path.starts_with(root)) => {
                return Some(true);
            }
            Seen::Paths(_) | Seen::Skip => {}
            Seen::Unknown => unknown = true,
        }
    }
    (!unknown).then_some(false)
}

#[cfg(target_os = "linux")]
fn process_in(dir: &Path) -> Option<bool> {
    let root = resolved(dir);
    let own = ProcOwner::read(Path::new("/proc/self"))?;
    let entries = fs::read_dir("/proc").ok()?;
    verdict(
        entries
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.bytes().all(|byte| byte.is_ascii_digit()))
            })
            .map(|entry| linux_seen(&entry.path(), &own)),
        &root,
    )
}

#[cfg(target_os = "linux")]
fn linux_seen(proc_dir: &Path, own: &ProcOwner) -> Seen {
    match linux_paths(proc_dir) {
        Ok(Some(paths)) => Seen::Paths(paths),
        Ok(None) => Seen::Skip,
        Err(error) => linux_fault(error.kind(), ProcOwner::read(proc_dir).as_ref(), own),
    }
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy)]
struct ProcOwner {
    uid: u32,
    real_uid: Option<u32>,
    file_uid: Option<u32>,
    permitted: Option<u64>,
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
        self.uid == own.uid || self.real_uid == Some(own.uid)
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
fn linux_fault(kind: ErrorKind, target: Option<&ProcOwner>, own: &ProcOwner) -> Seen {
    let Some(target) = target else {
        return Seen::Skip;
    };
    let exited = kind == ErrorKind::NotFound;
    let shielded = kind == ErrorKind::PermissionDenied
        && (!target.same_user(own) || (target.uid == own.uid && target.shielded_from(own)));
    if exited || shielded {
        Seen::Skip
    } else {
        Seen::Unknown
    }
}

#[cfg(target_os = "linux")]
fn mapped_path(line: &str) -> Option<PathBuf> {
    let path = line.splitn(6, char::is_whitespace).nth(5)?.trim_start();
    path.starts_with('/').then(|| PathBuf::from(path))
}

#[cfg(target_os = "macos")]
fn process_in(dir: &Path) -> Option<bool> {
    let root = resolved(dir);
    let pids = all_pids()?;
    verdict(
        pids.into_iter().map(|pid| {
            if parent_and_name(pid).is_some_and(|(_, name)| name == "git") {
                return Seen::Skip;
            }
            match open_paths(pid) {
                Ok(paths) => Seen::Paths(paths),
                Err(Unread::Gone | Unread::Foreign) => Seen::Skip,
                Err(_) => Seen::Unknown,
            }
        }),
        &root,
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn process_in(_dir: &Path) -> Option<bool> {
    None
}

fn find_bazel() -> Option<PathBuf> {
    lookup::find_in(
        &env::var_os("PATH")?,
        &["bazel", "bazelisk", "bazel.exe", "bazelisk.exe"],
    )
}

impl Host for SystemHost {
    #[inline]
    fn base_last_used(&self, dir: &Path) -> Option<u64> {
        output_base_used(dir)
    }

    #[inline]
    fn bazel_shutdown(&self, workspace: &Path) -> bool {
        let Some(bazel) = find_bazel() else {
            return false;
        };
        let spec = shutdown_spec(&bazel, dx_process::rc::current().startup_opts(), workspace);
        run_within_until(&spec, CleanupBudget::STANDARD, &dx_process_core::interrupted)
            .is_ok_and(|outcome| {
                matches!(outcome, ChildOutcome::Finished { exit, .. } if exit.code() == Some(0))
            })
    }

    #[inline]
    fn boot_id(&self) -> Option<String> {
        procs::boot_id()
    }

    #[inline]
    fn config_output_roots(&self) -> Vec<PathBuf> {
        let mut roots = default_output_roots(&|name| env::var(name).ok());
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
        dx_process::rc::current().bazel_disk_cache.clone()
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
        roots
    }

    #[inline]
    fn process_alive(&self, pid: u32) -> bool {
        procs::pid_alive(pid)
    }

    #[inline]
    fn process_in(&self, dir: &Path) -> Option<bool> {
        process_in(dir)
    }

    #[inline]
    fn process_start(&self, pid: u32) -> Option<String> {
        procs::start_time(pid)
    }

    #[inline]
    fn remove_tree(&self, path: &Path) -> bool {
        dx_process::remove_tree(path)
    }

    #[inline]
    fn server_footprint(&self, server: &Server) -> u64 {
        server.rss_bytes.saturating_add(swap_bytes(server.pid))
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
            dx_process_core::procs::command_lines()
                .into_iter()
                .filter_map(|info| server_from(info.pid, info.rss_bytes, &info.command_line))
                .collect()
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
        let Some(argv) = shutdown_argv(&bazel, dx_process::rc::current().startup_opts(), server)
        else {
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
            CapturePolicy::new(1 << 16_i32),
            cwd,
            Descendants::Detachable,
            EnvPolicy::Inherited { extra: Vec::new() },
            SHUTDOWN_TIMEOUT,
        );
        let stop: &dyn Fn() -> Option<i32> = &dx_process_core::interrupted;
        drop(run_within_until(&spec, CleanupBudget::STANDARD, stop));
        let deadline = Instant::now() + EXIT_WAIT;
        while self.process_alive(server.pid) {
            if Instant::now() >= deadline || stop().is_some() {
                return false;
            }
            thread::sleep(Duration::from_millis(100));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;
    use core::slice;
    use std::fs;
    use std::fs::File;
    use std::process;
    use std::process::Command;
    #[cfg(target_os = "linux")]
    use std::process::Stdio;
    use std::time;

    #[test]
    fn default_output_roots_follow_the_user_cache_dir() {
        let roots = |pairs: &'static [(&'static str, &'static str)]| {
            default_output_roots(&|name| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            })
        };
        let paths = |items: &[&str]| items.iter().map(PathBuf::from).collect::<Vec<_>>();
        let home_root: &[&str] = if cfg!(windows) { &["/h/_bazel_u"] } else { &[] };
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
        let server = server_from(9, 5, line).expect("server");
        assert_eq!(server.pid, 9);
        assert_eq!(server.rss_bytes, 5);
        assert_eq!(server.workspace, Some(PathBuf::from(r"C:\w")));
        assert_eq!(server.output_base, Some(PathBuf::from(r"C:\x")));
        assert!(server_from(9, 5, r"C:\other.exe").is_none());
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

    #[cfg(unix)]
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

    #[cfg(target_os = "linux")]
    #[test]
    fn a_process_working_below_a_directory_is_found() {
        let dir = tempfile::tempdir().expect("dir");
        let sub = dir.path().join("sub");
        fs::create_dir_all(&sub).expect("sub");
        assert_ne!(process_in(dir.path()), Some(true));
        let mut child = Command::new("cat")
            .stdin(Stdio::piped())
            .current_dir(&sub)
            .spawn()
            .expect("spawn");
        let found = process_in(dir.path());
        child.kill().expect("kill");
        let _unused1 = child.wait().expect("wait");
        assert_eq!(found, Some(true));
        assert_ne!(process_in(dir.path()), Some(true));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn an_unreadable_process_means_the_host_cannot_tell() {
        let root = Path::new("/pool/3");
        let inside = || Seen::Paths(vec![PathBuf::from("/pool/3/src/a.rs")]);
        let outside = || Seen::Paths(vec![PathBuf::from("/pool/30")]);
        assert_eq!(verdict([outside(), Seen::Skip], root), Some(false));
        assert_eq!(verdict([outside(), Seen::Unknown], root), None);
        assert_eq!(verdict([Seen::Unknown, inside()], root), Some(true));
        assert_eq!(verdict([], root), Some(false));
    }

    #[cfg(target_os = "linux")]
    const OWN: ProcOwner = ProcOwner {
        uid: 1000,
        real_uid: Some(1000),
        file_uid: Some(1000),
        permitted: Some(0),
    };

    #[cfg(target_os = "linux")]
    fn seen_name(seen: &Seen) -> &'static str {
        match seen {
            Seen::Paths(_) => "paths",
            Seen::Skip => "skip",
            Seen::Unknown => "unknown",
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_denied_process_of_the_own_user_is_unknown_and_of_another_user_is_skipped() {
        let denied = ErrorKind::PermissionDenied;
        let foreign = ProcOwner {
            uid: 1001,
            real_uid: Some(1001),
            file_uid: Some(1001),
            ..OWN
        };
        let seen = |kind, target: Option<&ProcOwner>| seen_name(&linux_fault(kind, target, &OWN));
        assert_eq!(seen(denied, Some(&OWN)), "unknown");
        assert_eq!(seen(denied, Some(&foreign)), "skip");
        assert_eq!(seen(ErrorKind::NotFound, Some(&OWN)), "skip");
        assert_eq!(seen(ErrorKind::Other, Some(&OWN)), "unknown");
        assert_eq!(seen(ErrorKind::Other, None), "skip");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_non_dumpable_own_user_process_does_not_block_release() {
        let root = Path::new("/pool/3");
        let non_dumpable = ProcOwner {
            file_uid: Some(0),
            ..OWN
        };
        let scan = [
            linux_fault(ErrorKind::PermissionDenied, Some(&non_dumpable), &OWN),
            Seen::Paths(vec![PathBuf::from("/pool/30")]),
        ];
        assert_eq!(verdict(scan, root), Some(false));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_own_user_process_with_more_capabilities_does_not_block_release() {
        let root = Path::new("/pool/3");
        let wake_alarm = ProcOwner {
            permitted: Some(1 << 35),
            ..OWN
        };
        let scan = [linux_fault(
            ErrorKind::PermissionDenied,
            Some(&wake_alarm),
            &OWN,
        )];
        assert_eq!(verdict(scan, root), Some(false));
        let same = ProcOwner {
            permitted: Some(1 << 35),
            ..OWN
        };
        let scan = [linux_fault(ErrorKind::PermissionDenied, Some(&wake_alarm), &same)];
        assert_eq!(verdict(scan, root), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_denied_dumpable_own_user_process_still_blocks_release() {
        let root = Path::new("/pool/3");
        let unreadable_status = ProcOwner {
            file_uid: None,
            permitted: None,
            ..OWN
        };
        for target in [OWN, unreadable_status] {
            let scan = [linux_fault(ErrorKind::PermissionDenied, Some(&target), &OWN)];
            assert_eq!(verdict(scan, root), None);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_sudo_process_of_the_own_user_blocks_release() {
        let root = Path::new("/pool/3");
        let sudo = ProcOwner {
            uid: 0,
            real_uid: Some(1000),
            file_uid: Some(0),
            permitted: Some(u64::MAX),
        };
        let scan = [
            linux_fault(ErrorKind::PermissionDenied, Some(&sudo), &OWN),
            Seen::Paths(vec![PathBuf::from("/pool/30")]),
        ];
        assert_eq!(verdict(scan, root), None);
        let root_owned = ProcOwner {
            real_uid: Some(0),
            ..sudo
        };
        let scan = [linux_fault(ErrorKind::PermissionDenied, Some(&root_owned), &OWN)];
        assert_eq!(verdict(scan, root), Some(false));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_real_uid_is_read_from_the_status_text() {
        let status = "Name:\tsudo\nUid:\t1000\t0\t0\t0\nGid:\t1000\t1000\t1000\t1000\n";
        assert_eq!(parse_real_uid(status), Some(1000));
        assert_eq!(parse_real_uid("Uid:\tx\n"), None);
        assert_eq!(parse_real_uid("Name:\tx\n"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_process_whose_only_live_thread_works_in_a_directory_blocks_release() {
        let scratch = dx_test_scratch::scratch("dx-wt-threads-").unwrap();
        let slot = scratch.path().join("pool/3");
        fs::create_dir_all(slot.join("src")).expect("slot");
        let proc_dir = scratch.path().join("proc/77");
        let leader = proc_dir.join("task/77");
        let worker = proc_dir.join("task/78");
        fs::create_dir_all(&leader).expect("leader");
        fs::create_dir_all(worker.join("fd")).expect("worker fds");
        fs::write(proc_dir.join("comm"), "app\n").expect("comm");
        fs::write(worker.join("maps"), "").expect("maps");
        std::os::unix::fs::symlink(slot.join("src"), worker.join("cwd")).expect("cwd");
        let scan = [linux_seen(&proc_dir, &OWN)];
        assert_eq!(verdict(scan, &slot), Some(true));
        fs::remove_file(worker.join("cwd")).expect("thread exits");
        assert_eq!(seen_name(&linux_seen(&proc_dir, &OWN)), "skip");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_capability_mask_is_read_from_the_status_text() {
        let status = "Name:\tsystemd\nCapInh:\t0000000800000000\nCapPrm:\t0000000800000000\n";
        assert_eq!(parse_cap_prm(status), Some(1 << 35));
        assert_eq!(parse_cap_prm("CapPrm:\tzz\n"), None);
        assert_eq!(parse_cap_prm("Name:\tx\n"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_own_process_reads_as_its_own_user_and_not_shielded() {
        let own = ProcOwner::read(Path::new("/proc/self")).expect("own");
        assert_eq!(own.file_uid, Some(own.uid));
        assert!(own.permitted.is_some());
        assert!(!own.shielded_from(&own));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_git_process_working_in_a_directory_is_ignored() {
        let dir = tempfile::tempdir().expect("dir");
        let bin = tempfile::tempdir().expect("bin");
        let git = bin.path().join("git");
        std::os::unix::fs::symlink("/bin/cat", &git).expect("link");
        let mut child = Command::new(&git)
            .stdin(Stdio::piped())
            .current_dir(dir.path())
            .spawn()
            .expect("spawn");
        let found = process_in(dir.path());
        child.kill().expect("kill");
        let _unused2 = child.wait().expect("wait");
        assert_ne!(found, Some(true));
    }

    #[test]
    fn paths_compare_across_separators_and_trailing_slashes() {
        assert!(same_path(Path::new("/a/b/"), Path::new("/a/b")));
        assert!(same_path(Path::new("C:\\a\\b"), Path::new("C:/a/b")));
        assert!(!same_path(Path::new("/a/b"), Path::new("/a/c")));
        assert!(same_path(Path::new("\\\\?\\C:\\a\\b"), Path::new("C:/a/b")));
        assert_eq!(
            normalize(Path::new("\\\\?\\UNC\\srv\\s\\x")),
            normalize(Path::new("//srv/s/x"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn paths_compare_through_symlinks_even_when_the_tail_is_gone() {
        let scratch = dx_test_scratch::scratch("dx-wt-links-").unwrap();
        let real = scratch.path().join("real");
        let link = scratch.path().join("link");
        fs::create_dir_all(real.join("x")).expect("real");
        std::os::unix::fs::symlink(&real, &link).expect("link");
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
        let calls = Cell::new(0);
        let stop = || {
            calls.set(calls.get() + 1);
            (calls.get() > 1).then_some(15)
        };
        let full = walk_bytes(&dir, &|| None);
        assert_eq!(full, 200);
        assert!(walk_bytes(&dir, &stop) < full);
    }

    fn aged(path: &Path, secs: u64) {
        let file = File::options().write(true).open(path).expect("open");
        file.set_modified(time::UNIX_EPOCH + Duration::from_secs(secs))
            .expect("set time");
    }

    fn download(root: &Path, key: &str, files: &[(&str, u64)]) -> PathBuf {
        let dir = download_store(root).join("sha256").join(key);
        fs::create_dir_all(&dir).expect("entry");
        for (name, secs) in files {
            fs::write(dir.join(name), vec![0u8; 10]).expect("file");
            aged(&dir.join(name), *secs);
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
        assert_eq!(scan_downloads(&[root], &|| None), [] as [Download; 0]);
    }

    #[test]
    fn scan_downloads_stops_when_the_stop_probe_fires() {
        let scratch = dx_test_scratch::scratch("dx-wt-stop-downloads-").unwrap();
        let root = scratch.path().join("root");
        let _unused3 = download(&root, "aaa", &[("file", 100)]);
        let _unused4 = download(&root, "bbb", &[("file", 100)]);
        assert_eq!(scan_downloads(slice::from_ref(&root), &|| None).len(), 2);
        assert_eq!(scan_downloads(&[root], &|| Some(15)), [] as [Download; 0]);
    }

    #[cfg(unix)]
    #[test]
    fn du_stops_when_the_stop_probe_fires() {
        let scratch = dx_test_scratch::scratch("dx-wt-stop-du-").unwrap();
        assert_eq!(du_bytes(scratch.path(), &|| Some(15)), None);
    }

    #[cfg(unix)]
    #[test]
    fn du_measures_a_tree_when_not_stopped() {
        let scratch = dx_test_scratch::scratch("dx-wt-du-").unwrap();
        fs::write(scratch.path().join("f"), vec![1u8; 64 * 1024]).expect("file");
        assert!(du_bytes(scratch.path(), &|| None).is_some_and(|bytes| bytes > 0));
    }

    #[cfg(unix)]
    #[test]
    fn a_huge_rss_saturates_instead_of_overflowing() {
        let text =
            "4242 18446744073709551615 bazel(app) -jar /i/A-server.jar --workspace_directory=/x\n";
        let servers = parse_servers(text);
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].rss_bytes, u64::MAX);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_huge_vm_swap_saturates_instead_of_overflowing() {
        assert_eq!(
            parse_vm_swap("VmSwap:\t18446744073709551615 kB\n"),
            Some(u64::MAX)
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn vm_swap_is_read_in_bytes() {
        let status = "Name:\tjava\nVmRSS:\t  2048 kB\nVmSwap:\t   512 kB\nThreads:\t9\n";
        assert_eq!(parse_vm_swap(status), Some(512 * 1024));
        assert_eq!(parse_vm_swap("VmSwap:\t0 kB\n"), Some(0));
        assert_eq!(parse_vm_swap("Name:\tjava\n"), None);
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
            install_base: None,
        };
        let argv = shutdown_argv(Path::new("/bin/bazel"), &["--nohome_rc"], &server).expect("argv");
        let argv: Vec<String> = argv
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            argv,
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

    #[cfg(target_os = "linux")]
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

    #[cfg(unix)]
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
            install_base: None,
        };
        assert_eq!(SystemHost.server_idle(&server), None);
        assert_eq!(SystemHost.server_last_used(&server), None);
    }

    #[test]
    fn this_process_is_alive_and_a_reaped_child_is_not() {
        let host = SystemHost;
        assert!(host.process_alive(process::id()));
        let mut child = if cfg!(windows) {
            Command::new("cmd").args(["/C", "exit 0"]).spawn()
        } else {
            Command::new("true").spawn()
        }
        .expect("spawn");
        let pid = child.id();
        let _unused5 = child.wait().expect("wait");
        assert!(!host.process_alive(pid));
    }

    #[cfg(unix)]
    #[cfg(unix)]
    #[test]
    fn a_missing_ps_is_unknown_not_empty() {
        let listed = list_servers_with("dx-no-such-ps");
        assert_eq!(listed, None);
    }

    fn absolute(path: &str) -> String {
        if cfg!(windows) {
            format!("C:{path}")
        } else {
            path.to_owned()
        }
    }

    #[test]
    fn rc_output_roots_read_startup_lines_and_imports() {
        let dir = tempfile::tempdir().expect("dir");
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
        let dir = tempfile::tempdir().expect("dir");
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
        let dir = tempfile::tempdir().expect("dir");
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
}
