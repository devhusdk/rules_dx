//! Runs nested Bazel servers for tests: one server under `TEST_TMPDIR`, hermetic environments and the fake Bazel.

#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

// Only the Windows code paths call dx_os_sys.
#[cfg(not(windows))]
use dx_os_sys as _;

pub mod cache;
pub mod compose;
pub mod footprint;
mod hosts;
pub mod plain_consumer;
pub mod plain_fixture;
pub mod record;
pub mod shared;

use std::cell::{Ref, RefCell};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::rc::{Rc, Weak};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};
use std::time::{Duration, Instant};

use dx_testing::Run;

pub const MAX_IDLE_SECS: u32 = 5;
pub const DEFAULT_HEAP: &str = "1536m";
pub const PINNED_ENV: &str = "DX_NESTED_BAZEL_PINNED";
pub const SHIM_ENV: &str = "DX_NESTED_BAZEL_SHIM";
pub const CPUS: u32 = 2;
/// The variable naming the cache set of the test; with the network flag it turns on record mode.
pub const CACHE_SET_ENV: &str = "DX_NESTED_CACHE_SET";
/// The variable naming the runfiles keys of the checked-in consumer locks, space separated.
pub const LOCKS_ENV: &str = "DX_NESTED_LOCKS";
const OUTPUTS_ENV: &str = "TEST_UNDECLARED_OUTPUTS_DIR";
const RECORD_LOGS: &str = "record-logs";
const RECORD_HOSTS: &str = "record-hosts";
/// The variable naming the test's private temp directory; everything the harness writes is below it.
pub const TMPDIR_ENV: &str = "TEST_TMPDIR";
/// The `PATH` every nested command gets after the harness `bin` directory.
pub const NO_PATH: &str = "/dx_no_path";
const USER_ROOT: &str = "u";
const WORKSPACES: &str = "w";
const WORKSPACE: &str = "ws";
const RECORDED_ROOTS: &str = "recorded";
const HOME_DIR: &str = "home";
const REPOSITORY_CACHE: &str = "repository-cache";
pub const SHARED_ENV: &str = "DX_NESTED_SHARED";
pub const CACHES_ENV: &str = "DX_NESTED_CACHES";
pub const SHARED_LIMIT_ENV: &str = "DX_NESTED_SHARED_LIMIT";
const INSTALL: &str = "install";
const REPO_CONTENTS: &str = "repo-contents";
const DISK_CACHE: &str = "disk-cache";
const SETS: &str = "sets";
const DISK_CACHE_GC_MAX_SIZE: &str = "2G";
const SH_TOOLCHAIN_PATH: &str = env!("DX_NESTED_SH_TOOLCHAIN_PATH");

/// Environment variable naming the runfiles key of the pinned consumer Maven lock.
pub const CONSUMER_MAVEN_LOCK_ENV: &str = "DX_CONSUMER_MAVEN_LOCK";

/// The `maven` extension block every nested consumer module uses, pinned to the root `lock`.
///
/// `stage_consumer_maven_lock` copies `tools/testing/fixtures/consumer_maven/<lock>` there.
#[must_use]
pub fn consumer_maven(lock: &str) -> String {
    format!(
        r#"maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
maven.install(
    artifacts = ["com.google.guava:guava:32.0.1-jre"],
    fail_if_repin_required = True,
    known_contributing_modules = ["protobuf", "rules_dx"],
    lock_file = "//:{lock}",
    repositories = ["https://repo1.maven.org/maven2"],
)
use_repo(maven, "maven")
"#
    )
}

/// Copies the pinned consumer Maven lock into the nested workspace at `root` under its own name.
///
/// # Errors
///
/// Returns `Err` when the lock is not declared or names no file.
pub fn stage_consumer_maven_lock(root: &Path) -> Result<(), String> {
    let key = std::env::var(CONSUMER_MAVEN_LOCK_ENV).map_err(|error| {
        format!("{CONSUMER_MAVEN_LOCK_ENV} is not set; add CONSUMER_MAVEN_ENV: {error}")
    })?;
    let lock = dx_testing::rlocation(&key).map_err(|error| format!("rlocation {key}: {error}"))?;
    let name = lock
        .file_name()
        .ok_or_else(|| format!("{key} names no file"))?;
    let text = dx_testing::read(&lock);
    dx_testing::write(&root.join(name), &text);
    Ok(())
}
pub const STARTUP: &[&str] = &["--nohome_rc", "--nosystem_rc"];

const STRIPPED_PREFIXES: &[&str] = &["TEST_", "RUNFILES_"];
const STRIPPED: &[&str] = &[
    "BUILD_WORKING_DIRECTORY",
    "BUILD_WORKSPACE_DIRECTORY",
    "JAVA_RUNFILES",
    "PYTHON_RUNFILES",
    "XML_OUTPUT_FILE",
];

fn fnv1a(text: &str) -> u64 {
    text.to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

fn windows_root(tmpdir: &Path) -> PathBuf {
    let hash = fnv1a(&tmpdir.to_string_lossy());
    let mut root = PathBuf::new();
    for component in tmpdir.components().take(2) {
        root.push(component);
    }
    root.join(format!("n{:06x}", hash >> 40))
}

fn windows_output_base(home: &Path, root: &Path) -> String {
    let hash = fnv1a(&root.to_string_lossy());
    format!(
        "--output_base={}",
        home.join(USER_ROOT)
            .join(format!("{:02x}", hash >> 56))
            .display()
    )
}

/// Settings for the nested Bazel server of one test binary.
#[derive(Clone, Debug)]
pub struct Config {
    /// The directory holding the home, the output user root and the workspaces: under `TEST_TMPDIR`, or `<drive>:\dxn\<hash>` on Windows.
    pub root: PathBuf,
    pub bazel: PathBuf,
    pub heap: String,
    pub offline: bool,
    /// The native `bazel` shim installed in the root; without it Unix falls back to a sh wrapper.
    pub shim: Option<PathBuf>,
    /// The declared downloads that make up the repository cache.
    pub cache: Vec<cache::Download<PathBuf>>,
    /// Record mode: where the cache set and the locks of this run go.
    pub record: Option<Record>,
    pub shared: Option<PathBuf>,
    pub set: Option<String>,
    pub limit: u64,
}

/// The output of a record mode run.
#[derive(Clone, Debug)]
pub struct Record {
    /// The directory that receives the cache set and the locks.
    pub dir: PathBuf,
    /// The name of the cache set.
    pub set: String,
}

impl Config {
    fn fetches(&self, shared: &Path) -> PathBuf {
        match &self.set {
            Some(set) => shared.join(SETS).join(set),
            None => shared.to_path_buf(),
        }
    }

    fn shared_fetches(&self) -> Option<PathBuf> {
        let shared = self.shared.as_deref().filter(|_| self.record.is_none())?;
        Some(self.fetches(shared))
    }

    /// Reads the settings from the test environment.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the operation fails.
    pub fn from_env() -> Result<Config, String> {
        Self::from_parts(&|name| std::env::var_os(name), &resolve_runfile)
    }

    /// Builds the settings from an environment lookup and a runfiles resolver.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the operation fails.
    pub fn from_parts(
        lookup: &dyn Fn(&str) -> Option<OsString>,
        resolve: &dyn Fn(&str, &str) -> Result<PathBuf, String>,
    ) -> Result<Config, String> {
        let text = |name: &str| lookup(name).and_then(|v| v.to_str().map(str::to_owned));
        let tmpdir = env_path(lookup, TMPDIR_ENV).ok_or_else(|| {
            format!("{TMPDIR_ENV} is not set; a nested Bazel runs only inside a test")
        })?;
        let root = if cfg!(windows) {
            windows_root(&tmpdir)
        } else {
            tmpdir.join("nested")
        };
        let heap = text("DX_NESTED_BAZEL_HEAP")
            .filter(|heap| !heap.is_empty())
            .unwrap_or_else(|| DEFAULT_HEAP.to_owned());
        let pinned = text(PINNED_ENV)
            .filter(|key| !key.is_empty())
            .ok_or_else(|| {
                format!("{PINNED_ENV} is not set; declare the test with nested_bazel_test")
            })?;
        let bazel = pinned_bazel(resolve(PINNED_ENV, &pinned)?)?;
        let shim = match text(SHIM_ENV).filter(|key| !key.is_empty()) {
            Some(key) => Some(resolve(SHIM_ENV, &key)?),
            None => None,
        };
        let mut cache = Vec::new();
        for key in text(cache::MANIFESTS_ENV)
            .unwrap_or_default()
            .split_whitespace()
        {
            let manifest = resolve(cache::MANIFESTS_ENV, key)?;
            let listed = std::fs::read_to_string(&manifest)
                .map_err(|error| format!("cannot read {}: {error}", manifest.display()))?;
            for download in cache::parse_manifest(&listed)? {
                cache.push(cache::Download {
                    file: resolve(cache::MANIFESTS_ENV, &download.file)?,
                    digest: download.digest,
                    urls: download.urls,
                });
            }
        }
        let offline = lookup("DX_NESTED_BAZEL_NETWORK").is_none_or(|v| v.is_empty());
        let set = text(CACHE_SET_ENV).filter(|set| !set.is_empty());
        let record = if offline {
            None
        } else if let Some(set) = set.clone() {
            let outputs = env_path(lookup, OUTPUTS_ENV).ok_or_else(|| {
                format!("{OUTPUTS_ENV} is not set; record mode runs only inside a test")
            })?;
            if shim.is_none() {
                return Err(format!(
                    "{SHIM_ENV} is not set; record mode needs the native shim"
                ));
            }
            Some(Record {
                dir: outputs.join("nested_cache"),
                set,
            })
        } else {
            None
        };
        let private = match text(CACHES_ENV).unwrap_or_default().as_str() {
            "" | "shared" => false,
            "private" => true,
            other => {
                return Err(format!(
                    "{CACHES_ENV}={other}: want \"shared\" or \"private\""
                ));
            }
        };
        let shared = match env_path(lookup, SHARED_ENV) {
            Some(path) if !private => Some(
                std::path::absolute(&path)
                    .map_err(|error| format!("{SHARED_ENV} {}: {error}", path.display()))?,
            ),
            _ => None,
        };
        let limit = match text(SHARED_LIMIT_ENV).filter(|limit| !limit.is_empty()) {
            Some(limit) => limit
                .parse()
                .map_err(|error| format!("{SHARED_LIMIT_ENV}={limit}: {error}"))?,
            None => shared::DEFAULT_LIMIT,
        };
        Ok(Config {
            root,
            bazel,
            heap,
            offline,
            shim,
            cache,
            record,
            shared,
            set,
            limit,
        })
    }
}

/// Resolves the runfiles key in the variable `name` to an absolute path.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
pub fn resolve_runfile(name: &str, key: &str) -> Result<PathBuf, String> {
    let found = dx_testing::rlocation(key)
        .map_err(|error| format!("{name} {key} is not in the runfiles: {error}"))?;
    std::path::absolute(&found).map_err(|error| format!("{name} {}: {error}", found.display()))
}

fn env_path(lookup: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    lookup(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Returns the pinned binary `pinned`, or an error when it is not a file.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
pub fn pinned_bazel(pinned: PathBuf) -> Result<PathBuf, String> {
    if pinned.is_file() {
        return Ok(pinned);
    }
    Err(format!("{PINNED_ENV} {} is not a file", pinned.display()))
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .map_err(|error| format!("cannot chmod {}: {error}", path.display()))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    std::fs::write(path, text).map_err(|error| format!("cannot write {}: {error}", path.display()))
}

/// Empties `root`, keeping the directory itself.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
pub fn reset(root: &Path) -> Result<(), String> {
    std::fs::create_dir_all(root)
        .map_err(|error| format!("cannot create {}: {error}", root.display()))?;
    let entries = std::fs::read_dir(root)
        .map_err(|error| format!("cannot list {}: {error}", root.display()))?;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let is_dir = std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir());
        let removed = if is_dir {
            dx_process::make_writable(&path);
            std::fs::remove_dir_all(&path)
        } else {
            // On Windows a directory symlink or junction is removed with remove_dir, never followed.
            std::fs::remove_file(&path).or_else(|error| {
                if cfg!(windows) {
                    std::fs::remove_dir(&path).map_err(|dir_error| {
                        std::io::Error::new(error.kind(), format!("{error}; {dir_error}"))
                    })
                } else {
                    Err(error)
                }
            })
        };
        removed.map_err(|error| format!("cannot remove {}: {error}", path.display()))?;
    }
    Ok(())
}

/// The real Bazel followed by every pinned nested startup option; the sidecar's contents.
#[must_use]
pub fn wrapper_argv(config: &Config, user_root: &Path, rc: &Path) -> Vec<String> {
    let mut argv = vec![
        config.bazel.to_string_lossy().into_owned(),
        format!("--output_user_root={}", user_root.display()),
    ];
    if let Some(shared) = &config.shared {
        argv.push(format!(
            "--install_base={}",
            install_base(shared, &config.bazel).display()
        ));
    }
    argv.extend([
        format!("--max_idle_secs={MAX_IDLE_SECS}"),
        format!("--host_jvm_args=-Xmx{}", config.heap),
        format!("--bazelrc={}", rc.display()),
    ]);
    argv
}

#[must_use]
pub fn install_base(shared: &Path, bazel: &Path) -> PathBuf {
    let real = std::fs::canonicalize(bazel).unwrap_or_else(|_| bazel.to_owned());
    let (len, modified) = std::fs::metadata(&real).map_or((0, 0), |meta| {
        let modified = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |elapsed| elapsed.as_nanos());
        (meta.len(), modified)
    });
    let key = dx_digest::sha256_hex(format!("{}\n{len}\n{modified}", real.display()).as_bytes());
    shared.join(INSTALL).join(key.get(..16).unwrap_or(&key))
}

/// Renders the shim's sidecar `.args` file: one argument per line, the real Bazel first.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
pub fn shim_args(argv: &[String]) -> Result<String, String> {
    let mut text = String::new();
    for arg in argv {
        if arg.contains(['\n', '\r']) {
            return Err(format!(
                "nested Bazel startup argument has a line break: {arg:?}"
            ));
        }
        text.push_str(arg);
        text.push('\n');
    }
    Ok(text)
}

/// Parses a shim `.args` file and appends the forwarded arguments: (program, args).
pub fn shim_argv(text: &str, forwarded: &[OsString]) -> Option<(OsString, Vec<OsString>)> {
    let mut lines = text
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line));
    let program = OsString::from(lines.next().filter(|line| !line.is_empty())?);
    let mut args: Vec<OsString> = lines
        .filter(|line| !line.is_empty())
        .map(OsString::from)
        .collect();
    args.extend(forwarded.iter().cloned());
    Some((program, args))
}

/// The `main` of the native `bazel` shim: runs the real Bazel from `<self>.args` with the forwarded args.
pub fn shim_main() -> i32 {
    if let Some(owner) = std::env::var_os(REAP_ENV) {
        let workspaces = std::env::args_os().nth(1).map(PathBuf::from);
        return match workspaces {
            Some(workspaces) => reap(&owner.to_string_lossy(), &workspaces),
            None => 2,
        };
    }
    let me = match std::env::current_exe() {
        Ok(me) => me,
        Err(error) => {
            eprintln!("nested bazel shim: cannot find itself: {error}");
            return 2;
        }
    };
    let sidecar = me.with_extension("args");
    let text = match std::fs::read_to_string(&sidecar) {
        Ok(text) => text,
        Err(error) => {
            eprintln!(
                "nested bazel shim: cannot read {}: {error}",
                sidecar.display()
            );
            return 2;
        }
    };
    let forwarded: Vec<OsString> = std::env::args_os().skip(1).collect();
    let Some((program, args)) = shim_argv(&text, &forwarded) else {
        eprintln!("nested bazel shim: {} names no Bazel", sidecar.display());
        return 2;
    };
    if let Ok(record) = std::fs::read_to_string(me.with_extension("record")) {
        match write_record_rc(&record) {
            Ok(log) => analyse_on_every_host(&program, &args, &forwarded, &record, &log),
            Err(error) => {
                eprintln!("nested bazel shim: {error}");
                return 2;
            }
        }
    }
    let mut command = Command::new(&program);
    command.args(&args);
    run_launcher(command, &program)
}

/// Writes the rc file of one call from a `.record` sidecar: the rc path, the log directory, then
/// the host platform repository. Returns the log path the rc names.
fn write_record_rc(record: &str) -> Result<PathBuf, String> {
    let mut lines = record.lines();
    let (Some(rc), Some(logs)) = (lines.next(), lines.next()) else {
        return Err("the .record sidecar needs an rc path and a log directory".to_owned());
    };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    std::fs::create_dir_all(logs).map_err(|error| format!("cannot create {logs}: {error}"))?;
    let log = Path::new(logs).join(format!("{}-{nanos}.log", std::process::id()));
    write(
        Path::new(rc),
        &format!(
            "common --experimental_workspace_rules_log_file={}\n",
            slashed(&log)
        ),
    )?;
    Ok(log)
}

/// Claims the analysis passes of `forwarded` in the current directory and its `MODULE.bazel`;
/// false when an earlier call of this record already ran them.
fn first_call(log: &Path, forwarded: &[OsString]) -> bool {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    std::env::current_dir().ok().hash(&mut hasher);
    std::fs::read("MODULE.bazel").ok().hash(&mut hasher);
    forwarded.hash(&mut hasher);
    let Some(logs) = log.parent() else {
        return true;
    };
    let mut claims = logs.as_os_str().to_owned();
    claims.push("-passes");
    let claims = PathBuf::from(claims);
    if std::fs::create_dir_all(&claims).is_err() {
        return true;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(claims.join(format!("{:016x}", hasher.finish())))
        .is_ok()
}

/// A startup flag that gives the analysis passes their own server, so the state a test measures on
/// its server stays that of its own commands. Bazel takes the last `--output_base`, so it goes
/// after the forwarded startup flags.
fn pass_output_base(startup: &[OsString]) -> Option<String> {
    let root = startup
        .iter()
        .find_map(|arg| arg.to_str()?.strip_prefix("--output_user_root="))?;
    let workspace = std::env::current_dir().ok()?;
    let hash = fnv1a(&workspace.to_string_lossy());
    Some(format!("--output_base={root}/p{:08x}", hash >> 32))
}

/// Runs the analysis passes of `hosts::passes` before the call itself, so the record lists what
/// every host platform downloads; their output and exit codes do not reach the caller.
fn analyse_on_every_host(
    program: &OsString,
    startup: &[OsString],
    forwarded: &[OsString],
    record: &str,
    log: &Path,
) {
    let Some(repo) = record.lines().nth(2) else {
        return;
    };
    let named = |platform: &str| {
        let mut name = log.as_os_str().to_owned();
        name.push(format!("-{platform}"));
        slashed(Path::new(&name))
    };
    if !first_call(log, forwarded) {
        return;
    }
    let fixed = startup.strip_suffix(forwarded).unwrap_or(startup);
    let base: Vec<String> = pass_output_base(fixed).into_iter().collect();
    for pass in hosts::passes(forwarded, &base, Path::new(repo), &named) {
        let status = Command::new(program)
            .args(fixed)
            .args(&pass)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if let Err(error) = status {
            eprintln!(
                "nested bazel shim: cannot run {}: {error}",
                program.to_string_lossy()
            );
        }
    }
}

#[cfg(unix)]
fn run_launcher(mut command: Command, program: &std::ffi::OsStr) -> i32 {
    use std::os::unix::process::CommandExt;
    let error = command.exec();
    eprintln!(
        "nested bazel shim: cannot run {}: {error}",
        program.to_string_lossy()
    );
    127
}

#[cfg(not(unix))]
fn run_launcher(mut command: Command, program: &std::ffi::OsStr) -> i32 {
    // No kill-on-close job here: the Bazel server must outlive each client command.
    match command.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            eprintln!(
                "nested bazel shim: cannot run {}: {error}",
                program.to_string_lossy()
            );
            127
        }
    }
}

/// Copies the shim to `dst` unless it is already identical, moving a busy old copy aside on Windows.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
pub fn install_shim(src: &Path, dst: &Path) -> Result<(), String> {
    let wanted =
        std::fs::read(src).map_err(|error| format!("cannot read {}: {error}", src.display()))?;
    if std::fs::read(dst).is_ok_and(|have| have == wanted) {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        clean_old_shims(parent, dst);
    }
    if std::fs::symlink_metadata(dst).is_ok() {
        make_file_writable(dst);
        if std::fs::remove_file(dst).is_err() {
            // A running bazel.exe cannot be deleted or overwritten, but it can be renamed.
            let aside = old_shim(dst, std::process::id());
            std::fs::rename(dst, &aside)
                .map_err(|error| format!("cannot move {} aside: {error}", dst.display()))?;
        }
    }
    std::fs::write(dst, &wanted)
        .map_err(|error| format!("cannot write {}: {error}", dst.display()))?;
    make_file_writable(dst);
    make_executable(dst)
}

fn old_shim(dst: &Path, pid: u32) -> PathBuf {
    let mut name = dst.file_name().unwrap_or_default().to_owned();
    name.push(format!(".old-{pid}"));
    dst.with_file_name(name)
}

/// Removes the moved-aside copies of earlier claims; a still-running one stays until next time.
fn clean_old_shims(dir: &Path, dst: &Path) {
    let Some(name) = dst
        .file_name()
        .map(|name| format!("{}.old-", name.to_string_lossy()))
    else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if entry.file_name().to_string_lossy().starts_with(&name) {
            make_file_writable(&entry.path());
            dx_atomic_fs::discard_file(entry.path());
        }
    }
}

fn make_file_writable(path: &Path) {
    if let Ok(meta) = std::fs::metadata(path) {
        let mut permissions = meta.permissions();
        if permissions.readonly() {
            #[expect(
                clippy::permissions_set_readonly_false,
                reason = "the file must be writable"
            )]
            permissions.set_readonly(false);
            if let Err(error) = std::fs::set_permissions(path, permissions) {
                eprintln!("cannot make {} writable: {error}", path.display());
            }
        }
    }
}

/// Renders the bazelrc every nested command reads last.
#[must_use]
pub fn bazelrc(config: &Config, downloader: &Path, repository_cache: &Path) -> String {
    let mut text = format!("common --local_resources=cpu={CPUS}\n");
    if config.offline {
        text.push_str(&format!(
            "common --downloader_config={}\n",
            slashed(downloader)
        ));
        text.push_str("common --lockfile_mode=error\n");
    }
    if config.record.is_some() {
        text.push_str("common --lockfile_mode=update\n");
        text.push_str(&format!(
            "try-import {}\n",
            slashed(&record_rc(&config.root))
        ));
    }
    match &config.shared {
        Some(shared) => {
            text.push_str(&format!(
                "common --disk_cache={}\n",
                slashed(&shared.join(DISK_CACHE))
            ));
            text.push_str(&format!(
                "common --experimental_disk_cache_gc_max_size={DISK_CACHE_GC_MAX_SIZE}\n"
            ));
            text.push_str("common --experimental_disk_cache_gc_idle_delay=1s\n");
            if let Some(fetches) = config.shared_fetches() {
                text.push_str(&format!(
                    "common --repo_contents_cache={}\n",
                    slashed(&fetches.join(REPO_CONTENTS))
                ));
            }
        }
        None => text.push_str("common --disk_cache=\n"),
    }
    text.push_str("common --remote_cache=\n");
    text.push_str(&format!(
        "common --repository_cache={}\n",
        slashed(repository_cache)
    ));
    text.push_str("common --repo_env=BAZEL_HTTP_RULES_URLS_AS_DEFAULT_CANONICAL_ID=0\n");
    text.push_str("build --spawn_strategy=local\n");
    text
}

fn record_rc(home: &Path) -> PathBuf {
    home.join("record.rc")
}

/// Bazel reads a backslash in a bazelrc as an escape, so Windows paths use slashes.
fn slashed(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

#[cfg(unix)]
#[expect(unsafe_code, reason = "kill has no safe std API")]
mod signal {
    pub const SIGTERM: i32 = 15;
    pub const SIGKILL: i32 = 9;

    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }

    pub fn send(pid: u32, sig: i32) -> bool {
        let Ok(pid) = i32::try_from(pid) else {
            return false;
        };
        // SAFETY: kill only reads its integer arguments.
        unsafe { kill(pid, sig) == 0 }
    }

    pub fn alive(pid: u32) -> bool {
        send(pid, 0)
    }

    #[cfg(target_os = "linux")]
    const STOP: i32 = 19;
    #[cfg(target_os = "linux")]
    const CONT: i32 = 18;
    #[cfg(not(target_os = "linux"))]
    const STOP: i32 = 17;
    #[cfg(not(target_os = "linux"))]
    const CONT: i32 = 19;

    pub fn suspend(pid: u32) -> bool {
        send(pid, STOP)
    }

    pub fn resume(pid: u32) -> bool {
        send(pid, CONT)
    }
}

#[cfg(windows)]
mod signal {
    use dx_os_sys::win32;
    use std::os::windows::io::AsHandle;

    pub const SIGTERM: i32 = 15;
    pub const SIGKILL: i32 = 9;

    /// Terminates `pid`; Windows has no graceful signal for a console-less server, so both kill.
    pub fn send(pid: u32, _sig: i32) -> bool {
        win32::terminate(pid, 1).is_ok()
    }

    /// A process is alive while its handle is unsignaled; an exit code of 259 cannot fool this.
    pub fn alive(pid: u32) -> bool {
        win32::open(pid, win32::Access::Wait)
            .and_then(|process| win32::is_running(process.as_handle()))
            .unwrap_or(false)
    }

    pub fn suspend(pid: u32) -> bool {
        win32::suspend(pid).is_ok()
    }

    pub fn resume(pid: u32) -> bool {
        win32::resume(pid).is_ok()
    }
}

#[cfg(not(any(unix, windows)))]
mod signal {
    pub const SIGTERM: i32 = 15;
    pub const SIGKILL: i32 = 9;

    pub fn send(_pid: u32, _sig: i32) -> bool {
        false
    }

    pub fn alive(_pid: u32) -> bool {
        false
    }

    pub fn suspend(_pid: u32) -> bool {
        false
    }

    pub fn resume(_pid: u32) -> bool {
        false
    }
}

/// A process frozen by `suspend`; it is resumed on drop.
pub struct Suspended {
    pid: u32,
    held: bool,
}

/// Freezes every thread of `pid` until the guard resumes or drops.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
pub fn suspend(pid: u32) -> Result<Suspended, String> {
    if signal::suspend(pid) {
        Ok(Suspended { pid, held: true })
    } else {
        Err(format!("cannot suspend process {pid}"))
    }
}

impl Suspended {
    /// Resumes the process now; later calls and the drop do nothing.
    pub fn resume(&mut self) -> bool {
        let done = self.held && signal::resume(self.pid);
        self.held = false;
        done
    }
}

impl Drop for Suspended {
    fn drop(&mut self) {
        self.resume();
    }
}

/// Reports whether `pid` is a live process.
#[must_use]
pub fn alive(pid: u32) -> bool {
    #[cfg(windows)]
    return signal::alive(pid);
    #[cfg(not(windows))]
    alive_unix(pid)
}

#[cfg(not(windows))]
fn alive_unix(pid: u32) -> bool {
    signal::alive(pid) && !dx_process::procs::zombie(pid)
}

/// One sweep's view of the process table as `(pid, command line)`.
struct Processes {
    table: Vec<(u32, String)>,
}

impl Processes {
    #[cfg(unix)]
    fn snapshot() -> Processes {
        Processes {
            table: dx_process::procs::command_line_table(),
        }
    }

    #[cfg(windows)]
    fn snapshot() -> Processes {
        Processes {
            table: dx_process::procs::command_lines()
                .into_iter()
                .map(|info| (info.pid, info.command_line))
                .collect(),
        }
    }

    #[cfg(not(any(unix, windows)))]
    fn snapshot() -> Processes {
        Processes { table: Vec::new() }
    }

    /// Reports whether `pid` is a live, non-zombie process.
    fn alive(&self, pid: u32) -> bool {
        alive(pid)
    }

    fn command_line(&self, pid: u32) -> Option<String> {
        self.table
            .iter()
            .find(|(each, _)| *each == pid)
            .map(|(_, line)| line.clone())
    }

    fn pids(&self) -> Vec<u32> {
        self.table.iter().map(|(pid, _)| *pid).collect()
    }
}

/// Normalizes a path or command line for matching: `/` separators, no `\\?\` prefix, and no case on Windows.
fn normalized(text: &str) -> String {
    let text = dx_path::without_verbatim_in(&text.replace('\\', "/"));
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

/// Reports whether `cmdline` names `dir` (after `flag`, when given) as a whole path, quoted or not.
fn names_dir(cmdline: &str, flag: &str, dir: &str) -> bool {
    let line = normalized(cmdline);
    let dir = normalized(dir);
    let dir = dir.trim_end_matches('/');
    if dir.is_empty() {
        return false;
    }
    let needle = format!("{flag}{dir}");
    let mut from = 0;
    while let Some(found) = line.get(from..).and_then(|rest| rest.find(&needle)) {
        let at = from + found;
        let step = needle.chars().next().map_or(1, char::len_utf8);
        let Some((head, tail)) = line.split_at_checked(at) else {
            return false;
        };
        let Some(rest) = tail.strip_prefix(needle.as_str()) else {
            return false;
        };
        let before = head.chars().next_back();
        let after = rest.chars().next();
        let starts = flag.is_empty() || before.is_none_or(|c| matches!(c, ' ' | '"' | '\0' | '\t'));
        let ends = after.is_none_or(|c| matches!(c, '/' | '"' | ' ' | '\0' | '\t'));
        if starts && ends {
            return true;
        }
        from = at + step;
    }
    false
}

fn owned_in(processes: &Processes, pid: u32, user_root: &Path) -> bool {
    processes
        .command_line(pid)
        .is_some_and(|line| names_dir(&line, "", &user_root.to_string_lossy()))
}

#[cfg(test)]
#[cfg_attr(not(unix), expect(dead_code, reason = "only the unix tests call it"))]
fn owned_by(pid: u32, user_root: &Path) -> bool {
    owned_in(&Processes::snapshot(), pid, user_root)
}

/// Lists the live Bazel servers under one output user root.
#[must_use]
pub fn servers(user_root: &Path) -> Vec<u32> {
    servers_from(&Processes::snapshot(), user_root)
}

fn servers_from(processes: &Processes, user_root: &Path) -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir(user_root) else {
        return Vec::new();
    };
    let mut pids: Vec<u32> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            std::fs::read_to_string(entry.path().join("server/server.pid.txt")).ok()
        })
        .filter_map(|text| text.trim().parse::<u32>().ok())
        .filter(|pid| processes.alive(*pid) && owned_in(processes, *pid, user_root))
        .collect();
    pids.sort_unstable();
    pids
}

fn wait_gone(pids: &[u32], limit: Duration) -> Vec<u32> {
    let deadline = Instant::now() + limit;
    pids.iter()
        .copied()
        .filter(|pid| {
            let left = deadline.saturating_duration_since(Instant::now());
            !dx_os_sys::exit::wait_gone(*pid, left).unwrap_or(false) && alive(*pid)
        })
        .collect()
}

fn workspace_prefixes(workspaces: &Path) -> Vec<String> {
    let mut prefixes = vec![workspaces.to_string_lossy().into_owned()];
    if let Ok(real) = std::fs::canonicalize(workspaces) {
        prefixes.push(real.to_string_lossy().into_owned());
    }
    prefixes
}

fn in_workspaces(cmdline: &str, prefixes: &[String]) -> bool {
    prefixes
        .iter()
        .any(|prefix| names_dir(cmdline, "--workspace_directory=", prefix))
}

/// Lists the live Bazel servers whose workspace is under `workspaces`, whatever their output root.
#[must_use]
pub fn servers_in_workspaces(workspaces: &Path) -> Vec<u32> {
    servers_in_workspaces_from(&Processes::snapshot(), workspaces)
}

fn servers_in_workspaces_from(processes: &Processes, workspaces: &Path) -> Vec<u32> {
    let prefixes = workspace_prefixes(workspaces);
    let own = std::process::id();
    let mut pids: Vec<u32> = processes
        .pids()
        .into_iter()
        .filter(|pid| *pid != own && processes.alive(*pid))
        .filter(|pid| {
            processes
                .command_line(*pid)
                .is_some_and(|line| in_workspaces(&line, &prefixes))
        })
        .collect();
    pids.sort_unstable();
    pids
}

/// Lists the servers under `user_root` or with a workspace under `workspaces`, from one snapshot.
fn slot_servers(user_root: &Path, workspaces: &Path) -> Vec<u32> {
    let processes = Processes::snapshot();
    let mut pids = servers_from(&processes, user_root);
    pids.extend(servers_in_workspaces_from(&processes, workspaces));
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// Reports whether `cmdline` still belongs to the slot, so a reused pid is never terminated.
fn slot_owns(cmdline: &str, user_root: &Path, workspaces: &Path) -> bool {
    names_dir(cmdline, "", &user_root.to_string_lossy())
        || in_workspaces(cmdline, &workspace_prefixes(workspaces))
}

/// Stops every server of the slot and returns the ones that survive.
fn kill_slot_servers(user_root: &Path, workspaces: &Path) -> Vec<u32> {
    kill_pids(slot_servers(user_root, workspaces), &|line| {
        slot_owns(line, user_root, workspaces)
    })
}

/// Stops every server under `user_root` and returns the ones that survive.
#[must_use]
pub fn kill_servers(user_root: &Path) -> Vec<u32> {
    let root = user_root.to_string_lossy();
    kill_pids(servers(user_root), &|line| names_dir(line, "", &root))
}

/// Stops every server whose workspace is under `workspaces` and returns the ones that survive.
#[must_use]
pub fn kill_servers_in_workspaces(workspaces: &Path) -> Vec<u32> {
    let prefixes = workspace_prefixes(workspaces);
    kill_pids(servers_in_workspaces(workspaces), &|line| {
        in_workspaces(line, &prefixes)
    })
}

/// Stops `pids`; `still_ours` re-checks each command line on Windows, where pids are reused fast.
fn kill_pids(mut pids: Vec<u32>, still_ours: &dyn Fn(&str) -> bool) -> Vec<u32> {
    pids.sort_unstable();
    pids.dedup();
    if pids.is_empty() {
        return pids;
    }
    if cfg!(windows) {
        let processes = Processes::snapshot();
        pids.retain(|pid| {
            processes
                .command_line(*pid)
                .is_some_and(|line| still_ours(&line))
        });
    }
    for pid in &pids {
        signal::send(*pid, signal::SIGTERM);
    }
    let left = wait_gone(&pids, Duration::from_secs(5));
    for pid in &left {
        signal::send(*pid, signal::SIGKILL);
    }
    wait_gone(&left, Duration::from_secs(5))
}

fn stripped(key: &str) -> bool {
    STRIPPED.contains(&key)
        || STRIPPED_PREFIXES
            .iter()
            .any(|prefix| key.starts_with(prefix))
}

/// One nested Bazel server: its root under `TEST_TMPDIR`, its output user root and its workspace.
pub struct Server {
    config: Config,
    home: PathBuf,
    reaper: Option<Child>,
    lease: Option<shared::Lease>,
}

impl Server {
    /// Lays out the configured root: the wrapper, the rc file and the repository cache.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the operation fails.
    pub fn acquire(config: Config) -> Result<Server, String> {
        let home = config.root.clone();
        let mut server = Server {
            config,
            home,
            reaper: None,
            lease: None,
        };
        if cfg!(windows) {
            reset(&server.home)?;
        }
        for dir in [server.home.join(WORKSPACES), server.home.join(HOME_DIR)] {
            std::fs::create_dir_all(&dir)
                .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
        }
        kill_slot_servers(&server.user_root(), &server.home.join(WORKSPACES));
        let rc = server.home.join("bazelrc");
        let downloader = server.home.join("downloader.cfg");
        if let Some(root) = server.config.shared.clone() {
            let fetches = server
                .config
                .shared_fetches()
                .unwrap_or_else(|| server.home.clone());
            let holds = shared::Holds {
                install: install_base(&root, &server.config.bazel),
                downloads: fetches.join(REPOSITORY_CACHE),
                fetched: fetches.join(REPO_CONTENTS),
            };
            match shared::lease(&root, server.config.limit, &holds) {
                Ok(lease) => server.lease = Some(lease),
                Err(error) => {
                    eprintln!("nested bazel: {error}; using private caches");
                    server.config.shared = None;
                }
            }
        }
        let repository_cache = server.repository_cache();
        if server.config.record.is_none() {
            cache::install(&repository_cache, &server.config.cache)?;
        }
        write(&downloader, DOWNLOADER)?;
        write(
            &rc,
            &bazelrc(&server.config, &downloader, &repository_cache),
        )?;
        let launcher = server.config.shim.clone().ok_or_else(|| {
            format!(
                "{SHIM_ENV} is not set; nested Bazel needs the native shim (add NESTED_BAZEL_DATA and NESTED_BAZEL_ENV)"
            )
        })?;
        let wrapper = server.wrapper();
        let argv = wrapper_argv(&server.config, &server.user_root(), &rc);
        install_shim(&launcher, &wrapper)?;
        write(&wrapper.with_extension("args"), &shim_args(&argv)?)?;
        if server.config.record.is_some() {
            let logs = server.home.join(RECORD_LOGS);
            let rc = record_rc(&server.home);
            write(&rc, "")?;
            let hosts = server.home.join(RECORD_HOSTS);
            write(&hosts.join("REPO.bazel"), "")?;
            write(&hosts.join("BUILD.bazel"), &hosts::build_file())?;
            write(
                &wrapper.with_extension("record"),
                &format!(
                    "{}\n{}\n{}\n",
                    rc.display(),
                    logs.display(),
                    hosts.display()
                ),
            )?;
        }
        server.reaper = spawn_reaper(
            &wrapper,
            std::process::id(),
            &server.home,
            reaper_log(&server.home),
        );
        Ok(server)
    }

    #[must_use]
    pub fn repository_cache(&self) -> PathBuf {
        self.config
            .shared_fetches()
            .unwrap_or_else(|| self.home.clone())
            .join(REPOSITORY_CACHE)
    }

    #[must_use]
    pub fn home(&self) -> &Path {
        &self.home
    }

    #[must_use]
    pub fn user_root(&self) -> PathBuf {
        self.home.join(USER_ROOT)
    }

    #[must_use]
    pub fn wrapper(&self) -> PathBuf {
        wrapper_at(&self.home)
    }

    fn workspace(&self) -> PathBuf {
        self.home.join(WORKSPACES).join(WORKSPACE)
    }

    /// Empties the slot workspace for the next case, keeping its server.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the operation fails.
    pub fn enter(&mut self) -> Result<PathBuf, String> {
        let root = self.workspace();
        keep_recorded(&self.home, &root)?;
        reset(&root)?;
        Ok(root)
    }

    /// Lists the live servers this slot owns.
    #[must_use]
    pub fn servers(&self) -> Vec<u32> {
        slot_servers(&self.user_root(), &self.home.join(WORKSPACES))
    }

    /// Stops the server and returns any that survive.
    pub fn shutdown(&mut self) -> Vec<u32> {
        let root = self.workspace();
        if root.is_dir() && !self.servers().is_empty() {
            drop(self.bazel_command(&root, &["shutdown"]).output());
        }
        kill_slot_servers(&self.user_root(), &self.home.join(WORKSPACES))
    }

    /// Builds a command for `bin` that reaches Bazel only through this server.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the operation fails.
    pub fn command(&self, bin: &Path, envs: &[(&str, &str)]) -> Result<Command, String> {
        self.command_with_front(bin, envs, &[])
    }

    /// Like `command`, with the `front` directories ahead of the server's `bin` on `PATH`.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the operation fails.
    pub fn command_with_front(
        &self,
        bin: &Path,
        envs: &[(&str, &str)],
        front: &[&Path],
    ) -> Result<Command, String> {
        let mut command = dx_testing::command_for(bin, &[])
            .map_err(|error| format!("cannot prepare {}: {error}", bin.display()))?;
        apply_env_at(&self.home, &mut command, envs, front);
        Ok(command)
    }

    /// Builds a `bazel` command in `root` with the startup options dx uses.
    #[must_use]
    pub fn bazel_command(&self, root: &Path, args: &[&str]) -> Command {
        bazel_command_at(&self.home, root, args, &[])
    }
}

#[cfg(target_os = "macos")]
const MACOS_SYSTEM_DIRS: [&str; 2] = ["/usr/bin", "/bin"];

const fn sh_toolchain_applies() -> bool {
    !cfg!(target_os = "linux") && !SH_TOOLCHAIN_PATH.is_empty()
}

fn apply_env_at(home: &Path, command: &mut Command, envs: &[(&str, &str)], front: &[&Path]) {
    let explicit: Vec<OsString> = command
        .get_envs()
        .filter(|(_, value)| value.is_some())
        .map(|(key, _)| key.to_owned())
        .collect();
    for (key, _) in std::env::vars_os() {
        if stripped(&key.to_string_lossy()) && !explicit.contains(&key) {
            command.env_remove(&key);
        }
    }
    let user_home = home.join(HOME_DIR);
    command.env("HOME", &user_home);
    command.env("USERPROFILE", &user_home);
    if sh_toolchain_applies() {
        command.env("BAZEL_SH", SH_TOOLCHAIN_PATH);
    }
    let mut path = None;
    for (key, value) in envs {
        if *key == "PATH" {
            path = Some(OsString::from(value));
        } else {
            command.env(key, value);
        }
    }
    let path = path.unwrap_or_else(|| OsString::from(NO_PATH));
    let mut dirs: Vec<PathBuf> = front.iter().map(|dir| dir.to_path_buf()).collect();
    dirs.push(home.join("bin"));
    dirs.extend(std::env::split_paths(&path));
    #[cfg(windows)]
    if let Ok(system) = dx_os_sys::win32::system_dirs() {
        dirs.extend(system);
    }
    #[cfg(target_os = "macos")]
    dirs.extend(MACOS_SYSTEM_DIRS.iter().map(PathBuf::from));
    if let Ok(joined) = std::env::join_paths(dirs) {
        command.env("PATH", joined);
    }
}

/// The `bazel` every nested command runs: `bin/bazel` in the slot, `bin/bazel.exe` on Windows.
fn wrapper_at(home: &Path) -> PathBuf {
    home.join("bin")
        .join(format!("bazel{}", std::env::consts::EXE_SUFFIX))
}

fn bazel_command_at(home: &Path, root: &Path, args: &[&str], envs: &[(&str, &str)]) -> Command {
    let mut command = Command::new(wrapper_at(home));
    command.current_dir(root).args(STARTUP);
    if cfg!(windows) {
        command.arg(windows_output_base(home, root));
    }
    command.args(args);
    apply_env_at(home, &mut command, envs, &[]);
    command
}

/// Names the environment variable that makes the shim watch an owner pid instead of running Bazel.
const REAP_ENV: &str = "DX_NESTED_REAP";

/// Names the file in the slot home that receives the reaper's stderr.
const REAPER_LOG: &str = "reaper.log";
const REAPER_WAITING: &str = "nested bazel reaper: waiting for owner";

/// Starts a detached shim that sweeps the slot's workspaces once `owner` is gone, however it died.
#[cfg(unix)]
fn spawn_reaper(
    launcher: &Path,
    owner: u32,
    home: &Path,
    stderr: std::process::Stdio,
) -> Option<Child> {
    use std::os::unix::process::CommandExt;
    let workspaces = home.join(WORKSPACES);
    Command::new(launcher)
        .env(REAP_ENV, owner.to_string())
        .arg(&workspaces)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(stderr)
        .process_group(0)
        .spawn()
        .ok()
}

#[cfg(windows)]
fn spawn_reaper(
    launcher: &Path,
    owner: u32,
    home: &Path,
    stderr: std::process::Stdio,
) -> Option<Child> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let workspaces = home.join(WORKSPACES);
    Command::new(launcher)
        .env(REAP_ENV, owner.to_string())
        .arg(&workspaces)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(stderr)
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .ok()
}

/// Opens the reaper's stderr log in the slot home, truncated on each acquire.
fn reaper_log(home: &Path) -> std::process::Stdio {
    std::fs::File::create(home.join(REAPER_LOG))
        .map_or_else(|_| std::process::Stdio::null(), Into::into)
}

#[cfg(not(any(unix, windows)))]
fn spawn_reaper(
    _launcher: &Path,
    _owner: u32,
    _home: &Path,
    _stderr: std::process::Stdio,
) -> Option<Child> {
    None
}

/// The reaper: waits for `owner` to exit, then stops every server under `workspaces`.
fn reap(owner: &str, workspaces: &Path) -> i32 {
    let Ok(owner) = owner.parse::<u32>() else {
        eprintln!("nested bazel shim: {REAP_ENV} is not a pid");
        return 2;
    };
    eprintln!("{REAPER_WAITING} {owner}");
    loop {
        match dx_os_sys::exit::wait_gone(owner, Duration::from_secs(3600)) {
            Ok(true) => break,
            Ok(false) => {}
            Err(error) => {
                eprintln!("nested bazel reaper: cannot wait for owner {owner}: {error}");
                return 2;
            }
        }
    }
    let real = std::fs::canonicalize(workspaces).unwrap_or_else(|_| workspaces.to_path_buf());
    eprintln!(
        "nested bazel reaper: owner {owner} is gone; sweeping {} and {}",
        workspaces.display(),
        real.display()
    );
    for root in [workspaces, real.as_path()] {
        let seen = servers_in_workspaces(root);
        let left = kill_servers_in_workspaces(root);
        eprintln!(
            "nested bazel reaper: {}: saw {seen:?}, survivors {left:?}",
            root.display()
        );
    }
    0
}

impl Drop for Server {
    fn drop(&mut self) {
        let left = self.shutdown();
        if let Some(mut reaper) = self.reaper.take() {
            drop(reaper.kill());
            drop(reaper.wait());
        }
        if !left.is_empty() {
            eprintln!("nested Bazel servers survived shutdown: {left:?}");
        }
    }
}

const DOWNLOADER: &str = "block *\n";
const STALE_LOCK: &str = "--lockfile_mode=update";
const BLOCKED: &str = "Configured URL rewriter blocked all URLs:";

/// Explains a failed offline run whose download the nested downloader blocked.
fn blocked_download(offline: bool, run: &Run) -> Option<String> {
    if !offline || run.status.success() {
        return None;
    }
    let combined = run.combined();
    if let Some(line) = combined.lines().find(|line| line.contains(STALE_LOCK)) {
        return Some(format!(
            "{}\nthe checked-in consumer lock is stale; re-record it with `tools/dx run //tools/testing:locks`",
            line.trim()
        ));
    }
    let line = combined.lines().find(|line| line.contains(BLOCKED))?;
    Some(format!(
        "{}\nthe URL is not in the test's nested_repository_cache sets; add the set or re-record the sets with `tools/dx run //tools/testing:locks`",
        line.trim()
    ))
}

/// The shortest per-command limit.
const CALL_DEADLINE_FLOOR: Duration = Duration::from_secs(if cfg!(windows) { 1500 } else { 300 });

/// Time kept between a killed command and the test's own timeout.
const CALL_DEADLINE_MARGIN: Duration = Duration::from_secs(30);

/// The longest one captured command may run: the test's `TEST_TIMEOUT` less a margin, never under the floor.
fn call_deadline(test_timeout: Option<&str>) -> Duration {
    test_timeout
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(|secs| Duration::from_secs(secs).saturating_sub(CALL_DEADLINE_MARGIN))
        .map_or(CALL_DEADLINE_FLOOR, |limit| limit.max(CALL_DEADLINE_FLOOR))
}

/// Runs `command` with stdin null and both streams captured; past `limit` the owned tree is stopped.
/// A Bazel server the command starts may outlive it.
fn output_within(command: &mut Command, limit: Duration) -> Result<Run, String> {
    use dx_process::lifecycle::{
        CapturePolicy, ChildOutcome, CleanupBudget, Descendants, run_command_until,
    };
    let outcome = run_command_until(
        command,
        &CapturePolicy {
            max_bytes: usize::MAX,
        },
        limit,
        Descendants::Detachable,
        CleanupBudget::STANDARD,
        &|| None,
    )
    .map_err(|error| format!("{command:?} did not start: {error}"))?;
    match outcome {
        ChildOutcome::Finished {
            exit,
            stdout,
            stderr,
        } => Ok(Run {
            status: exit_status(exit),
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        }),
        ChildOutcome::TimedOut | ChildOutcome::OutputTooLarge { .. } => Err(format!(
            "{command:?} did not finish within {}s and was stopped",
            limit.as_secs()
        )),
    }
}

#[cfg(unix)]
fn exit_status(exit: dx_process::lifecycle::Exit) -> std::process::ExitStatus {
    use dx_process::lifecycle::Exit;
    use std::os::unix::process::ExitStatusExt;
    match exit {
        Exit::Code(code) => std::process::ExitStatus::from_raw((code & 0xff) << 8),
        Exit::Signal(signal) => std::process::ExitStatus::from_raw(signal),
    }
}

#[cfg(windows)]
fn exit_status(exit: dx_process::lifecycle::Exit) -> std::process::ExitStatus {
    use std::os::windows::process::ExitStatusExt;
    let code = exit.code().unwrap_or(1);
    std::process::ExitStatus::from_raw(code.cast_unsigned())
}

#[track_caller]
#[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
fn capture(mut command: Command, what: &str, offline: bool) -> Run {
    let limit = call_deadline(std::env::var("TEST_TIMEOUT").ok().as_deref());
    let run =
        output_within(&mut command, limit).unwrap_or_else(|error| panic!("run {what}: {error}"));
    if let Some(message) = blocked_download(offline, &run) {
        panic!("nested bazel: {message}");
    }
    run
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);
static RELEASE: Once = Once::new();

/// Registers [`release`] to run at exit; on Windows it runs only when every test passes.
#[cfg(any(unix, windows))]
#[expect(unsafe_code, reason = "atexit has no safe std API")]
fn release_at_exit() {
    unsafe extern "C" {
        fn atexit(callback: extern "C" fn()) -> i32;
    }
    // SAFETY: release_hook is a plain extern "C" fn with static lifetime.
    unsafe {
        atexit(release_hook);
    }
}

#[cfg(not(any(unix, windows)))]
fn release_at_exit() {}

extern "C" fn release_hook() {
    release();
}

/// Stops the shared server of this process and frees its slot.
pub fn release() {
    let taken = match SERVER.try_lock() {
        Ok(mut guard) => guard.take(),
        Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner().take(),
        Err(std::sync::TryLockError::WouldBlock) => None,
    };
    if let Some(server) = &taken
        && let Err(error) = finish_record(server)
    {
        eprintln!("nested bazel: record mode: {error}");
        std::process::abort();
    }
    drop(taken);
}

static RECORDED: Mutex<Vec<(String, PathBuf)>> = Mutex::new(Vec::new());

/// The recorded stems whose locks `consumer_locks` writes: record mode lists only their downloads.
static UNWRITTEN: Mutex<std::collections::BTreeSet<String>> =
    Mutex::new(std::collections::BTreeSet::new());

fn unwritten() -> std::collections::BTreeSet<String> {
    UNWRITTEN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// True when the test runs online with a cache set: the run records the set and the locks.
#[must_use]
pub fn recording() -> bool {
    let set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    set("DX_NESTED_BAZEL_NETWORK") && set(CACHE_SET_ENV)
}

fn read_dir_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// Writes the cache set and the locks of a record mode run into the record directory.
fn finish_record(server: &Server) -> Result<(), String> {
    let Some(record) = server.config.record.as_ref() else {
        return Ok(());
    };
    let roots = std::mem::take(&mut *RECORDED.lock().unwrap_or_else(PoisonError::into_inner));
    write_record(
        record,
        &roots,
        &server.repository_cache(),
        &server.home.join(RECORD_LOGS),
        &server.user_root(),
        &unwritten(),
        false,
    )
}

fn keep_recorded(home: &Path, root: &Path) -> Result<(), String> {
    let mut roots = RECORDED.lock().unwrap_or_else(PoisonError::into_inner);
    for (index, (_, recorded)) in roots.iter_mut().enumerate() {
        if recorded != root {
            continue;
        }
        let kept = home.join(RECORDED_ROOTS).join(index.to_string());
        reset(&kept)?;
        for file in ["MODULE.bazel", "MODULE.bazel.lock"] {
            match std::fs::copy(root.join(file), kept.join(file)) {
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("cannot keep {file}: {error}")),
            }
        }
        *recorded = kept;
    }
    Ok(())
}

/// Rewrites the record from every workspace recorded so far; a workspace without a lock yet is skipped.
fn flush_record(server: &Server) -> Result<(), String> {
    let Some(record) = server.config.record.as_ref() else {
        return Ok(());
    };
    let roots = RECORDED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    write_record(
        record,
        &roots,
        &server.repository_cache(),
        &server.home.join(RECORD_LOGS),
        &server.user_root(),
        &unwritten(),
        true,
    )
}

/// The file `path` of the first output base under `user_root` that has it, or empty.
fn output_base_text(user_root: &Path, path: &str) -> String {
    read_dir_files(user_root)
        .iter()
        .find_map(|base| std::fs::read_to_string(base.join(path)).ok())
        .unwrap_or_default()
}

/// Writes `<set>.txt` and a lock per stem of `roots` but `unwritten` into the record directory.
fn write_record(
    record: &Record,
    roots: &[(String, PathBuf)],
    repository_cache: &Path,
    logs: &Path,
    user_root: &Path,
    unwritten: &std::collections::BTreeSet<String>,
    skip_missing: bool,
) -> Result<(), String> {
    if roots.is_empty() {
        return Ok(());
    }
    let fetched = |sha256: &str| std::fs::read(cache::entry(repository_cache, sha256)).ok();
    let mut entries: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::default();
    let mut locks: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::default();
    for (stem, root) in roots {
        let path = root.join("MODULE.bazel.lock");
        let lock = match std::fs::read_to_string(&path) {
            Ok(lock) => lock,
            Err(error) if skip_missing && error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
        };
        if locks.get(stem).is_some_and(|seen| *seen != lock) {
            return Err(format!(
                "the lock {stem} was recorded twice with different content"
            ));
        }
        let module_path = root.join("MODULE.bazel");
        let module = std::fs::read_to_string(&module_path)
            .map_err(|error| format!("cannot read {}: {error}", module_path.display()))?;
        for line in cache::list(&lock, &module, &fetched)?.lines() {
            if let Some((url, sha256)) = line.split_once(' ') {
                entries.insert(url.to_owned(), sha256.to_owned());
            }
        }
        locks.insert(stem.clone(), lock);
    }
    for log in read_dir_files(logs) {
        let bytes = std::fs::read(&log)
            .map_err(|error| format!("cannot read {}: {error}", log.display()))?;
        for (url, sha256) in record::downloads(&bytes) {
            entries.insert(url, sha256);
        }
    }
    // One host's record lists what every supported host downloads, from host-independent tables.
    let known_shas = output_base_text(user_root, record::RUST_KNOWN_SHAS);
    entries.extend(record::rust_run_components(&entries, &known_shas)?);
    entries.extend(record::host_tools(&entries, &|path| {
        output_base_text(user_root, path)
    })?);
    let mut urls_of: std::collections::BTreeMap<String, Vec<&str>> =
        std::collections::BTreeMap::default();
    for (url, sha256) in &entries {
        urls_of.entry(sha256.clone()).or_default().push(url);
    }
    let ids: Vec<(String, String)> = urls_of
        .iter()
        .flat_map(|(sha256, urls)| {
            cache::extra_ids(repository_cache, sha256, urls)
                .into_iter()
                .map(|id| (id, sha256.clone()))
        })
        .collect();
    entries.extend(ids);
    for (stem, lock) in locks.iter().filter(|(stem, _)| !unwritten.contains(*stem)) {
        write(&record.dir.join(format!("{stem}.MODULE.bazel.lock")), lock)?;
    }
    let mut list = String::new();
    for (url, sha256) in &entries {
        list.push_str(&format!("{url} {sha256}\n"));
    }
    write(&record.dir.join(format!("{}.txt", record.set)), &list)
}

type Lease = RefCell<MutexGuard<'static, Option<Server>>>;

thread_local! {
    static HELD: RefCell<Weak<Lease>> = const { RefCell::new(Weak::new()) };
}

static HOME: Mutex<Option<(PathBuf, bool)>> = Mutex::new(None);
static CONFIG: Mutex<Option<Config>> = Mutex::new(None);

/// Sets the settings the shared server of this process starts with, in place of the test environment.
pub fn configure(config: Config) {
    *CONFIG.lock().unwrap_or_else(PoisonError::into_inner) = Some(config);
}

/// The query the harness consumer answers offline, and the cache update tool runs online.
pub const HARNESS_QUERY: &[&str] = &[
    "query",
    "--color=no",
    "--curses=no",
    "@@rules_py++python_interpreters+python_interpreters//:all",
];

/// Starts the consumer of the harness self-test: `rules_dx` from the `module_srcs` runfiles, with
/// the rules_dx patches `dx generate` gives.
///
/// # Panics
///
/// Panics when the operation fails.
#[must_use]
#[track_caller]
#[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
pub fn harness_consumer(name: &str) -> Case {
    let module = dx_testing::resolve_runfiles("MODULE.bazel");
    let module = std::path::absolute(&module)
        .unwrap_or_else(|error| panic!("{}: {error}", module.display()));
    let rules = module
        .parent()
        .unwrap_or_else(|| panic!("no directory above {}", module.display()));
    let case = Case::consumer_at(name, rules, "");
    compose::write_user_patches(case.root(), &[]).unwrap_or_else(|error| panic!("{error}"));
    case
}

/// Shared settings of `@rules_dx//config` that dx passes to Bazel, as `(name, default)`.
///
/// Source of truth: `BAZEL_SETTINGS` in `cli/process/src/lib.rs`; `validate` is kept because
/// users may pass `--@rules_dx//config:validate=false` through. A new shared setting is one
/// entry here.
pub const RULES_DX_FLAGS: &[(&str, bool)] = &[
    ("validate", true),
    ("clippy_output_diagnostics", false),
    ("rustc_output_diagnostics", false),
];

/// `MODULE.bazel` text for a fixture whose root module is visible as `@rules_dx`.
///
/// `attrs` is appended inside `module(...)` (for example `, version = "1"`); `body` follows it.
#[must_use]
pub fn rules_dx_module(attrs: &str, body: &str) -> String {
    format!("module(name = \"fixture\", repo_name = \"rules_dx\"{attrs})\n{body}")
}

/// Lock keys a seeded consumer lock keeps from the `rules_dx` lock; every other top-level key is emptied.
const SEED_LOCK_KEPT: &[&str] = &["lockFileVersion", "facts", "factsVersions"];

/// Turns the `rules_dx` `MODULE.bazel.lock` text into a consumer lock that carries only its extension facts.
///
/// Facts hold what extensions downloaded without a checksum (for example the `python_interpreters`
///
/// # Errors
///
/// Returns `Err` when the operation fails.
/// SHA256SUMS), so a seeded consumer resolves offline. Bazel keeps facts across extension changes.
pub fn seed_lock_json(lock: &str) -> Result<String, String> {
    let parsed: serde_json::Value =
        serde_json::from_str(lock).map_err(|error| format!("MODULE.bazel.lock: {error}"))?;
    let serde_json::Value::Object(map) = parsed else {
        return Err("MODULE.bazel.lock: not a JSON object".to_string());
    };
    if !map.contains_key("lockFileVersion") {
        return Err("MODULE.bazel.lock: no lockFileVersion".to_string());
    }
    match map.get("facts") {
        Some(serde_json::Value::Object(facts)) if !facts.is_empty() => {}
        _ => return Err("MODULE.bazel.lock: no extension facts to seed".to_string()),
    }
    let mut seeded = serde_json::Map::new();
    for (key, value) in map {
        let value = if SEED_LOCK_KEPT.contains(&key.as_str()) {
            value
        } else if value.is_array() {
            serde_json::Value::Array(Vec::new())
        } else {
            serde_json::Value::Object(serde_json::Map::new())
        };
        seeded.insert(key, value);
    }
    let mut text = serde_json::to_string_pretty(&serde_json::Value::Object(seeded))
        .map_err(|error| format!("MODULE.bazel.lock: {error}"))?;
    text.push('\n');
    Ok(text)
}

/// Writes `root/MODULE.bazel.lock` holding the extension facts of the `rules_dx` checkout at `rules`.
///
///
/// # Panics
///
/// Panics when the operation fails.
/// The consumer must pin the `.bazelversion` of the same checkout, or Bazel ignores the lock.
#[track_caller]
#[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
pub fn seed_rules_dx_lock(root: &Path, rules: &Path) {
    let source = rules.join("MODULE.bazel.lock");
    let lock = std::fs::read_to_string(&source).unwrap_or_else(|error| {
        panic!(
            "{}: {error}; add //:module_srcs to the test's data",
            source.display()
        )
    });
    let seeded =
        seed_lock_json(&lock).unwrap_or_else(|error| panic!("{}: {error}", source.display()));
    let target = root.join("MODULE.bazel.lock");
    std::fs::write(&target, seeded)
        .unwrap_or_else(|error| panic!("write {}: {error}", target.display()));
}

/// Writes the `config` package declaring [`RULES_DX_FLAGS`] under `root`.
///
/// # Panics
///
/// Panics when the operation fails.
#[track_caller]
#[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
pub fn write_rules_dx_config(root: &Path) {
    let dir = root.join("config");
    std::fs::create_dir_all(&dir)
        .unwrap_or_else(|error| panic!("mkdir {}: {error}", dir.display()));
    let flags = "def _impl(_ctx):\n    return []\n\nbool_flag = rule(implementation = _impl, build_setting = config.bool(flag = True))\n";
    let mut build = String::from("load(\":flags.bzl\", \"bool_flag\")\n");
    for (name, default) in RULES_DX_FLAGS {
        let default = if *default { "True" } else { "False" };
        build.push_str(&format!(
            "\nbool_flag(name = \"{name}\", build_setting_default = {default})\n"
        ));
    }
    for (file, text) in [("flags.bzl", flags), ("BUILD.bazel", build.as_str())] {
        std::fs::write(dir.join(file), text)
            .unwrap_or_else(|error| panic!("write {file}: {error}"));
    }
}

/// One test case holding the shared server and its emptied workspace.
pub struct Case {
    lease: Rc<Lease>,
    root: PathBuf,
}

impl Drop for Case {
    /// Rewrites the record in record mode, also while a failing case unwinds.
    fn drop(&mut self) {
        let Ok(guard) = self.lease.try_borrow() else {
            return;
        };
        if let Some(server) = guard.as_ref()
            && server.config.record.is_some()
            && let Err(error) =
                keep_recorded(&server.home, &self.root).and_then(|()| flush_record(server))
        {
            eprintln!("nested bazel: record mode: {error}");
        }
    }
}

/// Starts the case `name` in the emptied slot workspace; cases run one at a time and share one server.
///
/// # Panics
///
/// Panics when the operation fails.
#[must_use]
#[track_caller]
#[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
pub fn case(name: &str) -> Case {
    let held = HELD.with(|held| held.borrow().upgrade());
    let lease = held.unwrap_or_else(|| {
        let mut guard = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.is_none() {
            let configured = CONFIG.lock().unwrap_or_else(PoisonError::into_inner).take();
            let config = match configured {
                Some(config) => config,
                None => Config::from_env().unwrap_or_else(|error| panic!("nested bazel: {error}")),
            };
            let server =
                Server::acquire(config).unwrap_or_else(|error| panic!("nested bazel: {error}"));
            *HOME.lock().unwrap_or_else(PoisonError::into_inner) =
                Some((server.home().to_owned(), server.config.offline));
            *guard = Some(server);
            RELEASE.call_once(release_at_exit);
        }
        let lease = Rc::new(RefCell::new(guard));
        HELD.with(|held| *held.borrow_mut() = Rc::downgrade(&lease));
        lease
    });
    let root = match lease.borrow_mut().as_mut() {
        Some(server) => server
            .enter()
            .unwrap_or_else(|error| panic!("nested bazel: case {name}: {error}")),
        None => panic!("nested bazel: case {name}: no server"),
    };
    Case { lease, root }
}

/// Runs `bazel` in `root` through the shared server of this process.
///
/// # Panics
///
/// Panics when the operation fails.
#[track_caller]
#[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
pub fn bazel_in(root: &Path, args: &[&str]) -> Run {
    let (home, offline) = HOME
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_else(|| panic!("nested bazel: no case has started"));
    capture(
        bazel_command_at(&home, root, args, &[]),
        "nested bazel",
        offline,
    )
}

/// The text of the checked-in lock `stem` from `DX_NESTED_LOCKS`, in record mode too.
///
/// # Panics
///
/// Panics when `DX_NESTED_LOCKS` is not set or has no lock `stem`.
#[must_use]
#[track_caller]
#[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
pub fn checked_in_lock(stem: &str) -> String {
    let name = format!("{stem}.MODULE.bazel.lock");
    let locks = std::env::var(LOCKS_ENV).unwrap_or_else(|_| {
        panic!("{LOCKS_ENV} is not set; declare the test with nested_bazel_test(cache = ...)")
    });
    for key in locks.split_whitespace() {
        let path = resolve_runfile(LOCKS_ENV, key).unwrap_or_else(|error| panic!("{error}"));
        if path.file_name().is_some_and(|file| *file == *name) {
            return dx_testing::read_text(&path);
        }
    }
    panic!("{LOCKS_ENV} has no {name}");
}

impl Case {
    /// Puts the checked-in lock `stem` into the workspace; in record mode removes it and records the workspace.
    ///
    /// # Panics
    ///
    /// Panics when the operation fails.
    #[track_caller]
    pub fn use_lock(&self, stem: &str) {
        self.install_lock(stem);
    }

    /// Like `use_lock`, for a lock that `consumer_locks` records: record mode lists the downloads of
    /// this workspace in the cache set and leaves the lock out of the record.
    ///
    /// # Panics
    ///
    /// Panics when the operation fails.
    #[track_caller]
    pub fn use_fixture_lock(&self, stem: &str) {
        if recording() {
            UNWRITTEN
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(stem.to_owned());
        }
        self.install_lock(stem);
    }

    #[track_caller]
    fn install_lock(&self, stem: &str) {
        if recording() {
            dx_atomic_fs::discard_file(self.root.join("MODULE.bazel.lock"));
            let mut roots = RECORDED.lock().unwrap_or_else(PoisonError::into_inner);
            let entry = (stem.to_owned(), self.root.clone());
            if !roots.contains(&entry) {
                roots.push(entry);
            }
            return;
        }
        self.write("MODULE.bazel.lock", &checked_in_lock(stem));
    }

    /// Seeds this workspace's `MODULE.bazel.lock` with the extension facts of the `rules_dx` checkout.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the `rules_dx` checkout cannot be found.
    pub fn seed_rules_dx_lock(&self) -> Result<(), String> {
        seed_rules_dx_lock(&self.root, &dx_testing::rules_dx_source()?);
        Ok(())
    }

    #[track_caller]
    #[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
    fn server(&self) -> Ref<'_, Server> {
        Ref::map(self.lease.borrow(), |guard| match guard.as_ref() {
            Some(server) => server,
            None => panic!("nested bazel: the server was released"),
        })
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    #[track_caller]
    #[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
    pub fn second_workspace(&self, name: &str) -> PathBuf {
        let root = self.server().home().join(WORKSPACES).join(name);
        if root == self.root {
            panic!("nested bazel: {name} is the case workspace");
        }
        if let Err(error) = reset(&root) {
            panic!("nested bazel: workspace {name}: {error}");
        }
        root
    }

    #[must_use]
    pub fn user_root(&self) -> PathBuf {
        self.server().user_root()
    }

    /// The repository cache the server reads, built from the declared downloads.
    #[must_use]
    pub fn repository_cache(&self) -> PathBuf {
        self.server().repository_cache()
    }

    #[must_use]
    pub fn servers(&self) -> Vec<u32> {
        self.server().servers()
    }

    /// Stops the server and asserts that none survives.
    ///
    /// # Panics
    ///
    /// Panics when the operation fails.
    #[track_caller]
    #[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
    pub fn shutdown_server(&self) {
        let mut guard = self.lease.borrow_mut();
        let server = guard
            .as_mut()
            .unwrap_or_else(|| panic!("nested bazel: the server was released"));
        let left = server.shutdown();
        assert!(left.is_empty(), "nested bazel: servers survived: {left:?}");
        assert!(
            server.servers().is_empty(),
            "nested bazel: servers survived the shutdown"
        );
    }

    /// Stops the server, reruns `args` with the workspace rules log at `log` under `TEST_TMPDIR`, and returns the repository rules that ran,
    /// without the modules that the consumer's MODULE.bazel overrides with `local_path_override`.
    ///
    /// # Panics
    ///
    /// Panics when the operation fails.
    #[must_use]
    #[track_caller]
    #[expect(
        clippy::expect_used,
        reason = "test helper: a failed setup fails the test"
    )]
    pub fn refetched_after_restart(&self, args: &[&str], log: &str) -> Vec<String> {
        self.shutdown_server();
        let tmpdir = PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("TEST_TMPDIR"));
        let log = tmpdir.join(log);
        dx_atomic_fs::discard_file(&log);
        let flag = format!("--experimental_workspace_rules_log_file={}", log.display());
        let mut full = args.to_vec();
        full.push(&flag);
        let run = self.bazel(&full);
        assert!(run.status.success(), "{}", run.combined());
        let bytes = std::fs::read(&log).unwrap_or_default();
        let local = compose::local_override_repos(&dx_testing::read_text(
            &self.root().join("MODULE.bazel"),
        ));
        record::contexts(&bytes)
            .into_iter()
            .filter(|context| !local.contains(context))
            .collect()
    }

    /// Runs `bazel` with the workspace rules log on and adds the repository rules it ran to `fetches`.
    ///
    /// # Panics
    ///
    /// Panics when the log directory cannot be made or the log cannot be read.
    #[must_use]
    #[track_caller]
    #[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
    pub fn bazel_logged(&self, root: &Path, args: &[&str], fetches: &mut record::Fetches) -> Run {
        let logs = self.server().home().join(RECORD_LOGS);
        if let Err(error) = std::fs::create_dir_all(&logs) {
            panic!("cannot create {}: {error}", logs.display());
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let log = logs.join(format!("logged-{nanos}.log"));
        let flag = format!("--experimental_workspace_rules_log_file={}", slashed(&log));
        let mut full = args.to_vec();
        full.push(&flag);
        let run = {
            let server = self.server();
            capture(
                bazel_command_at(server.home(), root, &full, &[]),
                "nested bazel",
                server.config.offline,
            )
        };
        match std::fs::read(&log) {
            Ok(bytes) => fetches.add(&bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => panic!("cannot read {}: {error}", log.display()),
        }
        run
    }

    /// Stops the server, reruns `args`, and fails with the repository rules that ran.
    ///
    /// # Panics
    ///
    /// Panics when the operation fails.
    pub fn assert_no_refetch(&self, args: &[&str]) {
        let contexts = self.refetched_after_restart(args, "refetch.log");
        assert!(
            contexts.is_empty(),
            "a restarted server refetched repositories: {contexts:?}"
        );
    }

    /// Builds a command for `bin` that reaches Bazel only through the shared server.
    ///
    /// # Panics
    ///
    /// Panics when the operation fails.
    #[must_use]
    #[track_caller]
    #[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
    pub fn command(&self, bin: &Path, envs: &[(&str, &str)]) -> Command {
        self.server()
            .command(bin, envs)
            .unwrap_or_else(|error| panic!("nested bazel: {error}"))
    }

    /// Runs `bin` with the shared server on `PATH`.
    #[must_use]
    pub fn run(&self, bin: &Path, args: &[&str], envs: &[(&str, &str)]) -> Run {
        let mut command = self.command(bin, envs);
        command.args(args);
        let offline = self.server().config.offline;
        capture(command, &bin.display().to_string(), offline)
    }

    /// The server's real `bazel` wrapper. A shim must call it by absolute path, because a bare
    /// `bazel` would find the shim again and recurse.
    #[must_use]
    pub fn wrapper(&self) -> PathBuf {
        self.server().wrapper()
    }

    /// Builds a command for `bin` with `shim_dir` ahead of the server's `bin` on `PATH`.
    ///
    /// # Panics
    ///
    /// Panics when the operation fails.
    #[must_use]
    #[track_caller]
    #[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
    pub fn command_with_shim(&self, bin: &Path, envs: &[(&str, &str)], shim_dir: &Path) -> Command {
        self.server()
            .command_with_front(bin, envs, &[shim_dir])
            .unwrap_or_else(|error| panic!("nested bazel: {error}"))
    }

    /// Runs `bin` with `shim_dir` ahead of the server on `PATH`. The shim must call `wrapper()`
    /// by absolute path. Do not use a non-`exec` shim in interrupt tests: signals stop at it.
    #[must_use]
    pub fn run_with_shim(
        &self,
        bin: &Path,
        args: &[&str],
        envs: &[(&str, &str)],
        shim_dir: &Path,
    ) -> Run {
        let mut command = self.command_with_shim(bin, envs, shim_dir);
        command.args(args);
        let offline = self.server().config.offline;
        capture(command, &bin.display().to_string(), offline)
    }

    /// Runs `bazel` in the workspace with the startup options dx uses.
    #[must_use]
    pub fn bazel(&self, args: &[&str]) -> Run {
        bazel_in(&self.root, args)
    }

    /// Runs `bazel` in the workspace with extra environment variables.
    #[must_use]
    pub fn bazel_with(&self, args: &[&str], envs: &[(&str, &str)]) -> Run {
        let command = bazel_command_at(self.server().home(), &self.root, args, envs);
        let offline = self.server().config.offline;
        capture(command, "nested bazel", offline)
    }

    /// Builds an unspawned `bazel` command in the workspace with the startup options dx uses.
    #[must_use]
    pub fn bazel_command(&self, args: &[&str]) -> Command {
        bazel_command_at(self.server().home(), &self.root, args, &[])
    }

    /// Starts a case whose workspace depends on this `rules_dx` checkout, with `extra_module` appended.
    ///
    /// The workspace imports the preset layers from `.dx/bazelrc`, the way `dx init` lays them out.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the `rules_dx` checkout cannot be found.
    pub fn consumer(name: &str, extra_module: &str) -> Result<Case, String> {
        Ok(Case::consumer_at(
            name,
            &dx_testing::rules_dx_source()?,
            extra_module,
        ))
    }

    /// Like `consumer`, with `rules_dx` read from `rules`.
    #[must_use]
    #[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
    pub fn consumer_at(name: &str, rules: &Path, extra_module: &str) -> Case {
        let case = case(name);
        case.write(
            ".bazelversion",
            &dx_testing::read_text(&rules.join(".bazelversion")),
        );
        let version = dx_testing::rules_dx_version(rules).unwrap_or_else(|error| panic!("{error}"));
        case.write(
            "MODULE.bazel",
            &consumer_module(rules, &version, extra_module),
        );
        seed_rules_dx_lock(case.root(), rules);
        let mut imports = String::new();
        for layer in dx_preset::Layer::ALL {
            let file = layer.file_name();
            case.write(
                format!(".dx/bazelrc/{file}"),
                &dx_testing::preset_layer(layer),
            );
            imports.push_str(&format!("try-import %workspace%/.dx/bazelrc/{file}\n"));
        }
        case.write(".bazelrc", &imports);
        case.write(".bazelignore", ".dx\n");
        case
    }

    /// Starts a case from the `<lang>/tests/consumer` fixture in the `DX_CONSUMER_JSON` snapshot.
    ///
    /// The module gets the fixture's extension lines, the rules_dx patches `dx generate` gives and
    /// `extra_module`; every other fixture file is written as is.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the snapshot, the fixture module or the `rules_dx` checkout is missing.
    pub fn language_consumer(name: &str, lang: &str, extra_module: &str) -> Result<Case, String> {
        Case::languages_consumer(name, &[lang], extra_module)
    }

    /// Starts a case from the `<lang>/tests/consumer` fixtures of `langs` in the
    /// `DX_CONSUMER_JSON` snapshot: the first at the workspace root, each later one under `<lang>/`.
    ///
    /// The module gets the first fixture's extension lines, the rules_dx patches `dx generate` gives and
    /// `extra_module`; every other fixture file is written as is. When no language in `langs`
    /// needs a C or C++ toolchain, the correctness layer turns them off the way `dx generate` does.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the snapshot, a fixture, the first fixture's module or the `rules_dx`
    /// checkout is missing, or a later fixture's module has lines other than license accepts.
    pub fn languages_consumer(
        name: &str,
        langs: &[&str],
        extra_module: &str,
    ) -> Result<Case, String> {
        let first = langs.first().ok_or("languages_consumer needs a language")?;
        let snapshot = dx_testing::rlocation(dx_testing::env_text("DX_CONSUMER_JSON").trim())
            .map_err(|error| format!("DX_CONSUMER_JSON: {error}"))?;
        let files = compose::consumer_fixtures(&dx_testing::read_text(&snapshot), langs)?;
        let module = files
            .get("consumer.MODULE.bazel")
            .ok_or_else(|| format!("{first}/tests/consumer/consumer.MODULE.bazel is missing"))?;
        let source = dx_testing::rules_dx_source()?;
        let case = Case::consumer_at(
            name,
            &source,
            &format!("{}{extra_module}", compose::module_body(module)),
        );
        compose::write_user_patches(case.root(), &[])?;
        for (rel, text) in &files {
            if rel != "consumer.MODULE.bazel" {
                case.write(rel, text);
            }
        }
        if dx_families::cc_toolchains_off(langs.iter().copied()) {
            let layer = format!(".dx/bazelrc/{}", dx_preset::Layer::Correctness.file_name());
            let text = dx_testing::read_text(&case.root().join(&layer));
            let off = dx_preset::render_cc_off(dx_preset::DEFAULT_REPO);
            case.write(&layer, &format!("{text}{off}"));
        }
        Ok(case)
    }

    /// Writes `text` to `rel` under the workspace, creating its parent directories.
    pub fn write(&self, rel: impl AsRef<Path>, text: &str) {
        dx_testing::write_text(&self.root.join(rel), text);
    }

    /// Lists every workspace file with its bytes, sorted, without `bazel-*` links or the lockfile.
    #[must_use]
    pub fn files(&self) -> Vec<(PathBuf, Vec<u8>)> {
        files_under(&self.root)
    }

    /// Runs `bazel <verb> --color=no --curses=no <flags> <target>` in the workspace.
    #[must_use]
    pub fn plain(&self, verb: &str, target: &str, flags: &[&str]) -> Run {
        let mut args = vec![verb, "--color=no", "--curses=no"];
        args.extend_from_slice(flags);
        args.push(target);
        self.bazel(&args)
    }

    /// Asserts that building `target` exits 1 with every one of `needles` in its output.
    ///
    /// # Panics
    ///
    /// Panics when the operation fails.
    pub fn build_fails_with(&self, target: &str, needles: &[&str]) {
        let built = self.plain("build", target, &[]);
        let text = built.combined();
        assert_eq!(built.status.code(), Some(1), "{text}");
        for needle in needles {
            assert!(text.contains(needle), "{needle}\n{text}");
        }
    }
}

/// The `MODULE.bazel` of a consumer of the `rules_dx` checkout at `rules`, every prebuilt built
/// from source, with `extra` appended.
#[must_use]
pub fn consumer_module(rules: &Path, version: &str, extra: &str) -> String {
    format!(
        "module(name = \"consumer\")\n\nbazel_dep(name = \"rules_dx\", version = \"{version}\")\n{}{extra}",
        compose::rules_dx_override(rules)
    )
}

fn files_under(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    collect_files(root, root, &mut files);
    files
}

#[track_caller]
#[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
fn collect_files(dir: &Path, root: &Path, files: &mut Vec<(PathBuf, Vec<u8>)>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("list {}: {error}", dir.display()))
        .map(|entry| {
            entry
                .unwrap_or_else(|error| panic!("entry: {error}"))
                .path()
        })
        .collect();
    entries.sort();
    for path in entries {
        let relative = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
        let name = relative.to_string_lossy();
        if name.starts_with("bazel-") || name == "MODULE.bazel.lock" {
            continue;
        }
        if path.is_dir() {
            collect_files(&path, root, files);
        } else {
            files.push((relative, std::fs::read(&path).unwrap_or_default()));
        }
    }
}

impl std::ops::Deref for Case {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.root
    }
}

#[cfg(test)]
fn runfile(var: &str) -> PathBuf {
    std::path::absolute(dx_testing::env_file(var)).unwrap_or_else(|error| panic!("{var}: {error}"))
}

#[cfg(test)]
fn bazel_wrapper_runfile() -> PathBuf {
    runfile("DX_TEST_NESTED_BAZEL_SHIM")
}

#[cfg(test)]
fn probe() -> PathBuf {
    runfile("DX_TEST_NESTED_PROBE")
}

#[cfg(test)]
fn probe_command(args: &[&str]) -> Command {
    let mut command = Command::new(probe());
    command.args(args);
    command
}

#[cfg(test)]
fn spawn_piped_reaper(owner: u32, home: &Path) -> Child {
    spawn_reaper(
        &bazel_wrapper_runfile(),
        owner,
        home,
        std::process::Stdio::piped(),
    )
    .expect("reaper")
}

#[cfg(test)]
#[track_caller]
fn reaper_waiting(reaper: &mut Child) -> std::thread::JoinHandle<String> {
    use std::io::BufRead as _;
    let stderr = reaper.stderr.take().expect("the reaper's stderr is piped");
    let (waiting, waited) = std::sync::mpsc::sync_channel(1);
    let log = std::thread::spawn(move || {
        let mut log = String::new();
        for line in std::io::BufReader::new(stderr)
            .lines()
            .map_while(Result::ok)
        {
            if line.contains(REAPER_WAITING) {
                let _: Result<(), std::sync::mpsc::TrySendError<()>> = waiting.try_send(());
            }
            log.push_str(&line);
            log.push('\n');
        }
        log
    });
    if let Err(error) = waited.recv_timeout(Duration::from_secs(30)) {
        drop(reaper.kill());
        panic!(
            "the reaper did not report waiting within 30s: {error}\nreaper log:\n{}",
            log.join().unwrap_or_default()
        );
    }
    log
}

#[cfg(test)]
#[cfg(unix)]
#[track_caller]
fn exited_unreaped(pid: u32) {
    let raw = i32::try_from(pid).expect("pid");
    let waited = dx_test_wait::within("the child exiting", Duration::from_secs(10), move || {
        dx_os_sys::process::await_exit_unreaped(raw)
    });
    match waited {
        Ok(Ok(())) => {}
        Ok(Err(error)) => panic!("waitid {pid}: {error}"),
        Err(error) => panic!("{error}"),
    }
}

#[cfg(test)]
fn held(args: &[&str]) -> Child {
    use std::io::BufRead as _;
    let mut child = probe_command(&[&["hold"][..], args].concat())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn a held probe");
    let mut ready = String::new();
    let stdout = child
        .stdout
        .as_mut()
        .expect("the held probe's stdout is piped");
    std::io::BufReader::new(stdout)
        .read_line(&mut ready)
        .expect("read the held probe's ready line");
    assert_eq!(ready, "held\n", "the held probe exited before it was ready");
    child
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_commands_find_the_system_tools_patch_cmds_use() {
        let mut command = Command::new("/x");
        apply_env_at(Path::new("/h"), &mut command, &[], &[]);
        let path = command
            .get_envs()
            .find_map(|(key, value)| (key == "PATH").then_some(value).flatten())
            .expect("PATH")
            .to_owned();
        let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        assert!(dirs.contains(&PathBuf::from("/bin")), "{dirs:?}");
        assert!(dirs.contains(&PathBuf::from("/usr/bin")), "{dirs:?}");
        let scratch = scratch("nested-patch-cmd-");
        let work = scratch.path().join("Contents/Home");
        std::fs::create_dir_all(&work).expect("mkdir");
        std::fs::write(work.join("release"), "").expect("write");
        let mut run = Command::new("/bin/bash");
        run.env_clear()
            .env("PATH", &path)
            .current_dir(scratch.path())
            .args(["-c", "ln -s Contents/Home/* ."]);
        let out = run.output().expect("bash");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(scratch.path().join("release").exists());
    }

    fn scratch(prefix: &str) -> tempfile::TempDir {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::Builder::new()
            .prefix(prefix)
            .tempdir()
            .expect("scratch tempdir");
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))
            .expect("private scratch");
        dir
    }

    #[test]
    fn call_deadline_follows_the_test_timeout_above_the_floor() {
        assert_eq!(call_deadline(None), CALL_DEADLINE_FLOOR);
        assert_eq!(call_deadline(Some("junk")), CALL_DEADLINE_FLOOR);
        assert_eq!(call_deadline(Some("60")), CALL_DEADLINE_FLOOR);
        assert_eq!(call_deadline(Some("3000")), Duration::from_secs(2970));
    }

    #[test]
    fn write_record_rc_creates_the_log_directory() {
        let dir = scratch("nested-record-");
        let root = dir.path().display();
        write_record_rc(&format!("{root}/rc\n{root}/missing/logs\n")).expect("record rc");
        assert!(dir.path().join("missing/logs").is_dir());
        let rc = std::fs::read_to_string(dir.path().join("rc")).expect("rc");
        assert!(
            rc.contains("--experimental_workspace_rules_log_file="),
            "{rc}"
        );
        assert!(rc.contains("missing/logs/"), "{rc}");
    }

    fn config(root: &Path, bazel: &Path) -> Config {
        Config {
            root: root.to_path_buf(),
            bazel: bazel.to_path_buf(),
            heap: DEFAULT_HEAP.to_owned(),
            offline: false,
            shim: Some(bazel_wrapper_runfile()),
            cache: Vec::new(),
            record: None,
            shared: None,
            set: None,
            limit: shared::DEFAULT_LIMIT,
        }
    }

    const EMPTY_LOCK: &str = "{\"lockFileVersion\": 28, \"registryFileHashes\": {}}\n";

    #[test]
    fn cases_reuse_one_workspace_and_a_case_that_panics_still_writes_its_record() {
        let dir = scratch("nested-flush-");
        let (bazel, _) = recorder(dir.path());
        let out = dir.path().join("out");
        configure(Config {
            record: Some(Record {
                dir: out.clone(),
                set: "unit".to_owned(),
            }),
            ..config(&dir.path().join("base"), &bazel)
        });
        let first_lock = EMPTY_LOCK.replace("28", "27");
        let first_root = {
            let first = case("first");
            first.write("MODULE.bazel", "");
            first.write("MODULE.bazel.lock", &first_lock);
            RECORDED
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(("first".to_owned(), first.root.clone()));
            first.root.clone()
        };
        let mut failing_root = None;
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let failing = case("failing");
            failing_root = Some(failing.root.clone());
            failing.write("MODULE.bazel", "");
            failing.write("MODULE.bazel.lock", EMPTY_LOCK);
            RECORDED
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(("unit".to_owned(), failing.root.clone()));
            panic!("the case fails");
        }));
        assert!(failed.is_err());
        assert_eq!(failing_root, Some(first_root));
        assert!(out.join("unit.txt").is_file());
        assert_eq!(
            std::fs::read_to_string(out.join("unit.MODULE.bazel.lock")).expect("lock"),
            EMPTY_LOCK
        );
        assert_eq!(
            std::fs::read_to_string(out.join("first.MODULE.bazel.lock")).expect("first lock"),
            first_lock
        );
        release();
    }

    #[test]
    fn write_record_skips_a_missing_lock_only_when_asked() {
        let dir = scratch("nested-skip-");
        let record = Record {
            dir: dir.path().join("out"),
            set: "unit".to_owned(),
        };
        let roots = [("unit".to_owned(), dir.path().join("ws"))];
        let cache = dir.path().join("cache");
        let logs = dir.path().join("logs");
        let none = std::collections::BTreeSet::new();
        write_record(&record, &roots, &cache, &logs, &logs, &none, true).expect("skipped");
        assert!(record.dir.join("unit.txt").is_file());
        let error = write_record(&record, &roots, &cache, &logs, &logs, &none, false)
            .expect_err("missing lock");
        assert!(error.contains("cannot read"), "{error}");
    }

    fn recorder(dir: &Path) -> (PathBuf, PathBuf) {
        let bazel = dir.join("real-bazel");
        std::fs::copy(probe(), &bazel).expect("copy probe");
        make_executable(&bazel).expect("chmod");
        (bazel.clone(), bazel.with_extension("log"))
    }

    fn lookup(vars: Vec<(&'static str, OsString)>) -> impl Fn(&str) -> Option<OsString> {
        move |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.clone())
        }
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "matches the resolver signature of Config::from_parts"
    )]
    fn resolve(_name: &str, key: &str) -> Result<PathBuf, String> {
        Ok(PathBuf::from(key))
    }

    struct Fixture {
        dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new() -> Fixture {
            let dir = scratch("nested-config-");
            std::fs::write(dir.path().join("bazel"), "").expect("write bazel");
            Fixture { dir }
        }

        fn tmpdir(&self) -> PathBuf {
            self.dir.path().join("tmp")
        }

        fn config(&self, vars: &[(&'static str, &str)]) -> Config {
            let mut all = vec![
                (TMPDIR_ENV, self.tmpdir().into_os_string()),
                (PINNED_ENV, self.dir.path().join("bazel").into_os_string()),
            ];
            all.extend(
                vars.iter()
                    .map(|(key, value)| (*key, OsString::from(value))),
            );
            Config::from_parts(&lookup(all), &resolve).expect("config")
        }
    }

    const BLOCKED_LINE: &str = "ERROR: Configured URL rewriter blocked all URLs: [https://github.com/astral-sh/python-build-standalone/releases/download/20250317/SHA256SUMS]";

    fn finished(code: i32, stderr: &str) -> Run {
        use std::os::unix::process::ExitStatusExt;
        Run {
            status: std::process::ExitStatus::from_raw(code << 8),
            stdout: String::new(),
            stderr: stderr.to_owned(),
        }
    }

    #[test]
    fn rules_dx_module_keeps_attrs_and_alias() {
        let text = rules_dx_module(", version = \"1\"", "bazel_dep(name = \"lib\")\n");
        assert!(text.contains("repo_name = \"rules_dx\""), "{text}");
        assert!(text.contains("version = \"1\""), "{text}");
        assert!(text.ends_with("bazel_dep(name = \"lib\")\n"), "{text}");
    }

    const LOCK: &str = r#"{
  "lockFileVersion": 28,
  "registryFileHashes": {"https://bcr.bazel.build/a": "abc"},
  "selectedYankedVersions": {"x@1": "why"},
  "moduleExtensions": {"//:ext.bzl%ext": {"general": {}}},
  "facts": {"@@mod+//:ext.bzl%ext": {"sums": "abc"}},
  "factsVersions": {}
}"#;

    #[test]
    fn seed_lock_json_keeps_facts_and_empties_resolution() {
        let seeded: serde_json::Value =
            serde_json::from_str(&seed_lock_json(LOCK).expect("seed")).expect("json");
        let original: serde_json::Value = serde_json::from_str(LOCK).expect("json");
        assert_eq!(seeded["lockFileVersion"], 28);
        assert_eq!(seeded["facts"], original["facts"]);
        assert_eq!(seeded["factsVersions"], original["factsVersions"]);
        for key in [
            "registryFileHashes",
            "selectedYankedVersions",
            "moduleExtensions",
        ] {
            assert_eq!(seeded[key], serde_json::json!({}), "{key}");
        }
    }

    #[test]
    fn seed_lock_json_rejects_unusable_locks() {
        for (lock, needle) in [
            ("not json", "MODULE.bazel.lock"),
            ("[]", "not a JSON object"),
            (r#"{"facts": {"k": 1}}"#, "lockFileVersion"),
            (r#"{"lockFileVersion": 28}"#, "facts"),
            (r#"{"lockFileVersion": 28, "facts": {}}"#, "facts"),
        ] {
            let error = seed_lock_json(lock).expect_err(lock);
            assert!(error.contains(needle), "{lock}: {error}");
        }
    }

    #[test]
    fn seed_rules_dx_lock_writes_the_consumer_lock() {
        let rules = scratch("dx-seed-rules-");
        let root = scratch("dx-seed-root-");
        std::fs::write(rules.path().join("MODULE.bazel.lock"), LOCK).expect("write lock");
        seed_rules_dx_lock(root.path(), rules.path());
        let text = std::fs::read_to_string(root.path().join("MODULE.bazel.lock")).expect("read");
        assert_eq!(text, seed_lock_json(LOCK).expect("seed"));
    }

    #[test]
    fn rules_dx_config_names_every_flag() {
        let dir = std::env::temp_dir().join(format!("dx-nested-config-{}", std::process::id()));
        write_rules_dx_config(&dir);
        let build = std::fs::read_to_string(dir.join("config/BUILD.bazel")).unwrap_or_default();
        dx_atomic_fs::discard_dir(&dir);
        for (name, _) in RULES_DX_FLAGS {
            assert!(build.contains(&format!("name = \"{name}\"")), "{build}");
        }
    }

    #[test]
    fn blocked_download_names_the_url_and_the_cache_sets() {
        let run = finished(1, &format!("Loading\n{BLOCKED_LINE}\nFAILED\n"));
        let message = blocked_download(true, &run).expect("message");
        assert!(message.starts_with(BLOCKED_LINE.trim()), "{message}");
        assert!(message.contains("SHA256SUMS"), "{message}");
        assert!(message.contains("nested_repository_cache"), "{message}");
        assert!(
            message.contains("tools/dx run //tools/testing:locks"),
            "{message}"
        );
    }

    #[test]
    fn blocked_download_is_silent_online_on_success_and_without_the_marker() {
        assert_eq!(blocked_download(false, &finished(1, BLOCKED_LINE)), None);
        assert_eq!(blocked_download(true, &finished(0, BLOCKED_LINE)), None);
        assert_eq!(
            blocked_download(true, &finished(1, "ERROR: no such target\n")),
            None
        );
    }

    #[test]
    fn capture_panics_on_an_offline_blocked_download() {
        let command = probe_command(&["emit", BLOCKED_LINE, "1"]);
        let message = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            capture(command, "probe", true)
        })) {
            Ok(run) => panic!("no panic: {}", run.combined()),
            Err(panic) => panic.downcast_ref::<String>().cloned().unwrap_or_default(),
        };
        assert!(message.starts_with("nested bazel: "), "{message}");
        assert!(message.contains("nested_repository_cache"), "{message}");
        let online = probe_command(&["emit", BLOCKED_LINE, "1"]);
        let run = capture(online, "probe", false);
        assert!(!run.status.success());
    }

    #[test]
    fn the_config_puts_the_root_under_the_test_tmpdir_and_fails_without_one() {
        let fixture = Fixture::new();
        assert_eq!(fixture.config(&[]).root, fixture.tmpdir().join("nested"));
        let bazel = fixture.dir.path().join("bazel").into_os_string();
        let error = Config::from_parts(&lookup(vec![(PINNED_ENV, bazel)]), &resolve)
            .expect_err("no tmpdir");
        assert_eq!(
            error,
            "TEST_TMPDIR is not set; a nested Bazel runs only inside a test"
        );
    }

    #[test]
    fn the_config_reads_each_cache_manifest_and_resolves_its_files() {
        let fixture = Fixture::new();
        let sha256 = "a".repeat(64);
        let manifest = fixture.dir.path().join("set.manifest");
        std::fs::write(&manifest, format!("{sha256} repo/file/file https://a/x\n"))
            .expect("manifest");
        let config = fixture.config(&[(cache::MANIFESTS_ENV, &manifest.to_string_lossy())]);
        assert_eq!(
            config.cache,
            vec![cache::Download {
                digest: sha256,
                file: PathBuf::from("repo/file/file"),
                urls: vec!["https://a/x".to_owned()],
            }]
        );
        assert!(fixture.config(&[]).cache.is_empty());
    }

    #[test]
    fn the_config_is_offline_unless_the_network_is_asked_for() {
        let fixture = Fixture::new();
        assert!(fixture.config(&[]).offline);
        assert!(fixture.config(&[("DX_NESTED_BAZEL_NETWORK", "")]).offline);
        assert!(!fixture.config(&[("DX_NESTED_BAZEL_NETWORK", "1")]).offline);
    }

    #[test]
    fn the_config_takes_the_heap_override() {
        let fixture = Fixture::new();
        assert_eq!(fixture.config(&[]).heap, "1536m");
        assert_eq!(
            fixture.config(&[("DX_NESTED_BAZEL_HEAP", "")]).heap,
            "1536m"
        );
        assert_eq!(fixture.config(&[("DX_NESTED_BAZEL_HEAP", "4g")]).heap, "4g");
    }

    #[test]
    fn the_config_shares_the_cache_root_unless_private() {
        let fixture = Fixture::new();
        let shared = fixture.dir.path().join("shared");
        let root = shared.to_string_lossy().into_owned();
        assert_eq!(fixture.config(&[]).shared, None);
        assert_eq!(fixture.config(&[(SHARED_ENV, "")]).shared, None);
        assert_eq!(
            fixture.config(&[(SHARED_ENV, &root)]).shared,
            Some(shared.clone())
        );
        assert_eq!(
            fixture
                .config(&[(SHARED_ENV, &root), (CACHES_ENV, "shared")])
                .shared,
            Some(shared.clone())
        );
        assert_eq!(
            fixture
                .config(&[(SHARED_ENV, &root), (CACHES_ENV, "private")])
                .shared,
            None
        );
        let outputs = fixture.dir.path().join("outputs");
        let recording = fixture.config(&[
            (SHARED_ENV, &root),
            ("DX_NESTED_BAZEL_NETWORK", "1"),
            (CACHE_SET_ENV, "harness"),
            (OUTPUTS_ENV, &outputs.to_string_lossy()),
            (SHIM_ENV, "launcher"),
        ]);
        assert!(recording.record.is_some());
        assert_eq!(recording.shared, Some(shared.clone()));
        let bazel = fixture.dir.path().join("bazel").into_os_string();
        let error = Config::from_parts(
            &lookup(vec![
                (TMPDIR_ENV, fixture.tmpdir().into_os_string()),
                (PINNED_ENV, bazel),
                (CACHES_ENV, OsString::from("public")),
            ]),
            &resolve,
        )
        .expect_err("bad caches");
        assert_eq!(
            error,
            "DX_NESTED_CACHES=public: want \"shared\" or \"private\""
        );
    }

    #[test]
    fn the_install_base_is_keyed_by_the_bazel_binary() {
        let dir = scratch("nested-install-");
        let (one, two) = (dir.path().join("one"), dir.path().join("two"));
        std::fs::write(&one, "bazel 1").expect("write one");
        std::fs::write(&two, "bazel 2.0").expect("write two");
        let shared = Path::new("/s");
        let base = install_base(shared, &one);
        assert_eq!(base, install_base(shared, &one));
        assert_ne!(base, install_base(shared, &two));
        assert_eq!(base.parent(), Some(Path::new("/s/install")));
    }

    #[test]
    fn the_analysis_passes_get_an_output_base_under_the_user_root() {
        let os = |args: &[&str]| -> Vec<OsString> { args.iter().map(OsString::from).collect() };
        let base = pass_output_base(&os(&["--output_user_root=/b/0/u", "--max_idle_secs=5"]))
            .expect("base");
        assert!(base.starts_with("--output_base=/b/0/u/p"), "{base}");
        assert_eq!(base.len(), "--output_base=/b/0/u/p".len() + 8, "{base}");
        assert_eq!(pass_output_base(&os(&["--max_idle_secs=5"])), None);
    }

    #[test]
    fn a_shared_root_holds_the_install_base_and_every_cache_but_the_output_base() {
        let shared = Path::new("/s");
        let config = Config {
            shared: Some(shared.to_path_buf()),
            ..config(Path::new("/b"), Path::new("/b/bin/bazel"))
        };
        let argv = wrapper_argv(&config, Path::new("/b/u"), Path::new("/b/bazelrc"));
        let install = format!(
            "--install_base={}",
            install_base(shared, Path::new("/b/bin/bazel")).display()
        );
        assert_eq!(
            argv.get(1).map(String::as_str),
            Some("--output_user_root=/b/u")
        );
        assert_eq!(argv.get(2), Some(&install));
        assert_eq!(
            bazelrc(
                &config,
                Path::new("/b/downloader.cfg"),
                Path::new("/s/repository-cache")
            ),
            "common --local_resources=cpu=2\ncommon --disk_cache=/s/disk-cache\ncommon --experimental_disk_cache_gc_max_size=2G\ncommon --experimental_disk_cache_gc_idle_delay=1s\ncommon --repo_contents_cache=/s/repo-contents\ncommon --remote_cache=\ncommon --repository_cache=/s/repository-cache\ncommon --repo_env=BAZEL_HTTP_RULES_URLS_AS_DEFAULT_CANONICAL_ID=0\nbuild --spawn_strategy=local\n"
        );
        let recording = Config {
            record: Some(Record {
                dir: PathBuf::from("/o"),
                set: "harness".to_owned(),
            }),
            ..config.clone()
        };
        let rc = bazelrc(
            &recording,
            Path::new("/b/downloader.cfg"),
            Path::new("/b/repository-cache"),
        );
        assert!(rc.contains("common --disk_cache=/s/disk-cache\n"), "{rc}");
        assert!(!rc.contains("--repo_contents_cache"), "{rc}");
        assert!(
            rc.contains("common --repository_cache=/b/repository-cache\n"),
            "{rc}"
        );
        let in_set = Config {
            set: Some("harness".to_owned()),
            ..config
        };
        assert!(
            bazelrc(&in_set, Path::new("/b/downloader.cfg"), Path::new("/r"))
                .contains("common --repo_contents_cache=/s/sets/harness/repo-contents\n")
        );
    }

    #[test]
    fn a_process_is_owned_only_when_its_command_line_names_the_user_root() {
        let root = Path::new("/nested/owned/root");
        let mut child = held(&[&root.to_string_lossy()]);
        let pid = child.id();
        let owned = owned_by(pid, root);
        let other = owned_by(pid, Path::new("/nested/other/root"));
        let unrelated = owned_by(std::process::id(), root);
        child.kill().expect("kill");
        child.wait().expect("wait");
        assert!(owned);
        assert!(!other);
        assert!(!unrelated);
        assert!(!owned_by(pid, root));
    }

    fn env_of(command: &Command, key: &str) -> Option<OsString> {
        command
            .get_envs()
            .find(|(name, _)| *name == OsStr::new(key))
            .and_then(|(_, value)| value.map(OsStr::to_owned))
    }

    #[test]
    fn the_command_home_is_the_slot_home_unless_the_caller_names_one() {
        let slot = Path::new("slot");
        let mut command = Command::new("dx");
        apply_env_at(slot, &mut command, &[], &[]);
        let slot_home = Some(slot.join(HOME_DIR).into_os_string());
        assert_eq!(env_of(&command, "HOME"), slot_home);
        assert_eq!(env_of(&command, "USERPROFILE"), slot_home);

        let mut command = Command::new("dx");
        apply_env_at(slot, &mut command, &[("HOME", "caller-home")], &[]);
        assert_eq!(
            env_of(&command, "HOME"),
            Some(OsString::from("caller-home"))
        );
        assert_eq!(env_of(&command, "USERPROFILE"), slot_home);
    }

    #[test]
    fn the_wrapper_pins_the_startup_options_and_the_rc_names_the_repository_cache() {
        let config = config(Path::new("/b"), Path::new("/usr/bin/bazel"));
        assert_eq!(
            shim_args(&wrapper_argv(
                &config,
                Path::new("/b/0/u"),
                Path::new("/b/0/bazelrc")
            ))
            .expect("args"),
            "/usr/bin/bazel\n--output_user_root=/b/0/u\n--max_idle_secs=5\n--host_jvm_args=-Xmx1536m\n--bazelrc=/b/0/bazelrc\n"
        );
        let cache = Path::new("/b/repository-cache");
        assert_eq!(
            bazelrc(&config, Path::new("/b/downloader.cfg"), cache),
            "common --local_resources=cpu=2\ncommon --disk_cache=\ncommon --remote_cache=\ncommon --repository_cache=/b/repository-cache\ncommon --repo_env=BAZEL_HTTP_RULES_URLS_AS_DEFAULT_CANONICAL_ID=0\nbuild --spawn_strategy=local\n"
        );
        let offline = Config {
            offline: true,
            ..config
        };
        assert_eq!(
            bazelrc(&offline, Path::new("/b/downloader.cfg"), cache),
            "common --local_resources=cpu=2\ncommon --downloader_config=/b/downloader.cfg\ncommon --lockfile_mode=error\ncommon --disk_cache=\ncommon --remote_cache=\ncommon --repository_cache=/b/repository-cache\ncommon --repo_env=BAZEL_HTTP_RULES_URLS_AS_DEFAULT_CANONICAL_ID=0\nbuild --spawn_strategy=local\n"
        );
    }

    #[test]
    fn pinned_bazel_rejects_a_missing_binary() {
        let dir = scratch("nested-pinned-missing-");
        let missing = dir.path().join("missing/bazel");
        assert_eq!(
            pinned_bazel(missing.clone()).expect_err("missing pinned"),
            format!("DX_NESTED_BAZEL_PINNED {} is not a file", missing.display())
        );
    }

    #[test]
    fn the_config_fails_without_a_pinned_binary_whatever_is_on_path() {
        let dir = scratch("nested-unpinned-");
        for name in ["bazel", "bazelisk"] {
            std::fs::write(dir.path().join(name), "").expect("write");
        }
        let host = dir.path().join("bazel").into_os_string();
        for pinned in [None, Some(OsString::new())] {
            let mut all = vec![
                (TMPDIR_ENV, dir.path().join("tmp").into_os_string()),
                ("DX_NESTED_BAZEL", host.clone()),
                ("PATH", dir.path().as_os_str().to_owned()),
            ];
            all.extend(pinned.map(|value| (PINNED_ENV, value)));
            assert_eq!(
                Config::from_parts(&lookup(all), &resolve).expect_err("unpinned"),
                "DX_NESTED_BAZEL_PINNED is not set; declare the test with nested_bazel_test"
            );
        }
    }

    #[test]
    fn config_reports_a_pinned_key_missing_from_the_runfiles() {
        let fixture = Fixture::new();
        let all = vec![
            (TMPDIR_ENV, fixture.tmpdir().into_os_string()),
            (PINNED_ENV, OsString::from("nested_bazel_x/file/bazel")),
        ];
        let error = Config::from_parts(&lookup(all), &|name, key| {
            Err(format!("{name} {key} is not in the runfiles"))
        })
        .expect_err("unresolved pinned");
        assert_eq!(
            error,
            "DX_NESTED_BAZEL_PINNED nested_bazel_x/file/bazel is not in the runfiles"
        );
    }

    #[test]
    fn config_uses_the_resolved_pinned_binary() {
        let fixture = Fixture::new();
        let pinned = fixture.dir.path().join("bazel");
        let all = vec![
            (TMPDIR_ENV, fixture.tmpdir().into_os_string()),
            (PINNED_ENV, pinned.clone().into_os_string()),
        ];
        let config = Config::from_parts(&lookup(all), &resolve).expect("config");
        assert_eq!(config.bazel, pinned);
    }

    #[test]
    fn resolve_pinned_names_the_variable() {
        let error = resolve_runfile(PINNED_ENV, "no_such_repo/file/bazel").expect_err("absent");
        assert!(
            error.starts_with(
                "DX_NESTED_BAZEL_PINNED no_such_repo/file/bazel is not in the runfiles"
            ),
            "{error}"
        );
    }

    #[test]
    fn reset_empties_the_workspace_and_removes_links_without_following_them() {
        let dir = scratch("nested-reset-");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).expect("mkdir");
        std::fs::write(outside.join("keep"), "").expect("write");
        let root = dir.path().join("ws");
        std::fs::create_dir_all(root.join("pkg/locked")).expect("mkdir");
        std::fs::write(root.join("MODULE.bazel"), "").expect("write");
        std::os::unix::fs::symlink(&outside, root.join("bazel-out")).expect("link");
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                root.join("pkg/locked"),
                std::fs::Permissions::from_mode(0o500),
            )
            .expect("chmod");
        }
        reset(&root).expect("reset");
        assert_eq!(std::fs::read_dir(&root).expect("list").count(), 0);
        assert!(outside.join("keep").exists());
    }

    #[test]
    fn the_server_lives_in_its_root_and_commands_go_through_the_wrapper() {
        let dir = scratch("nested-root-");
        let (bazel, log) = recorder(dir.path());
        let base = dir.path().join("base");
        let download = dir.path().join("download");
        std::fs::write(&download, "bytes").expect("download");
        let sha256 = "b".repeat(64);
        let declared = Config {
            cache: vec![cache::Download {
                digest: sha256.clone(),
                file: download,
                urls: Vec::new(),
            }],
            ..config(&base, &bazel)
        };
        let mut first = Server::acquire(declared).expect("server");
        assert_eq!(first.home(), base);
        assert_eq!(first.user_root(), base.join("u"));
        assert!(base.join("home").is_dir());
        assert_eq!(
            std::fs::read_to_string(cache::entry(&first.repository_cache(), &sha256))
                .expect("cache entry"),
            "bytes"
        );
        assert_eq!(
            std::fs::read_to_string(first.home().join("downloader.cfg")).expect("downloader"),
            DOWNLOADER
        );
        assert_eq!(
            std::fs::read_to_string(first.home().join("bazelrc")).expect("bazelrc"),
            bazelrc(
                &first.config,
                &first.home().join("downloader.cfg"),
                &first.repository_cache()
            )
        );

        let root = first.enter().expect("enter");
        std::fs::write(root.join("MODULE.bazel"), "").expect("write");
        let run = capture(
            first.bazel_command(&root, &["info", "release"]),
            "bazel",
            true,
        );
        assert!(run.status.success(), "{}", run.combined());
        let calls = std::fs::read_to_string(&log).expect("log");
        let user_root = first.user_root();
        assert_eq!(
            calls,
            format!(
                "{}|unset|--output_user_root={} --max_idle_secs=5 --host_jvm_args=-Xmx1536m --bazelrc={} --nohome_rc --nosystem_rc info release\n",
                root.canonicalize().expect("canonical root").display(),
                user_root.display(),
                first.home().join("bazelrc").display()
            )
        );
        let again = first.enter().expect("enter again");
        assert_eq!(again, root);
        assert_eq!(std::fs::read_dir(&root).expect("list").count(), 0);
    }

    #[test]
    fn the_shim_runs_the_pinned_bazel_with_the_startup_options() {
        let shim = bazel_wrapper_runfile();
        let dir = scratch("nested-shim-");
        let (bazel, log) = recorder(dir.path());
        let shimmed = Config {
            shim: Some(shim.clone()),
            ..config(&dir.path().join("base"), &bazel)
        };
        let mut server = Server::acquire(shimmed).expect("slot");
        assert_eq!(
            std::fs::read(server.wrapper()).expect("installed"),
            std::fs::read(&shim).expect("shim")
        );
        let root = server.enter().expect("enter");
        let run = capture(
            server.bazel_command(&root, &["info", "release"]),
            "bazel",
            true,
        );
        assert!(run.status.success(), "{}", run.combined());
        assert_eq!(
            std::fs::read_to_string(&log).expect("log"),
            format!(
                "{}|unset|--output_user_root={} --max_idle_secs=5 --host_jvm_args=-Xmx1536m --bazelrc={} --nohome_rc --nosystem_rc info release\n",
                root.canonicalize().expect("canonical root").display(),
                server.user_root().display(),
                server.home().join("bazelrc").display()
            )
        );
    }

    #[test]
    fn an_unusable_shared_root_falls_back_to_private_caches() {
        let dir = scratch("nested-unusable-");
        let (bazel, _) = recorder(dir.path());
        let file = dir.path().join("file");
        std::fs::write(&file, "").expect("write");
        let server = Server::acquire(Config {
            shared: Some(file.join("root")),
            ..config(&dir.path().join("base"), &bazel)
        })
        .expect("server");
        assert_eq!(
            server.repository_cache(),
            server.home().join(REPOSITORY_CACHE)
        );
        let rc = std::fs::read_to_string(server.home().join("bazelrc")).expect("bazelrc");
        assert!(rc.contains("common --disk_cache=\n"), "{rc}");
    }

    #[test]
    fn commands_strip_the_test_environment_and_put_the_wrapper_first() {
        let dir = scratch("nested-env-");
        let (bazel, _) = recorder(dir.path());
        let server = Server::acquire(config(&dir.path().join("base"), &bazel)).expect("slot");
        let env = probe();
        let env = env.as_path();
        let command = server
            .command(env, &[("PATH", "/custom"), ("KEEP", "1")])
            .expect("command");
        let run = capture(command, "env", false);
        let lines: Vec<&str> = run.stdout.lines().collect();
        assert!(lines.contains(&"KEEP=1"), "{}", run.stdout);
        let wrapper_dir = server.home().join("bin");
        assert!(
            lines.contains(&format!("PATH={}:/custom", wrapper_dir.display()).as_str()),
            "{}",
            run.stdout
        );
        assert!(
            !lines.iter().any(|line| line.starts_with("TEST_")),
            "{}",
            run.stdout
        );
    }

    #[test]
    fn commands_get_no_host_path_and_a_home_in_the_root() {
        let dir = scratch("nested-nopath-");
        let (bazel, _) = recorder(dir.path());
        let server = Server::acquire(config(&dir.path().join("base"), &bazel)).expect("server");
        let command = server.command(&probe(), &[]).expect("command");
        let run = capture(command, "env", false);
        let lines: Vec<&str> = run.stdout.lines().collect();
        let want_path = format!("PATH={}:/dx_no_path", server.home().join("bin").display());
        let want_home = format!("HOME={}", server.home().join("home").display());
        assert!(lines.contains(&want_path.as_str()), "{}", run.stdout);
        assert!(lines.contains(&want_home.as_str()), "{}", run.stdout);
    }

    #[test]
    fn front_directories_go_ahead_of_the_wrapper_on_path() {
        let dir = scratch("nested-front-");
        let (bazel, _) = recorder(dir.path());
        let server = Server::acquire(config(&dir.path().join("base"), &bazel)).expect("slot");
        let front = dir.path().join("front");
        let command = server
            .command_with_front(&probe(), &[("PATH", "/custom")], &[&front])
            .expect("command");
        let run = capture(command, "env", false);
        let wrapper_dir = server.home().join("bin");
        let want = format!("PATH={}:{}:/custom", front.display(), wrapper_dir.display());
        assert!(
            run.stdout.lines().any(|line| line == want),
            "{}",
            run.stdout
        );
    }

    fn stand_in(workspace: &Path) -> Child {
        held(&[
            &format!("--workspace_directory={}", workspace.display()),
            "--output_base=/home/u/.cache/bazel/_bazel_u/abc",
        ])
    }

    #[track_caller]
    fn gone(pid: u32) {
        if let Err(error) = dx_test_wait::pid_gone(pid, Duration::from_secs(15)) {
            panic!("{error}");
        }
    }

    fn stop(mut child: Child, workspaces: &Path) {
        assert_eq!(kill_servers_in_workspaces(workspaces), [] as [u32; 0]);
        drop(child.wait());
    }

    #[test]
    fn servers_with_a_foreign_output_root_are_found_and_stopped_by_workspace() {
        let dir = scratch("nested-stray-");
        let workspaces = dir.path().join("w");
        let outside_root = dir.path().join("1/w");
        let mut stray = stand_in(&workspaces.join("consumer"));
        let other = stand_in(&outside_root.join("consumer"));
        let (stray_pid, other_pid) = (stray.id(), other.id());
        assert_eq!(servers_in_workspaces(&workspaces), vec![stray_pid]);
        assert_eq!(servers_in_workspaces(&outside_root), vec![other_pid]);
        assert_eq!(kill_servers_in_workspaces(&workspaces), [] as [u32; 0]);
        drop(stray.wait());
        assert!(!alive(stray_pid));
        assert!(alive(other_pid));
        stop(other, &outside_root);
    }

    #[test]
    fn shutdown_stops_a_server_outside_the_pinned_output_root() {
        let dir = scratch("nested-shutdown-");
        let mut server = Server::acquire(config(dir.path(), &probe())).expect("acquire");
        let mut stray = stand_in(&server.home().join("w/consumer"));
        let pid = stray.id();
        assert_eq!(server.servers(), vec![pid]);
        assert_eq!(server.shutdown(), [] as [u32; 0]);
        drop(stray.wait());
        assert!(!alive(pid));
    }

    #[test]
    fn drop_stops_a_server_outside_the_pinned_output_root() {
        let dir = scratch("nested-drop-");
        let server = Server::acquire(config(dir.path(), &probe())).expect("acquire");
        let mut stray = stand_in(&server.home().join("w/consumer"));
        let pid = stray.id();
        assert_eq!(server.servers(), vec![pid]);
        drop(server);
        drop(stray.wait());
        assert!(!alive(pid));
    }

    #[test]
    fn claiming_a_slot_stops_a_server_left_outside_the_pinned_output_root() {
        let dir = scratch("nested-claim-");
        let workspace = dir.path().join("w/consumer");
        std::fs::create_dir_all(&workspace).expect("mkdir");
        let mut stray = stand_in(&workspace);
        let pid = stray.id();
        assert_eq!(servers_in_workspaces(&dir.path().join("w")), vec![pid]);
        let server = Server::acquire(config(dir.path(), &probe())).expect("acquire");
        drop(stray.wait());
        assert!(!alive(pid));
        drop(server);
    }

    #[cfg(unix)]
    #[test]
    fn the_reaper_stops_servers_after_the_owner_is_killed() {
        let dir = scratch("nested-reaper-");
        let home = dir.path().to_path_buf();
        let workspaces = home.join("w");
        std::fs::create_dir_all(&workspaces).expect("mkdir");
        let mut owner = held(&[]);
        let mut stray = stand_in(&workspaces.join("consumer"));
        let pid = stray.id();
        assert_eq!(servers_in_workspaces(&workspaces), vec![pid]);
        let mut reaper = spawn_piped_reaper(owner.id(), &home);
        reaper_waiting(&mut reaper);
        assert!(alive(pid));
        owner.kill().expect("kill owner");
        drop(owner.wait());
        gone(pid);
        drop(stray.wait());
        drop(reaper.wait());
    }

    #[cfg(unix)]
    #[test]
    fn snapshot_finds_servers_by_workspace() {
        let dir = scratch("nested-table-");
        let workspaces = dir.path().join("w");
        let child = stand_in(&workspaces.join("consumer"));
        let pid = child.id();
        assert_eq!(
            servers_in_workspaces_from(&Processes::snapshot(), &workspaces),
            vec![pid]
        );
        stop(child, &workspaces);
    }

    #[cfg(unix)]
    #[test]
    fn snapshot_treats_zombies_as_gone() {
        let mut child = probe_command(&["exit", "0"]).spawn().expect("spawn true");
        let pid = child.id();
        exited_unreaped(pid);
        assert!(dx_process::procs::zombie(pid));
        assert!(!Processes::snapshot().alive(pid));
        drop(child.wait());
    }
}

#[cfg(test)]
mod portable_tests {
    use super::*;

    #[test]
    fn non_linux_commands_get_the_sh_toolchain_bash_and_callers_can_override_it() {
        let bazel_sh = |envs: &[(&str, &str)]| {
            let mut command = Command::new("/x");
            apply_env_at(Path::new("/h"), &mut command, envs, &[]);
            command
                .get_envs()
                .find(|(key, _)| *key == "BAZEL_SH")
                .and_then(|(_, value)| value.map(|value| value.to_string_lossy().into_owned()))
        };
        let toolchain = sh_toolchain_applies().then(|| SH_TOOLCHAIN_PATH.to_owned());
        assert_eq!(bazel_sh(&[]), toolchain);
        assert_eq!(
            bazel_sh(&[("BAZEL_SH", "/mine/bash")]).as_deref(),
            Some("/mine/bash")
        );
    }

    #[test]
    fn consumer_module_appends_extra_after_override() {
        let text = consumer_module(Path::new("/src/rules_dx"), "1.2.3", "\nuse_repo(x)\n");
        assert_eq!(
            text,
            format!(
                "module(name = \"consumer\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\nlocal_path_override(\n    module_name = \"rules_dx\",\n    path = \"/src/rules_dx\",\n)\n{}\nuse_repo(x)\n",
                compose::rules_dx_from_source("rules_dx")
            )
        );
    }

    #[test]
    fn files_skip_bazel_links_and_lockfile() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        dx_testing::write_text(&root.join("BUILD.bazel"), "");
        dx_testing::write_text(&root.join("MODULE.bazel.lock"), "lock");
        dx_testing::write_text(&root.join("bazel-out/x"), "out");
        dx_testing::write_text(&root.join("bazel-bin"), "bin");
        dx_testing::write_text(&root.join("sub/MODULE.bazel.lock"), "kept");
        let names: Vec<PathBuf> = files_under(root).into_iter().map(|(p, _)| p).collect();
        assert_eq!(
            names,
            vec![
                PathBuf::from("BUILD.bazel"),
                PathBuf::from("sub/MODULE.bazel.lock")
            ]
        );
    }

    #[test]
    fn files_are_sorted() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        dx_testing::write_text(&root.join("c"), "3");
        dx_testing::write_text(&root.join("a/b"), "2");
        dx_testing::write_text(&root.join("a/a"), "1");
        assert_eq!(
            files_under(root),
            vec![
                (PathBuf::from("a/a"), b"1".to_vec()),
                (PathBuf::from("a/b"), b"2".to_vec()),
                (PathBuf::from("c"), b"3".to_vec()),
            ]
        );
    }

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn shim_argv_puts_the_startup_flags_before_the_forwarded_args() {
        let text = "/r/bazel\r\n--output_user_root=/b/0/u\n--max_idle_secs=5\n";
        let (program, args) = shim_argv(text, &os(&["--nohome_rc", "info", "a b"])).expect("argv");
        assert_eq!(program, OsString::from("/r/bazel"));
        assert_eq!(
            args,
            os(&[
                "--output_user_root=/b/0/u",
                "--max_idle_secs=5",
                "--nohome_rc",
                "info",
                "a b"
            ])
        );
        assert_eq!(shim_argv("", &[]), None);
        assert_eq!(shim_argv("\n--x\n", &[]), None);
    }

    #[test]
    fn shim_args_round_trip_and_reject_newlines() {
        let config = Config {
            root: PathBuf::from("/b"),
            bazel: PathBuf::from("/r/bazel"),
            heap: DEFAULT_HEAP.to_owned(),
            offline: true,
            shim: None,
            cache: Vec::new(),
            record: None,
            shared: None,
            set: None,
            limit: shared::DEFAULT_LIMIT,
        };
        let argv = wrapper_argv(&config, Path::new("/b/0/u"), Path::new("/b/0/bazelrc"));
        let text = shim_args(&argv).expect("args");
        let (program, forwarded) = shim_argv(&text, &os(&["build"])).expect("argv");
        let mut back = vec![program];
        back.extend(forwarded);
        let mut want: Vec<OsString> = argv.iter().map(OsString::from).collect();
        want.push(OsString::from("build"));
        assert_eq!(back, want);
        let error =
            shim_args(&["/r/bazel".to_owned(), "--bazelrc=/a\nb".to_owned()]).expect_err("newline");
        assert!(error.contains("line break"), "{error}");
    }

    #[test]
    fn install_shim_replaces_a_read_only_copy_and_skips_an_identical_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let src = dir.path().join("shim");
        std::fs::write(&src, "new").expect("write");
        let mut readonly = std::fs::metadata(&src).expect("meta").permissions();
        readonly.set_readonly(true);
        std::fs::set_permissions(&src, readonly.clone()).expect("chmod");
        let dst = dir.path().join("bin").join("bazel");
        std::fs::create_dir_all(dst.parent().expect("parent")).expect("mkdir");
        std::fs::write(&dst, "old").expect("write");
        std::fs::set_permissions(&dst, readonly).expect("chmod");
        std::fs::write(old_shim(&dst, 1), "stale").expect("write");
        install_shim(&src, &dst).expect("install");
        assert_eq!(std::fs::read_to_string(&dst).expect("read"), "new");
        assert!(
            !std::fs::metadata(&dst)
                .expect("meta")
                .permissions()
                .readonly()
        );
        assert!(!old_shim(&dst, 1).exists());
        let before = std::fs::metadata(&dst)
            .expect("meta")
            .modified()
            .expect("mtime");
        install_shim(&src, &dst).expect("again");
        let after = std::fs::metadata(&dst)
            .expect("meta")
            .modified()
            .expect("mtime");
        assert_eq!(before, after);
    }

    #[test]
    fn workspace_match_accepts_backslashes_case_verbatim_prefix_and_quotes() {
        let flag = "--workspace_directory=";
        let line = "java.exe \"--workspace_directory=C:\\Users\\me\\.dxnb\\0\\w\\consumer\" --x";
        assert!(names_dir(line, flag, "C:/Users/me/.dxnb/0/w"));
        assert!(names_dir(line, flag, r"\\?\C:\Users\me\.dxnb\0\w"));
        assert!(names_dir(line, flag, "C:/Users/me/.dxnb/0/w/consumer"));
        assert_eq!(
            names_dir(line, flag, "c:/users/ME/.dxnb/0/w"),
            cfg!(windows)
        );
        assert!(names_dir(
            "java\0--output_user_root=/b/0/u\0x",
            "",
            "/b/0/u"
        ));
        assert!(names_dir("--workspace_directory=/a/ws", flag, "/a/ws/"));
        let share = r"java.exe --workspace_directory=\\?\UNC\srv\s\w --x";
        assert!(names_dir(share, flag, r"\\srv\s\w"));
        assert!(names_dir(share, flag, r"\\?\UNC\srv\s\w"));
        assert!(!names_dir(share, flag, r"UNC\srv\s\w"));
    }

    #[test]
    fn workspace_match_rejects_a_sibling_prefix() {
        let flag = "--workspace_directory=";
        assert!(!names_dir(
            "java --workspace_directory=/a/ws2",
            flag,
            "/a/ws"
        ));
        assert!(!names_dir(
            "java --workspace_directory=/a/ws2/x",
            flag,
            "/a/ws"
        ));
        assert!(!names_dir(
            "java --x--workspace_directory=/a/ws",
            flag,
            "/a/ws"
        ));
        assert!(!names_dir("java --output_user_root=/b/0/u2", "", "/b/0/u"));
        assert!(!names_dir("java --workspace_directory=/a/ws", flag, ""));
        assert!(names_dir(
            "java --workspace_directory=/a/ws2 --workspace_directory=/a/ws/c",
            flag,
            "/a/ws"
        ));
    }

    #[cfg(windows)]
    #[test]
    fn alive_sees_this_process_and_not_a_dead_child() {
        assert!(alive(std::process::id()));
        let mut child = Command::new("cmd")
            .args(["/C", "exit 259"])
            .spawn()
            .expect("spawn");
        let pid = child.id();
        child.wait().expect("wait");
        assert!(!alive(pid));
    }

    #[cfg(unix)]
    #[test]
    fn alive_treats_an_unreaped_child_as_dead() {
        let mut child = probe_command(&["exit", "0"]).spawn().expect("spawn");
        let pid = child.id();
        exited_unreaped(pid);
        assert!(!alive(pid), "exited but unreaped child counted as alive");
        child.wait().expect("reap");
    }

    /// Env names that a test target sets itself, so the root bazelrc need not forward them.
    const TARGET_SET_ENV: &[&str] = &[
        "DX_NESTED_BAZEL_NETWORK",
        "DX_NESTED_BAZEL_PINNED",
        "DX_NESTED_BAZEL_SHIM",
    ];

    /// The `DX_NESTED_BAZEL*` names read by `from_parts`.
    fn env_names_from_parts() -> Vec<String> {
        let code = include_str!("lib.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or_default();
        let mut names = Vec::new();
        for name in code.split('"').skip(1) {
            if name.starts_with("DX_NESTED_BAZEL")
                && name.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
            {
                names.push(name.to_owned());
            }
        }
        names.sort();
        names.dedup();
        names
    }

    #[test]
    fn root_bazelrc_forwards_each_env_name_from_parts_reads() {
        let key = std::env::var("DX_TEST_ROOT_BAZELRC").expect("DX_TEST_ROOT_BAZELRC");
        let path = resolve_runfile("DX_TEST_ROOT_BAZELRC", &key).expect("root bazelrc");
        let rc = dx_testing::read_text(&path);
        let forwarded: Vec<&str> = rc
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                line.strip_prefix("test --test_env=")
                    .or_else(|| line.strip_prefix("common --test_env="))
            })
            .collect();
        let names = env_names_from_parts();
        assert!(
            names.iter().any(|name| name == "DX_NESTED_BAZEL_HEAP"),
            "no env names found in from_parts: {names:?}"
        );
        for name in names
            .iter()
            .filter(|name| !TARGET_SET_ENV.contains(&name.as_str()))
        {
            assert!(
                forwarded.contains(&name.as_str()),
                "{name} is read by from_parts but the root .bazelrc has no `test --test_env={name}`"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_reaper_stops_servers_after_the_owner_is_killed() {
        let scratch = tempfile::tempdir().expect("tempdir");
        let home = scratch.path().to_path_buf();
        let workspaces = home.join(WORKSPACES);
        std::fs::create_dir_all(&workspaces).expect("mkdir");
        let flag = format!(
            "--workspace_directory={}",
            workspaces.join("consumer").display()
        );
        let mut owner = held(&[]);
        let mut stray = held(&[&flag]);
        let pid = stray.id();
        assert!(servers_in_workspaces(&workspaces).contains(&pid));
        let mut reaper = spawn_piped_reaper(owner.id(), &home);
        let log = reaper_waiting(&mut reaper);
        if let Some(status) = reaper.try_wait().expect("poll the reaper") {
            panic!(
                "the reaper exited before the owner did: {status}\nreaper log:\n{}",
                log.join().unwrap_or_default()
            );
        }
        assert!(alive(pid));
        owner.kill().expect("kill owner");
        let _: std::io::Result<std::process::ExitStatus> = owner.wait();
        if let Err(error) = dx_test_wait::pid_gone(pid, Duration::from_secs(30)) {
            let status = reaper.try_wait();
            drop(reaper.kill());
            panic!(
                "the reaper did not stop the stand-in: {error}\nreaper: {status:?}\nreaper log:\n{}\nservers_in_workspaces: {:?}",
                log.join().unwrap_or_default(),
                servers_in_workspaces(&workspaces)
            );
        }
        let _: std::io::Result<std::process::ExitStatus> = stray.wait();
        let _: std::io::Result<std::process::ExitStatus> = reaper.wait();
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_server_under_the_workspaces_is_found_from_the_native_process_table() {
        let scratch = tempfile::tempdir().expect("tempdir");
        let workspace = scratch.path().join("ws");
        let flag = format!("--workspace_directory={}", workspace.display());
        let mut child = held(&[&flag]);
        let pid = child.id();
        let found = servers_in_workspaces(scratch.path()).contains(&pid);
        let elsewhere = servers_in_workspaces(&scratch.path().join("other")).contains(&pid);
        child.kill().expect("kill");
        child.wait().expect("wait");
        assert!(found);
        assert!(!elsewhere);
    }
}

#[cfg(test)]
mod suspend_tests {
    use super::*;
    use std::time::Duration;

    struct Echo {
        child: Child,
        input: std::process::ChildStdin,
        replies: std::sync::mpsc::Receiver<String>,
    }

    impl Echo {
        fn start() -> Echo {
            let mut child = probe_command(&["echo"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .expect("spawn echo");
            let input = child.stdin.take().expect("echo stdin");
            let output = child.stdout.take().expect("echo stdout");
            let (sender, replies) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let lines = std::io::BufRead::lines(std::io::BufReader::new(output));
                for line in lines.map_while(Result::ok) {
                    if sender.send(line).is_err() {
                        break;
                    }
                }
            });
            Echo {
                child,
                input,
                replies,
            }
        }

        fn send(&mut self, text: &str) {
            use std::io::Write as _;
            writeln!(self.input, "{text}")
                .and_then(|()| self.input.flush())
                .expect("write to echo");
        }

        #[track_caller]
        fn reply(&self) -> String {
            self.replies
                .recv_timeout(Duration::from_secs(10))
                .expect("the echo child answers within 10s")
        }
    }

    impl Drop for Echo {
        fn drop(&mut self) {
            drop(self.child.kill());
            drop(self.child.wait());
        }
    }

    #[track_caller]
    fn stopped(pid: u32) {
        #[cfg(unix)]
        {
            let raw = i32::try_from(pid).expect("pid");
            let stop =
                dx_test_wait::within("the child stopping", Duration::from_secs(10), move || {
                    dx_os_sys::process::await_stop(raw)
                });
            assert!(
                matches!(stop, Ok(Ok(Some(_)))),
                "the child never stopped: {stop:?}"
            );
        }
        #[cfg(not(unix))]
        let _: u32 = pid;
    }

    #[test]
    fn suspend_stops_a_child_and_resume_restarts_it() {
        let mut echo = Echo::start();
        echo.send("before");
        assert_eq!(echo.reply(), "before");
        let mut frozen = suspend(echo.child.id()).expect("suspend");
        stopped(echo.child.id());
        echo.send("during");
        assert!(
            echo.replies.try_recv().is_err(),
            "the child answered while suspended"
        );
        assert!(frozen.resume());
        assert_eq!(echo.reply(), "during", "the child did not restart");
    }

    #[test]
    fn dropping_the_guard_resumes_the_child() {
        let mut echo = Echo::start();
        echo.send("before");
        assert_eq!(echo.reply(), "before");
        let frozen = suspend(echo.child.id()).expect("suspend");
        stopped(echo.child.id());
        echo.send("during");
        drop(frozen);
        assert_eq!(echo.reply(), "during", "the child did not restart");
    }

    #[test]
    fn suspending_a_dead_pid_fails() {
        let mut child = probe_command(&["exit", "0"]).spawn().expect("spawn");
        let pid = child.id();
        drop(child.wait());
        assert!(suspend(pid).is_err());
    }
}
