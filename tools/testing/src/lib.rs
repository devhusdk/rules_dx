extern crate alloc;

pub mod cli;

pub mod exit_codes;

pub mod http;

pub mod package;

use alloc::sync::Arc;
use core::fmt::Debug;
use core::fmt::Write as _;
use core::time::Duration;
use dx_os_sys_core::fs::symlink_file;
use dx_path::host::{EXECUTABLE_SUFFIXES, Os, host_filename};
use dx_path::lookup;
pub use dx_path::{posix, posix_str, without_verbatim};
use dx_process_core::lifecycle::Descendants;
use dx_process_core::lifecycle::ProcessTree;
pub use serde_json;
use std::collections::BTreeMap;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::fs::OpenOptions;
#[cfg(unix)]
use std::fs::Permissions;
use std::fs::TryLockError;
use std::io::Error;
use std::io::ErrorKind;
use std::io::Read;
use std::io::Result as IoResult;
use std::io::Write as _;
use std::net::TcpListener;
#[cfg(unix)]
use std::os::unix::fs::symlink as unix_symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::process::ExitStatus;
use std::process::Output;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::OnceLock;
use std::sync::PoisonError;
use std::thread;
use std::thread::JoinHandle;

/// An `http://127.0.0.1:<port>` URL whose port was just released, so connecting is refused.
#[must_use]
#[inline]
pub fn closed_port_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().expect("local addr").port();
    drop(listener);
    format!("http://127.0.0.1:{port}")
}

/// A fresh scratch directory named after `prefix` with its canonical path, minus any Windows verbatim prefix.
#[must_use]
pub fn canonical_tempdir(prefix: &str) -> (dx_test_scratch::TempDir, PathBuf) {
    let dir = dx_test_scratch::tempdir(prefix);
    let canonical = fs::canonicalize(dir.path()).expect("canonicalize");
    let root = without_verbatim(&canonical);
    (dir, root)
}

/// A fake absolute tool path under a root that never exists, with the host exe suffix when `exe_suffix` is set.
#[must_use]
pub fn hermetic_tool(name: &str, exe_suffix: bool) -> String {
    let root = if Os::host() == Os::Windows {
        r"C:\hermetic\"
    } else {
        "/hermetic/"
    };
    if exe_suffix {
        format!("{root}{}", host_filename(name))
    } else {
        format!("{root}{name}")
    }
}

/// Runs `check` on every item in its own scoped thread and panics if any case panicked.
pub fn for_each_parallel<T: Sync>(items: &[T], check: impl Fn(&T) + Sync) {
    let check = &check;
    thread::scope(|scope| {
        let tasks: Vec<_> = items
            .iter()
            .map(|item| scope.spawn(move || check(item)))
            .collect();
        let failed = tasks
            .into_iter()
            .map(|task| task.join().is_err())
            .filter(|failed| *failed)
            .count();
        assert_eq!(failed, 0, "{failed} parallel case(s) panicked");
    });
}

pub fn path_value<I, P>(dirs: I) -> OsString
where
    I: IntoIterator<Item = P>,
    P: AsRef<OsStr>,
{
    env::join_paths(dirs).expect("join PATH")
}

pub fn path_prepended<I, P>(dirs: I) -> OsString
where
    I: IntoIterator<Item = P>,
    P: AsRef<Path>,
{
    let ambient = env::var_os("PATH").unwrap_or_default();
    let front = dirs.into_iter().map(|dir| dir.as_ref().to_path_buf());
    lookup::join_around(front, &ambient, []).expect("join PATH")
}

static FORK_CHANGED: Condvar = Condvar::new();

static FORK_STATE: Mutex<ForkState> = Mutex::new(ForkState::IDLE);

const DEFAULT_CHILD_TIMEOUT_SECS: u64 = 120;

const POWERSHELL_SUFFIXES: [&str; 1] = [".ps1"];

type Captured = Arc<Mutex<Vec<u8>>>;

#[derive(Clone, Copy, Debug)]
enum ForkSide {
    Exclusive,
    Forking,
    Holding,
}

#[derive(Debug)]
#[must_use = "the guard protects the test only while it is held"]
pub struct ForkGuard(ForkSide);

struct ForkState {
    exclusive: bool,
    forking: usize,
    holding: usize,
    waiting_exclusive: usize,
    waiting_forking: usize,
    waiting_holding: usize,
}

#[derive(Debug)]
pub struct Run {
    pub status: ExitStatus,
    pub stderr: String,
    pub stdout: String,
}

impl Run {
    #[must_use]
    #[inline]
    pub fn combined(&self) -> String {
        let mut out = self.stdout.clone();
        out.push_str(&self.stderr);
        out
    }
}

impl ForkState {
    const IDLE: Self = Self {
        exclusive: false,
        forking: 0,
        holding: 0,
        waiting_exclusive: 0,
        waiting_forking: 0,
        waiting_holding: 0,
    };

    const fn active(&self) -> bool {
        self.forking > 0 || self.holding > 0 || self.exclusive
    }

    fn admits(&self, side: ForkSide) -> bool {
        let (compatible, others_waiting) = match side {
            ForkSide::Forking => (
                self.holding == 0 && !self.exclusive,
                self.waiting_holding + self.waiting_exclusive,
            ),
            ForkSide::Holding => (
                self.forking == 0 && !self.exclusive,
                self.waiting_forking + self.waiting_exclusive,
            ),
            ForkSide::Exclusive => return !self.active(),
        };
        let idle = !self.active() && self.waiting_exclusive == 0;
        compatible && (idle || others_waiting == 0)
    }

    const fn enter(&mut self, side: ForkSide) {
        match side {
            ForkSide::Forking => self.forking += 1,
            ForkSide::Holding => self.holding += 1,
            ForkSide::Exclusive => self.exclusive = true,
        }
    }

    const fn leave(&mut self, side: ForkSide) {
        match side {
            ForkSide::Forking => self.forking = self.forking.saturating_sub(1),
            ForkSide::Holding => self.holding = self.holding.saturating_sub(1),
            ForkSide::Exclusive => self.exclusive = false,
        }
    }

    const fn waiting(&mut self, side: ForkSide) -> &mut usize {
        match side {
            ForkSide::Forking => &mut self.waiting_forking,
            ForkSide::Holding => &mut self.waiting_holding,
            ForkSide::Exclusive => &mut self.waiting_exclusive,
        }
    }
}

impl ForkGuard {
    fn take(side: ForkSide) -> Self {
        let mut state = fork_state();
        *state.waiting(side) += 1;
        while !state.admits(side) {
            state = FORK_CHANGED
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        let waiting = state.waiting(side);
        *waiting = waiting.saturating_sub(1);
        state.enter(side);
        drop(state);
        FORK_CHANGED.notify_all();
        Self(side)
    }
}

impl Drop for ForkGuard {
    #[inline]
    fn drop(&mut self) {
        fork_state().leave(self.0);
        FORK_CHANGED.notify_all();
    }
}

#[must_use]
#[track_caller]
#[inline]
pub fn alive_lock_held(lock: &Path) -> bool {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock)
        .unwrap_or_else(|error| panic!("open {}: {error}", lock.display()));
    match file.try_lock() {
        Ok(()) => false,
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(error)) => {
            panic!("lock probe {}: {error}", lock.display())
        }
    }
}

#[track_caller]
#[inline]
pub fn assert_alive_lock_released(lock: &Path) {
    assert!(lock.exists(), "the probe never armed: {}", lock.display());
    if let Err(error) = dx_test_wait::lock_free(lock, Duration::from_secs(10)) {
        panic!("an owned process survived: {error}");
    }
}

#[track_caller]
#[inline]
pub fn assert_no_host_compiler(log: &str) {
    assert!(!log.contains("/usr/bin/cc"), "host cc in the log");
    assert!(!log.contains("/usr/bin/gcc"), "host gcc in the log");
}

#[track_caller]
#[inline]
pub fn assert_still_held(lock: &Path) {
    wait_armed(lock);
    assert!(
        alive_lock_held(lock),
        "the detached server died with the run: {}",
        lock.display()
    );
}

#[inline]
pub fn assert_valid_json(path: &Path) -> Result<(), String> {
    let text =
        fs::read_to_string(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    serde_json::from_str::<serde_json::Value>(&text)
        .map(|_| ())
        .map_err(|err| format!("{} is not valid JSON: {err}", path.display()))
}

fn captured_bytes(buffer: &Captured) -> Vec<u8> {
    buffer
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn captured_text(buffer: &Captured) -> String {
    let bytes = buffer.lock().unwrap_or_else(PoisonError::into_inner);
    String::from_utf8_lossy(&bytes).into_owned()
}

fn child_timeout() -> Duration {
    let secs = env::var("DX_TESTING_CHILD_TIMEOUT_SECS")
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(DEFAULT_CHILD_TIMEOUT_SECS);
    Duration::from_secs(secs)
}

#[must_use]
#[track_caller]
#[inline]
pub fn classpath(vars: &[&str]) -> String {
    let joined = env::join_paths(vars.iter().map(|var| env_file(var)))
        .unwrap_or_else(|err| panic!("classpath entries join: {err}"));
    joined.to_string_lossy().into_owned()
}

fn collect_test_logs(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_test_logs(&path, found);
        } else if path.file_name().is_some_and(|name| name == "test.log") {
            found.push(path);
        }
    }
}

#[inline]
pub fn command_for(bin: &Path, envs: &[(&str, &str)]) -> IoResult<Command> {
    let mut command = Command::new(bin);
    let _unused1 = command.envs(envs.iter().copied());
    match dx_path::Resolver::for_binary(bin) {
        Ok(own) => {
            let source = own.source().to_path_buf();
            if source.is_dir() {
                let _unused2 = command.env_remove("RUNFILES_MANIFEST_FILE");
                let _unused3 = command.env("RUNFILES_DIR", source);
            } else {
                let _unused4 = command.env("RUNFILES_MANIFEST_FILE", source);
                let _unused5 = command.env_remove("RUNFILES_DIR");
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(command)
}

#[must_use]
#[track_caller]
#[inline]
pub fn compile_jvm(
    compiler_var: &str,
    label: &str,
    flags: &[&str],
    sources: &[PathBuf],
    classpath_vars: &[&str],
) -> Run {
    let classes = dx_test_scratch::tempdir(&format!("classes-{label}"));
    let out = path_text(classes.path());
    let path = classpath(classpath_vars);
    let names: Vec<String> = sources
        .iter()
        .map(|source| source.to_string_lossy().into_owned())
        .collect();
    let mut args: Vec<&str> = flags.to_vec();
    args.extend(["-d", out.as_str()]);
    if !classpath_vars.is_empty() {
        args.extend(["-classpath", path.as_str()]);
    }
    args.extend(names.iter().map(String::as_str));
    run(&env_file(compiler_var), &args, &[])
        .unwrap_or_else(|err| panic!("{compiler_var} runs: {err}"))
}

#[must_use]
#[inline]
pub fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[track_caller]
#[inline]
pub fn copy_executable(from: &Path, to: &Path) {
    #[cfg(unix)]
    {
        let status = Command::new("/bin/cp")
            .arg(from)
            .arg(to)
            .run_status()
            .expect("spawn cp");
        assert!(status.success(), "cp {}: {status}", from.display());
    }
    #[cfg(not(unix))]
    let _unused = fs::copy(from, to).expect("copy executable");
}

#[must_use]
#[inline]
pub fn copy_test_logs(testlogs: &Path, dest: &Path) -> String {
    let mut found = Vec::new();
    collect_test_logs(testlogs, &mut found);
    found.sort();
    let mut text = String::new();
    for path in found {
        let Ok(rel) = path.strip_prefix(testlogs) else {
            continue;
        };
        let Ok(content) = fs::read(&path) else {
            continue;
        };
        let target = dest.join(rel);
        if let Some(parent) = target.parent()
            && let Err(err) = fs::create_dir_all(parent)
        {
            drop(writeln!(
                std::io::stderr(),
                "cannot create {}: {err}",
                parent.display()
            ));
        }
        dx_atomic_fs::write_hint(&target, &content);
        let lossy = String::from_utf8_lossy(&content);
        let head: Vec<&str> = lossy.lines().take(40).collect();
        write!(
            text,
            "\nconsumer test log {}:\n{}",
            rel.display(),
            head.join("\n")
        )
        .unwrap_or_default();
    }
    text
}

/// Builds the tree for `key` once per test process and returns its read-only root.
#[track_caller]
pub fn cached_tree(key: &'static str, build: impl FnOnce(&Path)) -> &'static Path {
    static TREES: Mutex<BTreeMap<&'static str, &'static dx_test_scratch::TempDir>> =
        Mutex::new(BTreeMap::new());
    let mut trees = TREES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(tree) = trees.get(key) {
        return tree.path();
    }
    let scratch = dx_test_scratch::tempdir(key);
    build(scratch.path());
    let tree: &'static dx_test_scratch::TempDir = Box::leak(Box::new(scratch));
    let _prior = trees.insert(key, tree);
    tree.path()
}

#[track_caller]
#[inline]
pub fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap_or_else(|error| panic!("create {}: {error}", to.display()));
    for entry in
        fs::read_dir(from).unwrap_or_else(|error| panic!("read {}: {error}", from.display()))
    {
        let entry = entry.unwrap_or_else(|error| panic!("entry of {}: {error}", from.display()));
        let source = entry.path();
        let target = to.join(entry.file_name());
        let kind = entry
            .file_type()
            .unwrap_or_else(|error| panic!("type of {}: {error}", source.display()));
        if kind.is_symlink() {
            let destination = fs::read_link(&source)
                .unwrap_or_else(|error| panic!("readlink {}: {error}", source.display()));
            symlink(&destination, &target, &source);
        } else if kind.is_dir() {
            copy_tree(&source, &target);
        } else {
            let _unused = fs::copy(&source, &target)
                .unwrap_or_else(|error| panic!("copy {}: {error}", source.display()));
            make_writable(&target);
        }
    }
}

#[cfg(unix)]
#[track_caller]
fn make_writable(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = fs::metadata(path)
        .unwrap_or_else(|error| panic!("stat {}: {error}", path.display()))
        .permissions()
        .mode();
    fs::set_permissions(path, Permissions::from_mode(mode | 0o200))
        .unwrap_or_else(|error| panic!("chmod {}: {error}", path.display()));
}

#[cfg(not(unix))]
#[track_caller]
fn make_writable(path: &Path) {
    let bytes = fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    fs::remove_file(path).unwrap_or_else(|error| panic!("remove {}: {error}", path.display()));
    fs::write(path, bytes).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}

#[inline]
pub fn serial() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn drain<R>(mut pipe: R, into: Captured) -> JoinHandle<()>
where
    R: Read + Send + 'static,
{
    thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        while let Ok(count) = pipe.read(&mut chunk) {
            if count == 0 {
                break;
            }
            into.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend(chunk.iter().take(count));
        }
    })
}

#[track_caller]
#[inline]
pub fn empty_git_repo(dir: &Path) {
    let git = dir.join(".git");
    for sub in ["objects", "refs"] {
        fs::create_dir_all(git.join(sub)).expect("git dir");
    }
    fs::write(git.join("HEAD"), "ref: refs/heads/main\n").expect("git HEAD");
}

#[must_use]
#[inline]
pub fn env_file(var: &str) -> PathBuf {
    resolve_runfiles(&env_text(var))
}

#[must_use]
#[track_caller]
#[inline]
pub fn fake_tool() -> String {
    env_file("FAKE_TOOL").to_string_lossy().into_owned()
}

#[must_use]
#[track_caller]
#[inline]
pub fn env_file_ending(var: &str, suffix: &str) -> PathBuf {
    env_text(var)
        .split_whitespace()
        .find(|rel| rel.ends_with(suffix))
        .map_or_else(
            || panic!("{var} lists no file ending in {suffix}"),
            resolve_runfiles,
        )
}

#[inline]
pub fn env_files(var: &str) -> Vec<PathBuf> {
    env_text(var)
        .split_whitespace()
        .map(resolve_runfiles)
        .collect()
}

#[must_use]
#[track_caller]
#[inline]
pub fn env_rlocation(var: &str) -> PathBuf {
    rlocation(&env_text(var)).unwrap_or_else(|error| panic!("{var}: {error}"))
}

#[must_use]
#[track_caller]
#[inline]
pub fn env_text(var: &str) -> String {
    env::var(var).unwrap_or_else(|_| panic!("{var} is set"))
}

#[cfg(unix)]
#[track_caller]
#[inline]
pub fn executable_script(path: &Path, body: &str) {
    use std::io::Write as _;
    use std::process::Stdio;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|error| panic!("mkdir {}: {error}", parent.display()));
    }
    let mut child = Command::new("/bin/sh")
        .arg("-c")
        .arg(
            "{ while IFS= read -r l; do printf '%s\\n' \"$l\"; done; printf '%s' \"$l\"; } > \"$1\"",
        )
        .arg("sh")
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("spawn sh");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(body.as_bytes())
        .expect("write script body");
    let status = child.wait().expect("wait sh");
    assert!(status.success(), "write {}: {status}", path.display());
    dx_os_sys_core::fs::set_executable(path).expect("chmod script");
}

#[cfg(not(unix))]
#[track_caller]
pub fn executable_script(path: &Path, body: &str) {
    write(path, body);
}

fn existing(resolver: &dx_path::Resolver, key: &str) -> Option<PathBuf> {
    resolver.lookup(key).ok().filter(|path| path.exists())
}

#[inline]
pub fn expect_absent(path: &Path, patterns: &[&str]) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("missing file {}", path.display()));
    }
    let lines = read_lines(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let mut present = Vec::new();
    for pat in patterns {
        if lines.iter().any(|line| line.contains(pat)) {
            present.push(format!("[{pat}]"));
        }
    }
    if present.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} must not contain:{}",
            path.display(),
            present.join(" ")
        ))
    }
}

#[inline]
pub fn expect_contains(path: &Path, patterns: &[&str]) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("missing file {}", path.display()));
    }
    let lines = read_lines(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let mut missing = Vec::new();
    for pat in patterns {
        if !lines.iter().any(|line| line.contains(pat)) {
            missing.push(format!("[{pat}]"));
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} missing literals:{}",
            path.display(),
            missing.join(" ")
        ))
    }
}

#[must_use]
#[track_caller]
#[inline]
pub fn fake_generate_bazel_path(dir: &Path, tool: &Path) -> String {
    fs::create_dir_all(dir).expect("fake bazel dir");
    for name in ["bazel", "uv", "python"] {
        let target = dir.join(host_filename(name));
        dx_atomic_fs::discard_file(&target);
        #[cfg(unix)]
        unix_symlink(tool, &target).expect("link fake generate tool");
        #[cfg(not(unix))]
        let _unused = fs::copy(tool, &target).expect("copy fake generate tool");
    }
    dir.display().to_string()
}

#[must_use]
#[inline]
pub fn hermetic_env<'a>(command: &'a mut Command, scratch: &Path) -> &'a mut Command {
    command.envs(hermetic_vars(scratch))
}

#[must_use]
#[inline]
pub fn hermetic_vars(scratch: &Path) -> Vec<(&'static str, PathBuf)> {
    vec![
        ("HOME", scratch.to_path_buf()),
        ("USERPROFILE", scratch.to_path_buf()),
        ("LOCALAPPDATA", scratch.join("AppData").join("Local")),
        ("XDG_CACHE_HOME", scratch.join(".cache")),
        ("DX_CACHE_DIR", scratch.to_path_buf()),
        ("GIT_CONFIG_NOSYSTEM", PathBuf::from("1")),
        ("GIT_CONFIG_GLOBAL", scratch.join(".gitconfig-none")),
    ]
}

fn find_runfile(rel: &str) -> IoResult<PathBuf> {
    let direct = Path::new(rel);
    if direct.is_absolute() {
        return Ok(direct.to_path_buf());
    }
    let key = rlocation_key(rel);
    let error = match rlocation(&key) {
        Ok(found) => return Ok(found),
        Err(error) => error,
    };
    suffixed(&key, Os::host())
        .iter()
        .find_map(|candidate| rlocation(candidate).ok())
        .ok_or(error)
}

fn fork_state() -> MutexGuard<'static, ForkState> {
    FORK_STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

#[inline]
pub fn forking() -> ForkGuard {
    ForkGuard::take(ForkSide::Forking)
}

#[inline]
pub fn holding() -> ForkGuard {
    ForkGuard::take(ForkSide::Holding)
}

#[must_use]
#[track_caller]
#[inline]
pub fn must<T, E>(result: Result<T, E>, what: &str) -> T
where
    E: Debug,
{
    result.unwrap_or_else(|error| panic!("{what}: {error:?}"))
}

fn module_runfile() -> Result<PathBuf, String> {
    find_runfile("MODULE.bazel").map_err(|error| {
        format!(
            "runfile MODULE.bazel: {error}; add //:module_srcs or an area module_srcs to the test's data"
        )
    })
}

fn opened_runfiles() -> &'static Result<dx_path::Resolver, String> {
    static OPENED: OnceLock<Result<dx_path::Resolver, String>> = OnceLock::new();
    OPENED.get_or_init(|| dx_path::Resolver::for_process().map_err(|error| error.to_string()))
}

#[must_use]
#[inline]
pub fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(windows)]
#[must_use]
#[track_caller]
#[inline]
pub fn pinned_dir(paths: &[PathBuf]) -> (Option<dx_test_scratch::TempDir>, PathBuf) {
    let scratch = dx_test_scratch::tempdir("pinned");
    for path in paths {
        let name = path.file_name().expect("pinned file name");
        let _bytes = fs::copy(path, scratch.path().join(name))
            .unwrap_or_else(|error| panic!("copy {}: {error}", path.display()));
    }
    let dir = scratch.path().to_path_buf();
    (Some(scratch), dir)
}

#[cfg(not(windows))]
#[must_use]
#[track_caller]
#[inline]
pub fn pinned_dir(paths: &[PathBuf]) -> (Option<dx_test_scratch::TempDir>, PathBuf) {
    let dir = paths
        .first()
        .and_then(|path| path.parent())
        .expect("pinned files have a directory")
        .to_path_buf();
    (None, dir)
}

#[must_use]
#[inline]
pub fn preset_rc() -> String {
    dx_preset::render_with(dx_preset::DEFAULT_REPO, Some(true))
}

#[must_use]
#[inline]
pub fn process_probe() -> PathBuf {
    env_file("DX_PROCESS_PROBE")
}

#[must_use]
#[track_caller]
#[inline]
pub fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

#[must_use]
#[track_caller]
#[inline]
pub fn read_bytes(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

#[inline]
pub fn read_json(path: &Path) -> Result<serde_json::Value, String> {
    dx_atomic_fs::json::read_json(path).map_err(|err| err.to_string())
}

fn read_lines(path: &Path) -> IoResult<Vec<String>> {
    let bytes = fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(text.split('\n').map(str::to_owned).collect())
}

#[must_use]
#[track_caller]
#[inline]
pub fn read_runfile(rel: &str) -> Vec<u8> {
    let resolved = resolve_runfiles(rel);
    fs::read(&resolved).unwrap_or_else(|err| panic!("read {}: {err}", resolved.display()))
}

#[must_use]
#[track_caller]
#[inline]
pub fn read_runfiles(rel: &str) -> String {
    let path = resolve_runfiles(rel);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {rel}: {error}"))
}

#[must_use]
#[track_caller]
#[inline]
pub fn dx_binary() -> PathBuf {
    resolve_runfiles("cli/cli/dx")
}

#[must_use]
#[track_caller]
#[inline]
pub fn resolve_runfiles(rel: &str) -> PathBuf {
    find_runfile(rel).unwrap_or_else(|error| panic!("runfile {rel}: {error}"))
}

#[inline]
pub fn rlocation(key: &str) -> IoResult<PathBuf> {
    let opened = opened_runfiles();
    if let Some(found) = opened
        .as_ref()
        .ok()
        .and_then(|resolver| existing(resolver, key))
    {
        return Ok(found);
    }
    if let Some(tree) = runfiles_tree() {
        let directory = dx_path::Resolver::for_tree(&tree);
        if let Some(found) = directory.ok().and_then(|resolver| existing(&resolver, key)) {
            return Ok(found);
        }
    }
    let detail = match opened.as_ref() {
        Ok(_) => format!("{key} is not in {}", runfiles_source()),
        Err(error) => format!("cannot open {} for {key}: {error}", runfiles_source()),
    };
    Err(Error::new(ErrorKind::NotFound, detail))
}

#[must_use]
#[inline]
pub fn rlocation_key(rel: &str) -> String {
    let rel = rel.strip_prefix("./").unwrap_or(rel);
    if let Some(external) = rel.strip_prefix("../") {
        return external.to_owned();
    }
    let workspace = workspace();
    if rel
        .strip_prefix(workspace.as_str())
        .is_some_and(|rest| rest.starts_with('/'))
    {
        return rel.to_owned();
    }
    format!("{workspace}/{rel}")
}

#[inline]
pub fn rules_dx_runfiles() -> Result<PathBuf, String> {
    let module = module_runfile()?;
    let root = module
        .parent()
        .ok_or_else(|| format!("no runfiles root above {}", module.display()))?;
    Ok(without_verbatim(root))
}

#[inline]
pub fn rules_dx_source() -> Result<PathBuf, String> {
    let module = module_runfile()?;
    let real =
        fs::canonicalize(&module).map_err(|error| format!("{}: {error}", module.display()))?;
    let checkout = real
        .parent()
        .ok_or_else(|| format!("no checkout above {}", real.display()))?;
    Ok(without_verbatim(checkout))
}

#[inline]
pub fn rules_dx_version(source: &Path) -> Result<String, String> {
    let path = source.join("MODULE.bazel");
    let text = fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    text.lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("version = \"")?
                .strip_suffix("\",")
        })
        .map(str::to_owned)
        .ok_or_else(|| format!("{} declares no module version", path.display()))
}

#[inline]
pub fn run(bin: &Path, args: &[&str], envs: &[(&str, &str)]) -> IoResult<Run> {
    run_within(bin, args, envs, child_timeout())
}

#[inline]
pub fn run_command(command: &mut Command, limit: Duration) -> IoResult<Run> {
    let (status, stdout, stderr) = run_bytes(command, limit)?;
    Ok(Run {
        status,
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
    })
}

/// A finished child process whose status and captured output can be asserted on.
pub trait Finished {
    /// The exit status of the child.
    fn status(&self) -> ExitStatus;
    /// The captured standard output of the child.
    fn stdout(&self) -> &[u8];
    /// The captured standard error of the child.
    fn stderr(&self) -> &[u8];
}

impl Finished for Output {
    #[inline]
    fn status(&self) -> ExitStatus {
        self.status
    }

    #[inline]
    fn stdout(&self) -> &[u8] {
        &self.stdout
    }

    #[inline]
    fn stderr(&self) -> &[u8] {
        &self.stderr
    }
}

impl Finished for Run {
    #[inline]
    fn status(&self) -> ExitStatus {
        self.status
    }

    #[inline]
    fn stdout(&self) -> &[u8] {
        self.stdout.as_bytes()
    }

    #[inline]
    fn stderr(&self) -> &[u8] {
        self.stderr.as_bytes()
    }
}

/// Panics with the status, stdout and stderr of `output` unless the child exited successfully.
#[track_caller]
pub fn assert_success<T: Finished + ?Sized>(output: &T) {
    assert!(output.status().success(), "{}", describe(output));
}

/// Panics with the status, stdout and stderr of `output` unless the child exited with `code`.
#[track_caller]
pub fn assert_exit_code<T: Finished + ?Sized>(output: &T, code: i32) {
    assert_eq!(output.status().code(), Some(code), "{}", describe(output));
}

fn describe<T: Finished + ?Sized>(output: &T) -> String {
    format!(
        "{}\nstdout:\n{}\nstderr:\n{}",
        output.status(),
        String::from_utf8_lossy(output.stdout()),
        String::from_utf8_lossy(output.stderr())
    )
}

pub trait CommandExt {
    fn run_output(&mut self) -> IoResult<Output>;

    fn run_status(&mut self) -> IoResult<ExitStatus>;
}

impl CommandExt for Command {
    #[inline]
    fn run_output(&mut self) -> IoResult<Output> {
        let (status, stdout, stderr) = run_bytes(self, child_timeout())?;
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    }

    #[inline]
    fn run_status(&mut self) -> IoResult<ExitStatus> {
        run_bytes(self, child_timeout()).map(|(status, _, _)| status)
    }
}

fn run_bytes(command: &mut Command, limit: Duration) -> IoResult<(ExitStatus, Vec<u8>, Vec<u8>)> {
    use std::process::Stdio;
    let program = PathBuf::from(command.get_program());
    let mut tree = ProcessTree::spawn(
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
        Descendants::Detachable,
    )?;
    let out = Captured::default();
    let err = Captured::default();
    let readers = [
        tree.take_stdout().map(|pipe| drain(pipe, Arc::clone(&out))),
        tree.take_stderr().map(|pipe| drain(pipe, Arc::clone(&err))),
    ];
    let (waited, grace) = if let Some(status) = tree.wait_within(limit) {
        (Some(status), Duration::from_secs(30))
    } else {
        tree.kill();
        (None, Duration::from_secs(2))
    };
    for reader in readers.into_iter().flatten() {
        wait_for(reader, grace);
    }
    let Some(status) = waited else {
        return Err(Error::new(
            ErrorKind::TimedOut,
            format!(
                "{} outlived {limit:?} and was killed\nstdout:\n{}\nstderr:\n{}",
                program.display(),
                captured_text(&out),
                captured_text(&err),
            ),
        ));
    };
    Ok((status, captured_bytes(&out), captured_bytes(&err)))
}

#[inline]
pub fn run_within(
    bin: &Path,
    args: &[&str],
    envs: &[(&str, &str)],
    limit: Duration,
) -> IoResult<Run> {
    run_command(command_for(bin, envs)?.args(args), limit)
}

#[must_use]
#[track_caller]
#[inline]
pub fn runfiles_root() -> PathBuf {
    let root = env::var("TEST_SRCDIR").unwrap_or_else(|_| panic!("TEST_SRCDIR is set under Bazel"));
    let workspace =
        env::var("TEST_WORKSPACE").unwrap_or_else(|_| panic!("TEST_WORKSPACE is set under Bazel"));
    Path::new(&root).join(workspace)
}

fn runfiles_source() -> String {
    for name in ["RUNFILES_MANIFEST_FILE", "RUNFILES_DIR", "TEST_SRCDIR"] {
        if let Some(value) = env::var_os(name).filter(|value| !value.is_empty()) {
            return format!("{name}={}", Path::new(&value).display());
        }
    }
    "the runfiles beside argv[0]".to_owned()
}

fn runfiles_tree() -> Option<PathBuf> {
    ["RUNFILES_DIR", "TEST_SRCDIR"]
        .into_iter()
        .filter_map(env::var_os)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .find(|dir| dir.is_dir())
}

#[must_use]
#[track_caller]
#[inline]
pub fn scratch_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env_text("TEST_TMPDIR")).join(name);
    fs::create_dir_all(&dir).unwrap_or_else(|err| panic!("create {}: {err}", dir.display()));
    dir
}

#[inline]
pub fn sha256_file(path: &Path) -> Result<String, String> {
    dx_digest::sha256_file_hex(path).map_err(|error| format!("read {}: {error}", path.display()))
}

#[cfg(unix)]
#[track_caller]
#[inline]
pub fn shell_script(path: &Path, body: &str) {
    executable_script(path, &format!("#!/bin/sh\n{body}"));
}

#[must_use]
/// Copies the `DX_STUB_TOOL` runfile into `dir` as the host executable `name`.
#[track_caller]
#[inline]
pub fn stub_tool(dir: &Path, name: &str) -> PathBuf {
    let tool = dir.join(host_filename(name));
    copy_executable(&env_file("DX_STUB_TOOL"), &tool);
    tool
}

#[must_use]
#[track_caller]
#[inline]
pub fn sidecar_tool(dir: &Path, stdout: &str, stderr: &str, exit: i32) -> PathBuf {
    fs::create_dir_all(dir).unwrap_or_else(|error| panic!("mkdir {}: {error}", dir.display()));
    let tool = stub_tool(dir, "sidecar");
    write(&tool.with_extension("stdout"), stdout);
    write(&tool.with_extension("stderr"), stderr);
    write(&tool.with_extension("exit"), exit.to_string());
    tool
}

#[track_caller]
#[inline]
pub fn sidecar_reply(tool: &Path, key: &str, stdout: &str, stderr: &str, exit: i32) {
    write(&tool.with_extension(format!("{key}.stdout")), stdout);
    write(&tool.with_extension(format!("{key}.stderr")), stderr);
    write(
        &tool.with_extension(format!("{key}.exit")),
        exit.to_string(),
    );
}

#[inline]
pub fn snapshot_diff(
    expected: &Path,
    actual: &Path,
    workspace_rel: Option<&str>,
) -> Result<(), String> {
    let expected_bytes =
        fs::read(expected).map_err(|err| format!("cannot read {}: {err}", expected.display()))?;
    let actual_bytes =
        fs::read(actual).map_err(|err| format!("cannot read {}: {err}", actual.display()))?;
    if expected_bytes == actual_bytes {
        return Ok(());
    }
    if update_expect() {
        if let Some(rel) = workspace_rel
            && let Some(root) = workspace_root()
            && root.is_dir()
        {
            let dest = root.join(rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)
                    .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
            }
            let _unused = fs::copy(actual, &dest)
                .map_err(|err| format!("cannot refresh {}: {err}", dest.display()))?;
            return Ok(());
        }
        let expected_text = expected.to_string_lossy();
        if !expected_text.contains("/runfiles/") && fs::copy(actual, expected).is_ok() {
            return Ok(());
        }
        let label = expected
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("expected");
        if let Some(staged) = stage_update(actual, label) {
            let mut hint = format!(
                "snapshot UPDATE_EXPECT: staged refreshed golden at {}",
                staged.display()
            );
            if let Some(rel) = workspace_rel {
                write!(hint, "; copy it to {rel} in the checkout, then re-run").unwrap_or_default();
            }
            return Err(hint);
        }
        return Err("UPDATE_EXPECT staged refresh failed".to_owned());
    }
    let expected_text = String::from_utf8_lossy(&expected_bytes);
    let actual_text = String::from_utf8_lossy(&actual_bytes);
    let diff = unified_diff(&expected_text, &actual_text);
    Err(format!(
        "snapshot FAIL: {} differs from actual\n{diff}\nre-run with UPDATE_EXPECT=1 to refresh the golden, then review the diff before committing",
        expected.display()
    ))
}

#[must_use]
#[track_caller]
#[inline]
pub fn source_paths() -> Vec<String> {
    let key = env_text("DX_PATHS_JSON");
    let path = rlocation(key.trim()).unwrap_or_else(|error| panic!("DX_PATHS_JSON: {error}"));
    serde_json::from_str(&read(&path)).unwrap_or_else(|error| panic!("DX_PATHS_JSON: {error}"))
}

#[inline]
pub fn spawning() -> ForkGuard {
    ForkGuard::take(ForkSide::Exclusive)
}

fn stage_update(actual: &Path, label: &str) -> Option<PathBuf> {
    let out_dir = env::var("TEST_UNDECLARED_OUTPUTS_DIR")
        .ok()
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var("TMPDIR").ok().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    fs::create_dir_all(&out_dir).ok()?;
    let staged = out_dir.join(format!("{label}.expected.update"));
    let _unused = fs::copy(actual, &staged).ok()?;
    Some(staged)
}

#[track_caller]
#[inline]
pub fn starlark_const(text: &str, name: &str, file: &str) -> String {
    let prefix = format!("{name} = \"");
    text.lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(prefix.as_str()))
        .unwrap_or_else(|| panic!("{file} has no {name}"))
        .trim_end_matches('"')
        .to_owned()
}

fn suffixed(key: &str, os: Os) -> Vec<String> {
    if Path::new(key).extension().is_some() {
        return Vec::new();
    }
    EXECUTABLE_SUFFIXES
        .iter()
        .copied()
        .chain(suffixes(os).iter().copied())
        .map(|suffix| format!("{key}{suffix}"))
        .collect()
}

const fn suffixes(os: Os) -> &'static [&'static str] {
    if matches!(os, Os::Windows) {
        &POWERSHELL_SUFFIXES
    } else {
        &[]
    }
}

#[track_caller]
fn symlink(destination: &Path, link: &Path, source: &Path) {
    let make = if source.is_dir() {
        link_dir
    } else {
        symlink_file
    };
    make(destination, link).unwrap_or_else(|error| panic!("link {}: {error}", source.display()));
}

#[inline]
pub fn link_dir(target: &Path, link: &Path) -> IoResult<()> {
    dx_os_sys_core::fs::link_dir(target, link)
}

#[cfg(windows)]
#[inline]
pub fn junction(target: &Path, link: &Path) -> IoResult<()> {
    link_dir(target, link)
}

fn unified_diff(expected: &str, actual: &str) -> String {
    let old: Vec<&str> = expected.lines().collect();
    let new: Vec<&str> = actual.lines().collect();
    let mut out = vec!["--- expected".to_owned(), "+++ actual".to_owned()];
    let max = old.len().max(new.len());
    for i in 0..max {
        let old_line = old.get(i).copied().unwrap_or("");
        let new_line = new.get(i).copied().unwrap_or("");
        if old_line != new_line {
            if i < old.len() {
                out.push(format!("-{old_line}"));
            }
            if i < new.len() {
                out.push(format!("+{new_line}"));
            }
        }
    }
    out.join("\n")
}

#[must_use]
#[inline]
pub fn update_expect() -> bool {
    env::var("UPDATE_EXPECT").as_deref() == Ok("1")
}

#[track_caller]
#[inline]
pub fn wait_armed(lock: &Path) {
    if let Err(error) = dx_test_wait::path_appears(lock, Duration::from_secs(10)) {
        panic!("probe never armed: {error}");
    }
}

fn wait_for(handle: JoinHandle<()>, limit: Duration) {
    drop(dx_test_wait::within(
        "the output reader",
        limit,
        move || {
            drop(handle.join());
        },
    ));
}

#[must_use]
#[track_caller]
#[inline]
pub fn workflow_files() -> Vec<String> {
    let list = env::var("DX_WORKFLOWS").unwrap_or_else(|_| {
        panic!(
            "DX_WORKFLOWS is unset; add `env = {{\"DX_WORKFLOWS\": \"$(rootpaths //.github:workflows)\"}}` and `//.github:workflows` to this test's data"
        )
    });
    workflow_paths(&list, "DX_WORKFLOWS")
}

#[inline]
pub fn workflow_paths(list: &str, source: &str) -> Vec<String> {
    let mut paths: Vec<String> = list.split_whitespace().map(str::to_owned).collect();
    paths.sort();
    paths.dedup();
    assert!(!paths.is_empty(), "{source} names no workflow");
    for path in &paths {
        assert!(
            path.starts_with(".github/workflows/")
                && (Path::new(path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("yml"))
                    || Path::new(path)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("yaml"))),
            "{source} entry {path} is not a .github/workflows/*.yml or *.yaml file"
        );
    }
    paths
}

fn workspace() -> String {
    env::var("TEST_WORKSPACE")
        .ok()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "_main".to_owned())
}

fn workspace_root() -> Option<PathBuf> {
    if let Ok(dir) = env::var("BUILD_WORKSPACE_DIRECTORY")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .run_output()
        .ok()?;
    if output.status.success() {
        let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if text.is_empty() {
            None
        } else {
            Some(PathBuf::from(text))
        }
    } else {
        None
    }
}

#[track_caller]
#[inline]
pub fn write(path: &Path, contents: impl AsRef<[u8]>) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|error| panic!("mkdir {}: {error}", parent.display()));
    }
    fs::write(path, contents).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}

#[must_use]
#[track_caller]
#[inline]
pub fn write_at(root: &Path, rel: &str, contents: impl AsRef<[u8]>) -> PathBuf {
    let path = root.join(rel);
    write(&path, contents);
    path
}

#[inline]
pub fn write_json(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    dx_atomic_fs::json::write_json(path, value).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::panic;
    use std::sync::mpsc;

    #[test]
    fn for_each_parallel_visits_every_item() {
        let seen = Mutex::new(Vec::new());
        for_each_parallel(&[1, 2, 3], |item| {
            seen.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(*item);
        });
        let mut seen = seen.into_inner().unwrap_or_else(PoisonError::into_inner);
        seen.sort_unstable();
        assert_eq!(seen, [1, 2, 3]);
    }

    #[test]
    fn for_each_parallel_propagates_a_panic_from_any_case() {
        let outcome = panic::catch_unwind(|| {
            for_each_parallel(&[1, 2, 3], |item| assert_ne!(*item, 3, "case failed"));
        });
        assert!(outcome.is_err());
    }

    #[test]
    fn runfile_candidates_add_powershell_only_on_windows() {
        let native = ["tool.exe", "tool.bat", "tool.cmd", "tool.com"];
        for (os, extra) in [
            (Os::Linux, None),
            (Os::Macos, None),
            (Os::Windows, Some("tool.ps1")),
        ] {
            let mut expected: Vec<String> = native.iter().map(|name| (*name).to_owned()).collect();
            expected.extend(extra.map(str::to_owned));
            assert_eq!(suffixed("tool", os), expected, "{os:?}");
        }
        assert_eq!(suffixed("tool.sh", Os::Windows), Vec::<String>::new());
    }

    #[test]
    fn a_child_tool_reads_its_own_runfiles_not_the_parent_runfiles() {
        let probe = process_probe();
        let own = dx_path::Resolver::for_binary(&probe)
            .expect("the probe carries its own runfiles")
            .source()
            .to_path_buf();
        let child = run(
            &probe,
            &[
                "--print-env=RUNFILES_MANIFEST_FILE",
                "--print-env=RUNFILES_DIR",
            ],
            &[],
        )
        .expect("probe runs");
        assert_success(&child);
        let own_text = own.to_string_lossy().into_owned();
        let lines: Vec<&str> = child.stdout.lines().collect();
        if Path::new(&own_text).is_dir() {
            assert_eq!(lines, ["<unset>", own_text.as_str()]);
        } else {
            assert_eq!(lines, [own_text.as_str(), "<unset>"]);
        }
        for name in ["RUNFILES_MANIFEST_FILE", "RUNFILES_DIR", "TEST_SRCDIR"] {
            if let Ok(parent) = env::var(name) {
                assert!(
                    !lines.contains(&parent.as_str()),
                    "{name} leaked: {lines:?}"
                );
            }
        }
    }

    #[test]
    fn a_launcher_suffix_is_tried_after_the_exact_key() {
        if child_dir().is_some() {
            assert_eq!(read(&resolve_runfiles("pkg/tool")), "launcher\n");
            assert_eq!(read(&resolve_runfiles("pkg/both")), "exact\n");
            return;
        }
        let dir = dx_test_scratch::tempdir("dx-testing-suffix-");
        let launcher = write_at(dir.path(), "tool.bat", "launcher\n");
        let exact = write_at(dir.path(), "both", "exact\n");
        let manifest = write_at(
            dir.path(),
            "MANIFEST",
            format!(
                "_main/pkg/tool.bat {}\n_main/pkg/both.exe {}\n_main/pkg/both {}\n",
                launcher.display(),
                launcher.display(),
                exact.display()
            ),
        );
        in_child(
            "tests::a_launcher_suffix_is_tried_after_the_exact_key",
            dir.path(),
            &[("RUNFILES_MANIFEST_FILE", &manifest)],
        );
    }

    #[test]
    fn a_manifest_resolves_escaped_keys() {
        if let Some(dir) = child_dir() {
            assert_eq!(read(&resolve_runfiles("pkg/a b.txt")), "spaced\n");
            assert_eq!(read(&resolve_runfiles("pkg/c\nd")), "escaped\n");
            assert_eq!(read(&resolve_runfiles("_main/pkg/plain.txt")), "plain\n");
            let raw = rlocation("_main/pkg/a\\sb.txt").expect_err("an escape is not a key");
            assert!(
                raw.to_string()
                    .contains(&dir.join("MANIFEST").display().to_string()),
                "{raw}"
            );
            return;
        }
        let dir = dx_test_scratch::tempdir("dx-testing-escaped-");
        let spaced = write_at(dir.path(), "real dir/a b.txt", "spaced\n");
        let escaped = write_at(dir.path(), "escaped.txt", "escaped\n");
        let plain = write_at(dir.path(), "plain.txt", "plain\n");
        let manifest = write_at(
            dir.path(),
            "MANIFEST",
            format!(
                " _main/pkg/a\\sb.txt {}\n _main/pkg/c\\nd {}\n_main/pkg/plain.txt {}\n",
                spaced.to_string_lossy().replace('\\', "\\b"),
                escaped.to_string_lossy().replace('\\', "\\b"),
                plain.display()
            ),
        );
        in_child(
            "tests::a_manifest_resolves_escaped_keys",
            dir.path(),
            &[("RUNFILES_MANIFEST_FILE", &manifest)],
        );
    }

    #[test]
    fn a_missing_key_names_the_input_the_key_and_the_manifest() {
        if let Some(dir) = child_dir() {
            let manifest = dir.join("MANIFEST").display().to_string();
            let error = rlocation("_main/pkg/absent.txt").expect_err("absent");
            assert_eq!(error.kind(), ErrorKind::NotFound);
            assert!(
                error.to_string().contains("_main/pkg/absent.txt"),
                "{error}"
            );
            assert!(error.to_string().contains(&manifest), "{error}");
            let stale = rlocation("_main/pkg/stale.txt").expect_err("stale target");
            assert!(stale.to_string().contains("_main/pkg/stale.txt"), "{stale}");
            let text = panic_text("pkg/absent.txt");
            assert!(text.contains("runfile pkg/absent.txt"), "{text}");
            assert!(text.contains("_main/pkg/absent.txt"), "{text}");
            assert!(text.contains(&manifest), "{text}");
            return;
        }
        let dir = dx_test_scratch::tempdir("dx-testing-missing-");
        let manifest = write_at(
            dir.path(),
            "MANIFEST",
            format!(
                "_main/pkg/stale.txt {}\n",
                dir.path().join("gone.txt").display()
            ),
        );
        in_child(
            "tests::a_missing_key_names_the_input_the_key_and_the_manifest",
            dir.path(),
            &[("RUNFILES_MANIFEST_FILE", &manifest)],
        );
    }

    #[test]
    fn a_tree_resolves_files_directories_and_external_repositories() {
        if let Some(dir) = child_dir() {
            let tree = dir.join("tree");
            assert_eq!(
                resolve_runfiles("pkg/tool.txt"),
                tree.join("_main/pkg/tool.txt")
            );
            assert_eq!(resolve_runfiles("pkg"), tree.join("_main/pkg"));
            assert_eq!(read(&resolve_runfiles("../dep+/data.txt")), "external\n");
            return;
        }
        let dir = dx_test_scratch::tempdir("dx-testing-tree-");
        let _unused1 = write_at(dir.path(), "tree/_main/pkg/tool.txt", "tool\n");
        let _unused2 = write_at(dir.path(), "tree/dep+/data.txt", "external\n");
        in_child(
            "tests::a_tree_resolves_files_directories_and_external_repositories",
            dir.path(),
            &[("RUNFILES_DIR", &dir.path().join("tree"))],
        );
    }

    #[test]
    fn a_waiting_fork_side_keeps_new_peers_of_the_running_side_out() {
        let mut state = ForkState::IDLE;
        state.enter(ForkSide::Forking);
        state.waiting_holding = 1;
        assert!(!state.admits(ForkSide::Forking), "holding must not starve");
        state.leave(ForkSide::Forking);
        assert!(state.admits(ForkSide::Holding));
        assert!(
            state.admits(ForkSide::Forking),
            "an idle guard admits anyone"
        );
        state.waiting_exclusive = 1;
        assert!(
            !state.admits(ForkSide::Forking),
            "idle goes to exclusive first"
        );
        assert!(!state.admits(ForkSide::Holding));
        assert!(state.admits(ForkSide::Exclusive));
    }

    #[test]
    fn an_alive_lock_reads_held_until_its_holder_drops() {
        let dir = dx_test_scratch::tempdir("dx-testing-alive-lock");
        let lock = dir.path().join("probe.alive");
        let holder = File::create(&lock).expect("lock file");
        holder.try_lock().expect("lock taken");
        assert!(alive_lock_held(&lock));
        drop(holder);
        assert_alive_lock_released(&lock);
        assert!(!alive_lock_held(&lock));
    }

    #[test]
    fn an_apparent_repository_name_resolves_through_the_repo_mapping() {
        if child_dir().is_some() {
            assert_eq!(
                read(&rlocation("dep/pkg/data.txt").expect("mapped")),
                "dep\n"
            );
            assert_eq!(
                read(&resolve_runfiles("../dep+1.0.0+/pkg/data.txt")),
                "dep\n"
            );
            let _unused = rlocation("other/pkg/data.txt").unwrap_err();
            return;
        }
        let dir = dx_test_scratch::tempdir("dx-testing-mapping-");
        let data = write_at(dir.path(), "data.txt", "dep\n");
        let mapping = write_at(dir.path(), "repo_mapping", ",dep,dep+1.0.0+\n");
        let manifest = write_at(
            dir.path(),
            "MANIFEST",
            format!(
                "_repo_mapping {}\ndep+1.0.0+/pkg/data.txt {}\n",
                mapping.display(),
                data.display()
            ),
        );
        in_child(
            "tests::an_apparent_repository_name_resolves_through_the_repo_mapping",
            dir.path(),
            &[("RUNFILES_MANIFEST_FILE", &manifest)],
        );
    }

    #[test]
    fn an_update_without_a_checkout_fails_and_names_the_staged_file() {
        if let Some(dir) = child_dir() {
            let golden = dir.join("runfiles/_main/pkg/golden.txt");
            let actual = dir.join("actual.txt");
            let err = snapshot_diff(&golden, &actual, Some("pkg/golden.txt"))
                .expect_err("a staged-only refresh must fail");
            let staged = dir.join("out").join("golden.txt.expected.update");
            assert!(err.contains(&staged.display().to_string()), "{err}");
            assert!(err.contains("pkg/golden.txt"), "{err}");
            assert_eq!(read(&staged), "new\n");
            assert_eq!(read(&golden), "old\n");
            return;
        }
        let dir = dx_test_scratch::tempdir("dx-testing-update-");
        let golden = write_at(dir.path(), "runfiles/_main/pkg/golden.txt", "old\n");
        let _unused = write_at(dir.path(), "actual.txt", "new\n");
        let mut perms = fs::metadata(&golden).expect("meta").permissions();
        perms.set_readonly(true);
        fs::set_permissions(&golden, perms).expect("read-only golden");
        let out = dir.path().join("out");
        let nogit = dir.path().join("nogit");
        in_child(
            "tests::an_update_without_a_checkout_fails_and_names_the_staged_file",
            dir.path(),
            &[
                ("UPDATE_EXPECT", Path::new("1")),
                ("TEST_UNDECLARED_OUTPUTS_DIR", &out),
                ("GIT_DIR", &nogit),
            ],
        );
    }

    #[test]
    fn assert_valid_json_checks_the_file_parses() {
        let dir = dx_test_scratch::tempdir("dx-testing-");
        let expected = write_at(dir.path(), "e.json", "{\"b\": 1, \"a\": 2}\n");
        assert_valid_json(&expected).unwrap();
        let invalid = write_at(dir.path(), "bad.json", "not json\n");
        assert!(assert_valid_json(&invalid).is_err());
    }

    fn child_dir() -> Option<PathBuf> {
        env::var_os("DX_TESTING_CHILD").map(PathBuf::from)
    }

    #[cfg(unix)]
    #[test]
    fn copy_test_logs_keeps_layout_and_returns_heads() {
        let dir = dx_test_scratch::tempdir("testlogs");
        let logs = dir.path().join("bazel-testlogs");
        let case = logs.join("javascript/cli/exit_codes_test");
        fs::create_dir_all(&case).unwrap();
        let body: String = (1i32..=50i32).fold(String::new(), |mut body, n| {
            writeln!(body, "line {n}").unwrap();
            body
        });
        fs::write(case.join("test.log"), body).unwrap();
        fs::write(case.join("test.xml"), "<testsuites/>").unwrap();
        let dest = dir.path().join("out/testlogs");
        let text = copy_test_logs(&logs, &dest);
        assert!(
            dest.join("javascript/cli/exit_codes_test/test.log")
                .is_file()
        );
        assert!(
            !dest
                .join("javascript/cli/exit_codes_test/test.xml")
                .exists()
        );
        assert!(text.contains("javascript/cli/exit_codes_test/test.log"));
        assert!(text.contains("line 40") && !text.contains("line 41"));
        assert_eq!(copy_test_logs(&dir.path().join("missing"), &dest), "");
    }

    #[test]
    fn expect_helpers_report_missing_and_present() {
        let dir = dx_test_scratch::tempdir("dx-testing-");
        let path = write_at(dir.path(), "f.txt", "alpha\nbeta\n");
        expect_contains(&path, &["alpha", "beta"]).unwrap();
        assert!(expect_contains(&path, &["alpha", "nope"]).is_err());
        expect_absent(&path, &["forbidden"]).unwrap();
        assert!(expect_absent(&path, &["alpha"]).is_err());
    }

    #[test]
    fn fake_generate_bazel_path_places_the_three_tools() {
        let dir = dx_test_scratch::tempdir("dx-fake-generate");
        let tool = write_at(dir.path(), "fake_tool", "x");
        let bin = dir.path().join("bin");
        let path = fake_generate_bazel_path(&bin, &tool);
        assert_eq!(path, bin.display().to_string());
        for name in ["bazel", "uv", "python"] {
            let file = bin.join(host_filename(name));
            assert!(file.exists(), "{}", file.display());
        }
    }

    #[test]
    fn fork_sides_share_only_with_their_own_kind() {
        let mut state = ForkState::IDLE;
        assert!(state.admits(ForkSide::Forking));
        state.enter(ForkSide::Forking);
        assert!(state.admits(ForkSide::Forking));
        assert!(!state.admits(ForkSide::Holding));
        assert!(!state.admits(ForkSide::Exclusive));
        state.leave(ForkSide::Forking);
        state.enter(ForkSide::Holding);
        assert!(state.admits(ForkSide::Holding));
        assert!(!state.admits(ForkSide::Forking));
        state.leave(ForkSide::Holding);
        state.enter(ForkSide::Exclusive);
        for side in [ForkSide::Forking, ForkSide::Holding, ForkSide::Exclusive] {
            assert!(!state.admits(side));
        }
        state.leave(ForkSide::Exclusive);
        assert!(!state.active());
    }

    #[test]
    fn holding_waits_for_a_forking_test_to_finish() {
        let forking = forking();
        let (sender, receiver) = mpsc::channel();
        let holder = thread::spawn(move || {
            let _holding = holding();
            sender.send(()).expect("report the hold");
        });
        assert!(
            receiver.recv_timeout(Duration::from_millis(200)).is_err(),
            "a holding test ran during a spawn"
        );
        drop(forking);
        receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("holding runs once the spawn ends");
        holder.join().expect("holder thread");
    }

    fn in_child(name: &str, dir: &Path, envs: &[(&str, &Path)]) {
        let mut command = Command::new(env::current_exe().expect("test binary"));
        let _unused1 = command
            .args([name, "--exact", "--test-threads=1"])
            .env("DX_TESTING_CHILD", dir);
        for key in [
            "RUNFILES_MANIFEST_FILE",
            "RUNFILES_DIR",
            "TEST_SRCDIR",
            "BUILD_WORKSPACE_DIRECTORY",
        ] {
            let _unused2 = command.env_remove(key);
        }
        for (key, value) in envs {
            let _unused3 = command.env(key, value);
        }
        let output = command.run_output().expect("spawn child");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{name} failed in its child: {stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(stdout.contains("1 passed"), "{name} did not run: {stdout}");
    }

    fn panic_text(rel: &str) -> String {
        let payload = panic::catch_unwind(|| resolve_runfiles(rel)).expect_err("panics");
        payload
            .downcast_ref::<String>()
            .cloned()
            .expect("panic message")
    }

    #[test]
    fn read_panics_naming_the_missing_path() {
        let dir = dx_test_scratch::tempdir("dx-testing-read-");
        let path = dir.path().join("missing.txt");
        let payload = panic::catch_unwind(|| read(&path)).expect_err("panics");
        let text = payload
            .downcast_ref::<String>()
            .cloned()
            .expect("panic message");
        assert!(text.contains("missing.txt"), "{text}");
    }

    #[test]
    fn rootpaths_and_rlocationpaths_name_one_key() {
        assert_eq!(rlocation_key("pkg/tool"), "_main/pkg/tool");
        assert_eq!(rlocation_key("_main/pkg/tool"), "_main/pkg/tool");
        assert_eq!(rlocation_key("../dep+/pkg/tool"), "dep+/pkg/tool");
        assert_eq!(rlocation_key("_mainline/tool"), "_main/_mainline/tool");
        assert_eq!(
            rlocation_key("./.buildifier.json"),
            "_main/.buildifier.json"
        );
    }

    #[test]
    fn rules_dx_source_holds_the_module_and_its_bazel_version() {
        let source = rules_dx_source().unwrap();
        assert!(source.join("MODULE.bazel").is_file(), "{source:?}");
        assert!(source.join(".bazelversion").is_file(), "{source:?}");
        assert_ne!(rules_dx_version(&source).unwrap(), "");
    }

    #[test]
    fn run_within_kills_a_child_past_its_deadline_and_reports_its_output() {
        let dir = dx_test_scratch::tempdir("dx-testing-run-within");
        let lock = dir.path().join("sleeper.alive");
        let error = run_within(
            &process_probe(),
            &[
                "--stdout-text=partial",
                "--sleep-ms=60000",
                &format!("--alive-lock={}", lock.display()),
            ],
            &[],
            Duration::from_millis(500),
        )
        .expect_err("a sleeping child must time out");
        assert_eq!(error.kind(), ErrorKind::TimedOut);
        assert!(error.to_string().contains("partial"), "{error}");
        assert_alive_lock_released(&lock);
    }

    #[test]
    fn run_within_leaves_a_fast_child_alone() {
        let run = run_within(
            &process_probe(),
            &["--stdout-text=hi", "--exit-code=3"],
            &[],
            Duration::from_secs(60),
        )
        .expect("fast child");
        assert_exit_code(&run, 3);
        assert_eq!(run.stdout, "hi");
    }

    #[test]
    fn finished_exposes_run_and_output_parts_alike() {
        let probe = process_probe();
        let args = ["--stdout-text=out", "--stderr-text=err", "--exit-code=3"];
        let captured = run(&probe, &args, &[]).expect("run");
        let raw = Command::new(&probe)
            .args(args)
            .run_output()
            .expect("output");
        assert_eq!(Finished::status(&captured).code(), Some(3i32));
        assert_eq!(Finished::status(&raw).code(), Some(3i32));
        assert_eq!(Finished::stdout(&captured), Finished::stdout(&raw));
        assert_eq!(Finished::stderr(&captured), Finished::stderr(&raw));
        assert_eq!(Finished::stdout(&captured), b"out");
        assert_eq!(Finished::stderr(&captured), b"err");
    }

    #[test]
    fn assertions_accept_a_run_and_an_output() {
        let probe = process_probe();
        let ok = run(&probe, &["--exit-code=0"], &[]).expect("run");
        let ok_raw = Command::new(&probe)
            .arg("--exit-code=0")
            .run_output()
            .expect("output");
        assert_success(&ok);
        assert_success(&ok_raw);
        assert_exit_code(&ok, 0);
        assert_exit_code(&ok_raw, 0);
    }

    #[test]
    fn assertion_failures_report_status_stdout_and_stderr() {
        let probe = process_probe();
        let args = [
            "--stdout-text=seen-out",
            "--stderr-text=seen-err",
            "--exit-code=3",
        ];
        let captured = run(&probe, &args, &[]).expect("run");
        let text = panic::catch_unwind(|| assert_success(&captured))
            .expect_err("a failing child panics")
            .downcast_ref::<String>()
            .cloned()
            .expect("panic message");
        assert!(
            text.contains("seen-out") && text.contains("seen-err"),
            "{text}"
        );
        let wrong = panic::catch_unwind(|| assert_exit_code(&captured, 4))
            .expect_err("a different code panics")
            .downcast_ref::<String>()
            .cloned()
            .expect("panic message");
        assert!(
            wrong.contains("seen-out") && wrong.contains("seen-err"),
            "{wrong}"
        );
    }

    #[test]
    fn runfiles_resolution_prefers_an_existing_file() {
        let dir = dx_test_scratch::tempdir("dx-testing-runfiles-");
        let direct = write_at(dir.path(), "pkg/tool", "#!/bin/sh\n");
        assert_eq!(resolve_runfiles(&direct.to_string_lossy()), direct);
    }

    #[test]
    fn scratch_json_and_run_helpers() {
        let first_scratch = dx_test_scratch::tempdir("dx-helper-");
        let second_scratch = dx_test_scratch::tempdir("dx-helper-");
        let first = first_scratch.path();
        assert_ne!(first, second_scratch.path());
        let path = first.join("doc.json");
        let value: serde_json::Value =
            serde_json::from_str("{\"tools\": [{\"bin_name\": \"dx\"}]}").expect("parse");
        write_json(&path, &value).expect("write");
        let back = read_json(&path).expect("read");
        assert_eq!(back["tools"][0]["bin_name"], "dx");
        let _unused = read_json(&first.join("missing.json")).unwrap_err();
        let echo = run(
            &process_probe(),
            &["--stdout-text=hello"],
            &[("DX_HELPER_CHECK", "1")],
        )
        .expect("run");
        assert_success(&echo);
        assert!(echo.combined().contains("hello"));
    }

    #[cfg(unix)]
    #[test]
    fn shell_script_writes_a_runnable_file() {
        let dir = dx_test_scratch::tempdir("dx-exec-script");
        let path = dir.path().join("tool");
        shell_script(&path, "echo hi\n");
        let out = Command::new(&path).run_output().expect("run");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "hi\n");
    }

    #[test]
    fn snapshot_pass_and_fail() {
        let dir = dx_test_scratch::tempdir("dx-testing-");
        let expected = write_at(dir.path(), "expected.txt", "same\n");
        let actual = write_at(dir.path(), "actual.txt", "same\n");
        snapshot_diff(&expected, &actual, None).unwrap();
        let drifted = write_at(dir.path(), "drifted.txt", "other\n");
        assert!(snapshot_diff(&expected, &drifted, None).is_err());
    }

    #[test]
    #[should_panic(expected = "versions.bzl has no MISSING")]
    fn starlark_const_names_the_file_it_read() {
        let _unused = starlark_const("VERSION = \"1\"\n", "MISSING", "versions.bzl");
    }

    #[test]
    fn starlark_const_reads_one_quoted_assignment() {
        let text = "exports_files([\"a.yml\"])\n\nVERSION = \"1.26.6\"\n";
        assert_eq!(starlark_const(text, "VERSION", "versions.bzl"), "1.26.6");
        let empty = "BAZELISK_VERSION = \"\"\n";
        assert_eq!(
            starlark_const(empty, "BAZELISK_VERSION", "versions.bzl"),
            ""
        );
    }

    #[test]
    fn workflow_paths_accepts_yaml() {
        assert_eq!(
            workflow_paths(".github/workflows/x.yaml", "DX_WORKFLOWS"),
            [".github/workflows/x.yaml"]
        );
    }

    #[test]
    #[should_panic(expected = "is not a .github/workflows")]
    fn workflow_paths_rejects_a_path_outside_the_workflows_dir() {
        let _unused = workflow_paths(".github/actionlint.yaml", "DX_WORKFLOWS");
    }

    #[test]
    #[should_panic(expected = "DX_WORKFLOWS names no workflow")]
    fn workflow_paths_rejects_an_empty_list() {
        let _unused = workflow_paths("  ", "DX_WORKFLOWS");
    }

    #[test]
    fn workflow_paths_sorts_and_dedups_the_list() {
        assert_eq!(
            workflow_paths(
                ".github/workflows/ci.yml\n.github/workflows/bump.yml .github/workflows/ci.yml",
                "DX_WORKFLOWS"
            ),
            [".github/workflows/bump.yml", ".github/workflows/ci.yml"]
        );
    }

    #[test]
    fn write_creates_parents_and_read_returns_text() {
        let dir = dx_test_scratch::tempdir("dx-testing-write-");
        let path = dir.path().join("a/b/c.txt");
        write(&path, "hello\n");
        assert_eq!(read(&path), "hello\n");
    }

    #[test]
    fn write_panics_when_the_parent_is_a_file() {
        let dir = dx_test_scratch::tempdir("dx-testing-write-file-");
        let blocker = write_at(dir.path(), "blocker", "file\n");
        let path = blocker.join("child.txt");
        let payload = panic::catch_unwind(|| write(&path, "text")).expect_err("panics");
        let text = payload
            .downcast_ref::<String>()
            .cloned()
            .expect("panic message");
        assert!(text.starts_with("mkdir "), "{text}");
    }

    #[test]
    fn write_creates_parents_and_read_reads_it_back() {
        let dir = dx_test_scratch::tempdir("dx-testing-text-");
        let path = dir.path().join("a/b/c.txt");
        write(&path, "hello\n");
        assert_eq!(read(&path), "hello\n");
    }
}
