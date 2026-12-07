//! Crate root.
#![forbid(unsafe_code)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]
#[cfg(test)]
macro_rules! runner_head {
    () => {
        fn free_disk_bytes(&self, path: &$crate::Path) -> Option<u64> {
            let _: &$crate::Path = path;
            None
        }

        fn pinned_tool(&self, var: &str) -> $crate::PinnedVar {
            let _: &str = var;
            $crate::PinnedVar::Unset
        }
    };
}

#[cfg(test)]
macro_rules! runner_tail {
    () => {
        fn run_app(
            &self,
            argv: &[String],
            cwd: &$crate::Path,
            env: &[(&str, &str)],
            withdraw: Option<&dyn Fn() -> bool>,
            held: &[&$crate::File],
        ) -> $crate::io::Result<Option<$crate::ChildStatus>> {
            let _: &[&$crate::File] = held;
            withdraw.map_or_else(
                || self.run(argv, cwd, env).map(Some),
                |check| self.run_withdrawable(argv, cwd, env, check),
            )
        }

        fn run_hermetic(
            &self,
            argv: &[String],
            cwd: &$crate::Path,
            env: &[(&str, &str)],
        ) -> $crate::io::Result<$crate::ChildStatus> {
            self.run(argv, cwd, env)
        }

        fn run_watched(
            &self,
            argv: &[String],
            cwd: &$crate::Path,
            env: &[(&str, &str)],
            watch: &dyn Fn(),
        ) -> $crate::io::Result<$crate::ChildStatus> {
            let status = self.run(argv, cwd, env);
            watch();
            status
        }

        fn run_withdrawable(
            &self,
            argv: &[String],
            cwd: &$crate::Path,
            env: &[(&str, &str)],
            withdraw: &dyn Fn() -> bool,
        ) -> $crate::io::Result<Option<$crate::ChildStatus>> {
            if withdraw() {
                return Ok(None);
            }
            self.run(argv, cwd, env).map(Some)
        }

        fn tool_version(&self, path: &$crate::Path) -> Option<String> {
            let _: &$crate::Path = path;
            None
        }
    };
}

/// Bazel sh.
pub mod bazel_sh;
/// Rc.
pub mod rc;
/// Root lock.
pub mod root_lock;
/// Runner.
pub mod runner;
/// Slot pool.
pub mod slot_pool;
/// Stderr tail.
pub mod stderr_tail;

extern crate alloc;

use dx_error::DxError;
use dx_os_sys::fs::space as disk_usage;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use core::time::Duration;
use dx_process_core::{interrupted, launcher_argv0, lifecycle, make_writable};
use rc::{BazelRcPolicy, LocalShare, build_verb_options, current, share, user_cache_dir};
use std::env;
use std::fs;
use std::fs::File;
use std::process::Stdio;

/// Agent envs.
pub const AGENT_ENVS: [&str; 13] = [
    "CLAUDECODE",
    "CODEX_THREAD_ID",
    "CODEX_SANDBOX",
    "CURSOR_AGENT",
    "GEMINI_CLI",
    "QWEN_CODE",
    "AMP_CURRENT_THREAD_ID",
    "AUGMENT_AGENT",
    "OPENCODE",
    "COPILOT_CLI",
    "AI_AGENT",
    "AGENT",
    "GOOSE_TERMINAL",
];

/// Workflow startup opts.
pub const WORKFLOW_STARTUP_OPTS: &[&str] = &["--nohome_rc", "--nosystem_rc"];

/// Qualified startup options.
pub const QUALIFIED_STARTUP_OPTIONS: &[&str] = &["output_base", "output_user_root"];

/// Shared settings verbs.
pub const SHARED_SETTINGS_VERBS: [&str; 6] =
    ["build", "test", "coverage", "run", "cquery", "aquery"];

/// Clippy diagnostics flag.
pub const CLIPPY_DIAGNOSTICS_FLAG: &str = "--@rules_dx//config:clippy_output_diagnostics=true";

/// Rustc diagnostics flag.
pub const RUSTC_DIAGNOSTICS_FLAG: &str = "--@rules_dx//config:rustc_output_diagnostics=true";

/// Bazel settings.
pub const BAZEL_SETTINGS: [&str; 2] = [CLIPPY_DIAGNOSTICS_FLAG, RUSTC_DIAGNOSTICS_FLAG];

/// Bug report hint.
pub const BUG_REPORT_HINT: &str = "this is a dx bug; report it at https://github.com/devhusdk/rules_dx/issues/new?template=bug_report.md with the output of dx version";

/// Startup options.
pub const STARTUP_OPTIONS: &[&str] = &[
    "bazelrc",
    "home_rc",
    "nohome_rc",
    "system_rc",
    "nosystem_rc",
    "output_base",
    "output_user_root",
    "host_jvm_args",
    "server_jvm_out",
];

/// Exit success.
pub const EXIT_SUCCESS: i32 = dx_error::EXIT_SUCCESS;
/// Exit operational.
pub const EXIT_OPERATIONAL: i32 = dx_error::EXIT_FAILURE;
/// Exit pre exec.
pub const EXIT_PRE_EXEC: i32 = dx_error::EXIT_USAGE;
/// Exit broken pipe.
pub const EXIT_BROKEN_PIPE: i32 = 128 + 13;

const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

const VERSION_CLEANUP: lifecycle::CleanupBudget = lifecycle::CleanupBudget::new(
    Duration::from_secs(1),
    Duration::from_secs(1),
    Duration::from_secs(1),
);

/// Fs.
pub trait Fs {
    /// Broken marker hint.
    #[inline]
    fn broken_marker_hint(&self, dir: &Path) -> Option<String> {
        let _: &Path = dir;
        None
    }
    /// Is file.
    fn is_file(&self, path: &Path) -> bool;
}

/// Real fs.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct RealFs;

impl Fs for RealFs {
    #[inline]
    fn broken_marker_hint(&self, dir: &Path) -> Option<String> {
        let marker = dir.join("MODULE.bazel");
        if self.is_file(&marker) {
            return None;
        }
        if fs::symlink_metadata(&marker).is_err() {
            return None;
        }
        match fs::metadata(&marker) {
            Ok(_) => Some("symlink target is not a regular file".to_owned()),
            Err(err) => Some(err.to_string()),
        }
    }
    #[inline]
    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }
}

/// Discover error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DiscoverError {
    /// Invalid override.
    #[error("--workspace {path} has no MODULE.bazel (workspace_not_found)", path = path.display())]
    InvalidOverride {
        /// Path.
        path: PathBuf,
    },
    #[error(
        "no MODULE.bazel in {searched_len} {directories}; run inside a workspace, pass --workspace <path>, or run dx init here to start one (workspace_not_found)",
        searched_len = searched.len(),
        directories = if searched.len() == 1 { "directory" } else { "directories" }
    )]
    /// Not found.
    NotFound {
        /// Searched.
        searched: Vec<PathBuf>,
    },
    /// Unreadable marker.
    #[error("{path}/MODULE.bazel is unreadable ({reason}); check the symlink target or permissions (workspace_unreadable)", path = path.display())]
    UnreadableMarker {
        /// Path.
        path: PathBuf,
        /// Reason.
        reason: String,
    },
    /// Unreadable override.
    #[error("--workspace {path}: MODULE.bazel is unreadable ({reason}); check the symlink target or permissions (workspace_unreadable)", path = path.display())]
    UnreadableOverride {
        /// Path.
        path: PathBuf,
        /// Reason.
        reason: String,
    },
    #[error(
        "{dir} has a WORKSPACE file but no MODULE.bazel; add MODULE.bazel to use dx (unsupported_workspace)",
        dir = dir.display()
    )]
    /// Unsupported legacy.
    UnsupportedLegacy {
        /// Directory.
        dir: PathBuf,
    },
}

/// Startup option error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum StartupOptionError {
    /// Missing value.
    #[error("missing value: --bazel-startup-option --{flag} needs =<path>")]
    MissingValue {
        /// Flag.
        flag: String,
    },
    #[error(
        "unsupported startup option: --{flag}; want --output_base=<path>|--output_user_root=<path>"
    )]
    /// Unsupported startup.
    UnsupportedStartup {
        /// Flag.
        flag: String,
    },
}

impl StartupOptionError {
    /// Offending.
    #[must_use]
    #[inline]
    pub fn offending(&self) -> String {
        match *self {
            Self::MissingValue { ref flag } => format!("--{flag}"),
            Self::UnsupportedStartup { ref flag } => flag.clone(),
        }
    }
}

/// Bazel head.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct BazelHead {
    /// Options.
    pub options: Vec<String>,
    /// Settings.
    pub settings: Vec<String>,
    /// Startup.
    pub startup: Vec<String>,
}

impl BazelHead {
    /// Argv.
    #[must_use]
    #[inline]
    pub fn argv(&self, verb: &str) -> Vec<String> {
        let mut argv = launcher_head(current(), &self.startup);
        argv.push(verb.to_owned());
        argv.extend(build_verb_options(verb, &self.options));
        argv.extend(self.options.iter().cloned());
        if takes_shared_settings(verb) {
            argv.extend(self.settings.iter().cloned());
        }
        argv
    }

    /// New.
    #[must_use]
    #[inline]
    pub const fn new(options: Vec<String>, settings: Vec<String>, startup: Vec<String>) -> Self {
        Self {
            options,
            settings,
            startup,
        }
    }

    /// With options.
    #[must_use]
    #[inline]
    pub fn with_options(self, options: Vec<String>) -> Self {
        Self { options, ..self }
    }

    /// With settings.
    #[must_use]
    #[inline]
    pub fn with_settings(self, settings: Vec<String>) -> Self {
        Self { settings, ..self }
    }

    /// With startup.
    #[must_use]
    #[inline]
    pub fn with_startup(self, startup: Vec<String>) -> Self {
        Self { startup, ..self }
    }
}

/// Scope.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Scope {
    /// Count.
    Count(usize),
    /// Labels.
    Labels(Vec<String>),
    /// Pattern.
    Pattern(String),
    /// Repository.
    Repository,
    /// Resolved owners.
    ResolvedOwners(Vec<String>),
}

/// Protected flag.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ProtectedFlag {
    /// Allowed.
    pub allowed: Vec<String>,
    /// Name.
    pub name: String,
    /// Required.
    pub required: Option<String>,
}

impl ProtectedFlag {
    /// New.
    #[must_use]
    #[inline]
    pub const fn new(allowed: Vec<String>, name: String, required: Option<String>) -> Self {
        Self {
            allowed,
            name,
            required,
        }
    }
}

/// Argv policy.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct ArgvPolicy<'policy> {
    /// Rc.
    pub rc: &'policy BazelRcPolicy,
    /// Share.
    pub share: Option<&'policy LocalShare>,
}

impl<'policy> ArgvPolicy<'policy> {
    /// Policy from an rc policy and the local share.
    #[must_use]
    #[inline]
    pub const fn new(rc: &'policy BazelRcPolicy, share: Option<&'policy LocalShare>) -> Self {
        Self { rc, share }
    }
}

/// Child status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ChildStatus {
    /// Code.
    pub code: Option<i32>,
    /// Signal.
    pub signal: Option<i32>,
}

impl ChildStatus {
    /// Exited.
    #[must_use]
    #[inline]
    pub const fn exited(code: i32) -> Self {
        Self {
            code: Some(code),
            signal: None,
        }
    }

    /// New.
    #[must_use]
    #[inline]
    pub const fn new(code: Option<i32>, signal: Option<i32>) -> Self {
        Self { code, signal }
    }

    /// Signalled.
    #[must_use]
    #[inline]
    pub fn signalled(signal: Option<i32>) -> Self {
        Self {
            code: None,
            signal: signal.filter(|signo| *signo != 0i32),
        }
    }
}

impl From<lifecycle::Exit> for ChildStatus {
    #[inline]
    fn from(exit: lifecycle::Exit) -> Self {
        if let lifecycle::Exit::Code(code) = exit {
            Self::exited(code)
        } else if let lifecycle::Exit::Signal(signo) = exit {
            Self::signalled(Some(signo))
        } else {
            Self::signalled(None)
        }
    }
}

/// Runner.
pub trait Runner {
    /// Free disk bytes.
    #[inline]
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        let _: &Path = path;
        None
    }

    /// Pinned tool.
    #[inline]
    fn pinned_tool(&self, var: &str) -> PinnedVar {
        let _: &str = var;
        PinnedVar::Unset
    }
    /// Run.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus>;

    /// Run app.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    fn run_app(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: Option<&dyn Fn() -> bool>,
        held: &[&File],
    ) -> io::Result<Option<ChildStatus>> {
        let _: &[&File] = held;
        withdraw.map_or_else(
            || self.run(argv, cwd, env).map(Some),
            |check| self.run_withdrawable(argv, cwd, env, check),
        )
    }

    /// Run hermetic.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.run(argv, cwd, env)
    }

    /// Run watched.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    fn run_watched(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        watch: &dyn Fn(),
    ) -> io::Result<ChildStatus> {
        let status = self.run(argv, cwd, env);
        watch();
        status
    }

    /// Run withdrawable.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    fn run_withdrawable(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: &dyn Fn() -> bool,
    ) -> io::Result<Option<ChildStatus>> {
        if withdraw() {
            return Ok(None);
        }
        self.run(argv, cwd, env).map(Some)
    }

    /// Tool version.
    #[inline]
    fn tool_version(&self, path: &Path) -> Option<String> {
        let _: &Path = path;
        None
    }
}

/// Disk space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiskSpace {
    /// Free.
    pub free: u64,
    /// Total.
    pub total: u64,
}

impl DiskSpace {
    /// New.
    #[must_use]
    #[inline]
    pub const fn new(free: u64, total: u64) -> Self {
        Self { free, total }
    }
}

/// Pinned var.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PinnedVar {
    /// Not absolute.
    NotAbsolute,
    /// Path.
    Path(PathBuf),
    /// Unset.
    Unset,
}

impl PinnedVar {
    /// Classify.
    #[must_use]
    #[inline]
    pub fn classify(value: Option<OsString>) -> Self {
        match value {
            None => Self::Unset,
            Some(raw) if raw.is_empty() => Self::Unset,
            Some(raw) => {
                let path = PathBuf::from(raw);
                if path.is_absolute() {
                    Self::Path(path)
                } else {
                    Self::NotAbsolute
                }
            }
        }
    }

    /// Path.
    #[must_use]
    #[inline]
    pub fn path(self) -> Option<PathBuf> {
        match self {
            Self::Path(path) => Some(path),
            Self::Unset | Self::NotAbsolute => None,
        }
    }
}

fn has_module(fs: &dyn Fs, dir: &Path) -> bool {
    fs.is_file(&dir.join("MODULE.bazel"))
}

fn legacy_marker(fs: &dyn Fs, dir: &Path) -> bool {
    fs.is_file(&dir.join("WORKSPACE")) || fs.is_file(&dir.join("WORKSPACE.bazel"))
}

/// Home dir.
#[must_use]
#[inline]
pub fn home_dir() -> Option<PathBuf> {
    home_with(|name| env::var_os(name)).map(PathBuf::from)
}

pub(crate) fn home_with<T>(env_get: impl Fn(&str) -> Option<T>) -> Option<T>
where
    T: AsRef<OsStr>,
{
    let non_empty = |name: &str| env_get(name).filter(|value| !value.as_ref().is_empty());
    non_empty("HOME").or_else(|| non_empty("USERPROFILE"))
}

/// Expand tilde.
#[must_use]
#[inline]
pub fn expand_tilde(path: &Path) -> PathBuf {
    expand_tilde_with(path, home_dir().map(PathBuf::into_os_string))
}

fn expand_tilde_with(path: &Path, home_dir: Option<OsString>) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path.to_path_buf();
    };
    let is_bare = text == "~";
    let is_home_prefixed = text.starts_with("~/") || text.starts_with("~\\");
    if !is_bare && !is_home_prefixed {
        return path.to_path_buf();
    }
    let Some(home) = home_dir else {
        return path.to_path_buf();
    };
    let rest = text
        .get(1..)
        .unwrap_or_default()
        .trim_start_matches(['/', '\\']);
    if rest.is_empty() {
        return PathBuf::from(home);
    }
    PathBuf::from(home).join(rest)
}

/// Canonicalize or keep.
#[must_use]
#[inline]
pub fn canonicalize_or_keep(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Resolve override display.
#[must_use]
#[inline]
pub fn resolve_override_display(raw: &Path, base: &Path) -> PathBuf {
    let expanded = expand_tilde(raw);
    if expanded.is_absolute() {
        expanded
    } else {
        base.join(expanded)
    }
}

/// Resolve override effective.
#[must_use]
#[inline]
pub fn resolve_override_effective(raw: &Path, base: &Path) -> (PathBuf, PathBuf) {
    let display = resolve_override_display(raw, base);
    let effective = canonicalize_or_keep(&display);
    (effective, display)
}

/// Discover.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn discover(
    start: &Path,
    override_dir: Option<&Path>,
    fs: &dyn Fs,
) -> Result<PathBuf, DiscoverError> {
    if let Some(dir) = override_dir {
        if has_module(fs, dir) {
            return Ok(dir.to_path_buf());
        }
        if let Some(reason) = fs.broken_marker_hint(dir) {
            return Err(DiscoverError::UnreadableOverride {
                path: dir.to_path_buf(),
                reason,
            });
        }
        if legacy_marker(fs, dir) {
            return Err(DiscoverError::UnsupportedLegacy {
                dir: dir.to_path_buf(),
            });
        }
        return Err(DiscoverError::InvalidOverride {
            path: dir.to_path_buf(),
        });
    }
    let mut searched = Vec::new();
    let mut legacy: Option<PathBuf> = None;
    for dir in start.ancestors() {
        searched.push(dir.to_path_buf());
        if has_module(fs, dir) {
            return Ok(dir.to_path_buf());
        }
        if let Some(reason) = fs.broken_marker_hint(dir) {
            return Err(DiscoverError::UnreadableMarker {
                path: dir.to_path_buf(),
                reason,
            });
        }
        if legacy.is_none() && legacy_marker(fs, dir) {
            legacy = Some(dir.to_path_buf());
        }
    }
    if let Some(dir) = legacy {
        return Err(DiscoverError::UnsupportedLegacy { dir });
    }
    Err(DiscoverError::NotFound { searched })
}

/// Discover real.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn discover_real(start: &Path, override_dir: Option<&Path>) -> Result<PathBuf, DiscoverError> {
    let effective_start = canonicalize_or_keep(start);
    override_dir.map_or_else(
        || match discover(&effective_start, None, &RealFs) {
            Ok(workspace) => Ok(canonicalize_or_keep(&workspace)),
            Err(err) => Err(err),
        },
        |raw| {
            let (effective, display) = resolve_override_effective(raw, &effective_start);
            match discover(&effective_start, Some(&effective), &RealFs) {
                Ok(workspace) => Ok(workspace),
                Err(DiscoverError::InvalidOverride { path: _original }) => {
                    Err(DiscoverError::InvalidOverride { path: display })
                }
                Err(DiscoverError::UnsupportedLegacy { dir: _original }) => {
                    Err(DiscoverError::UnsupportedLegacy { dir: display })
                }
                Err(DiscoverError::UnreadableOverride {
                    reason,
                    path: _original,
                }) => Err(DiscoverError::UnreadableOverride {
                    path: display,
                    reason,
                }),
                Err(err) => Err(err), // LCOV_EXCL_LINE - reason: discover with an override never returns another error, issue: 8104
            }
        },
    )
}

/// Bazel run dir.
#[must_use]
#[inline]
pub fn bazel_run_dir(value: Option<&OsStr>, cwd: &Path) -> PathBuf {
    let dir = value
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .unwrap_or_else(|| cwd.to_path_buf());
    canonicalize_or_keep(&dir)
}

/// Output base of execroot.
#[must_use]
#[inline]
pub fn output_base_of_execroot(execroot: &Path) -> Option<PathBuf> {
    if !execroot.is_absolute() {
        return None;
    }
    let parent = execroot.parent()?;
    if parent.file_name()? != "execroot" {
        return None;
    }
    parent.parent().map(Path::to_path_buf)
}

/// Run output base.
#[must_use]
#[inline]
pub fn run_output_base() -> Option<PathBuf> {
    output_base_of_value(env::var_os("BUILD_EXECROOT"))
}

fn output_base_of_value(value: Option<OsString>) -> Option<PathBuf> {
    let execroot = value.filter(|raw| !raw.is_empty())?;
    output_base_of_execroot(Path::new(&execroot))
}

/// Workspace start.
#[must_use]
#[inline]
pub fn workspace_start(cwd: &Path) -> PathBuf {
    bazel_run_dir(env::var_os("BUILD_WORKSPACE_DIRECTORY").as_deref(), cwd)
}

/// Current directory.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn current_directory() -> io::Result<PathBuf> {
    Ok(bazel_run_dir(
        env::var_os("BUILD_WORKING_DIRECTORY").as_deref(),
        &env::current_dir()?,
    ))
}

/// Is ci value.
#[must_use]
#[inline]
pub fn is_ci_value(value: Option<&str>) -> bool {
    value.is_some_and(|text| {
        text.eq_ignore_ascii_case("true") || text == "1" || text.eq_ignore_ascii_case("yes")
    })
}

/// Is ci.
#[must_use]
#[inline]
pub fn is_ci() -> bool {
    is_ci_value(env::var("CI").ok().as_deref())
}

/// Is agent.
#[must_use]
#[inline]
pub fn is_agent(get: &dyn Fn(&str) -> Option<String>) -> bool {
    AGENT_ENVS
        .iter()
        .any(|name| get(name).is_some_and(|value| !value.is_empty()))
}

/// Redact url credentials.
#[must_use]
#[inline]
pub fn redact_url_credentials(text: &str) -> String {
    let mut redacted = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("://") {
        let (head, tail) = rest.split_at(start.saturating_add(3));
        redacted.push_str(head);
        let authority_end = tail
            .find(|cell: char| matches!(cell, '/' | '?' | '#') || cell.is_whitespace())
            .unwrap_or(tail.len());
        let (authority, after) = tail.split_at(authority_end);
        match authority.rsplit_once('@') {
            Some((_, host)) => {
                redacted.push_str("(credentials)@");
                redacted.push_str(host);
                rest = after;
            }
            None => rest = tail,
        }
    }
    redacted.push_str(rest);
    redacted
}

/// Validate startup option.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn validate_startup_option(token: &str) -> Result<String, StartupOptionError> {
    let Some(bare) = token.strip_prefix("--") else {
        let name = token.split('=').next().unwrap_or(token);
        return Err(StartupOptionError::UnsupportedStartup {
            flag: redact_url_credentials(name),
        });
    };
    let (name, value) = match bare.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (bare, None),
    };
    if name.is_empty() || !QUALIFIED_STARTUP_OPTIONS.contains(&name) {
        return Err(StartupOptionError::UnsupportedStartup {
            flag: name.to_owned(),
        });
    }
    match value {
        Some(path) if !path.is_empty() => Ok(token.to_owned()),
        _ => Err(StartupOptionError::MissingValue {
            flag: name.to_owned(),
        }),
    }
}

/// Startup argv.
#[must_use]
#[inline]
pub fn startup_argv(startup_options: &[String]) -> Vec<String> {
    launcher_head(current(), startup_options)
}

/// Startup argv with.
#[cfg(test)]
#[must_use]
#[inline]
pub fn startup_argv_with(policy: &BazelRcPolicy, startup_options: &[String]) -> Vec<String> {
    launcher_head(policy, startup_options)
}

/// Takes shared settings.
#[must_use]
#[inline]
pub fn takes_shared_settings(verb: &str) -> bool {
    SHARED_SETTINGS_VERBS.contains(&verb)
}

/// Head settings.
#[must_use]
#[inline]
pub fn head_settings(repo: &str) -> Vec<String> {
    BAZEL_SETTINGS
        .iter()
        .map(|setting| setting.replacen("@rules_dx//", &format!("@{repo}//"), 1))
        .collect()
}

/// Preset sets settings.
#[must_use]
#[inline]
pub fn preset_sets_settings(preset: &str, repo: &str) -> bool {
    let lines: Vec<&str> = preset.lines().map(str::trim).collect();
    head_settings(repo)
        .iter()
        .all(|setting| lines.contains(&format!("build {setting}").as_str()))
}

fn launcher_head(policy: &BazelRcPolicy, startup_options: &[String]) -> Vec<String> {
    let opts = policy.startup_opts();
    let mut argv = Vec::with_capacity(
        2usize
            .saturating_add(opts.len())
            .saturating_add(startup_options.len()),
    );
    argv.push(launcher_argv0().to_owned());
    for opt in opts {
        argv.push((*opt).to_owned());
    }
    if let Some(secs) = policy.slot_idle_secs {
        argv.push(format!("--max_idle_secs={secs}"));
    }
    argv.extend(policy.slot_heap_args.iter().cloned());
    argv.extend(startup_options.iter().cloned());
    argv
}

/// Describe scope.
#[must_use]
#[inline]
pub fn describe_scope(scope: &Scope) -> String {
    match *scope {
        Scope::Repository => "//...".to_owned(),
        Scope::Pattern(ref pattern) => pattern.clone(),
        Scope::Labels(ref labels) => labels.join(" "),
        Scope::ResolvedOwners(ref owners) => owners.join(" "),
        Scope::Count(count) => {
            if count == 1 {
                "1 target".to_owned()
            } else {
                format!("{count} targets")
            }
        }
    }
}

/// Operation summary.
#[must_use]
#[inline]
pub fn operation_summary(command: &str, phase: &str, scope: &Scope) -> String {
    format!("Running {command} {phase} for {}", describe_scope(scope))
}

fn forward_usage(code: &str, flag: &str, rest: &str) -> DxError {
    DxError::usage(format!("{code}: --{flag} {rest}"))
}

fn forward_internal(detail: &str) -> DxError {
    DxError::failure(format!("internal_error: {detail}; {BUG_REPORT_HINT}"))
}

/// Conflicting option.
#[must_use]
#[inline]
pub fn conflicting_option<Text>(flag: Text) -> DxError
where
    Text: AsRef<str>,
{
    forward_usage(
        "conflicting_option",
        flag.as_ref(),
        "conflicts with required workflow policy",
    )
}

/// Startup option.
#[must_use]
#[inline]
pub fn startup_option<Text>(flag: Text) -> DxError
where
    Text: AsRef<str>,
{
    forward_usage(
        "invalid_usage",
        flag.as_ref(),
        "is a startup option; use native bazel",
    )
}

/// Test binary args.
#[must_use]
#[inline]
pub fn test_binary_args<Text>(flag: Text) -> DxError
where
    Text: AsRef<str>,
{
    forward_usage(
        "invalid_usage",
        flag.as_ref(),
        "targets the test binary; use native bazel",
    )
}

/// Invalid required option.
#[must_use]
#[inline]
pub fn invalid_required_option<Text>(flag: Text) -> DxError
where
    Text: AsRef<str>,
{
    forward_internal(&format!(
        "required workflow option --{} is missing",
        flag.as_ref()
    ))
}

/// Invalid setting.
#[must_use]
#[inline]
pub fn invalid_setting<Text>(option: Text) -> DxError
where
    Text: AsRef<str>,
{
    forward_internal(&format!(
        "malformed required setting {}; expected --name=value",
        option.as_ref()
    ))
}

/// Unsupported command.
#[must_use]
#[inline]
pub fn unsupported_command<Text>(command: Text) -> DxError
where
    Text: AsRef<str>,
{
    forward_internal(&format!("{} does not support this plan", command.as_ref()))
}

/// Flag name.
#[must_use]
#[inline]
pub fn flag_name(arg: &str) -> Option<String> {
    let bare = arg.strip_prefix("--")?;
    if bare.is_empty() {
        return None;
    }
    Some(bare.split('=').next().unwrap_or("").to_owned()).filter(|name| !name.is_empty())
}

/// Is startup option.
#[must_use]
#[inline]
pub fn is_startup_option(arg: &str) -> bool {
    flag_name(arg).is_some_and(|name| STARTUP_OPTIONS.contains(&name.as_str()))
}

/// Is test binary arg.
#[must_use]
#[inline]
pub fn is_test_binary_arg(arg: &str) -> bool {
    flag_name(arg).is_some_and(|name| name == "test_arg")
}

fn accepts_test_binary_arg(bazel_command: &str) -> bool {
    matches!(bazel_command, "test" | "coverage")
}

/// Check protected.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn check_protected(
    user_args: &[String],
    protected: &[ProtectedFlag],
) -> Result<Vec<String>, DxError> {
    let mut kept = Vec::with_capacity(user_args.len());
    for arg in user_args {
        let name = flag_name(arg);
        let found = name
            .as_ref()
            .and_then(|flag_key| protected.iter().find(|flag| flag.name == *flag_key));
        match (found, name) {
            (Some(guard), _) => match guard.required {
                Some(ref required) if arg == required => kept.push(required.clone()),
                _ if guard.allowed.iter().any(|allowed| allowed == arg) => kept.push(arg.clone()),
                Some(_) | None => {
                    return Err(conflicting_option(&guard.name));
                }
            },
            (None, _) => kept.push(arg.clone()),
        }
    }
    Ok(kept)
}

#[expect(
    clippy::disallowed_methods,
    reason = "the banned wrapper delegates to its policy form"
)]
/// Build workflow argv.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn build_workflow_argv(
    bazel_command: &str,
    user_options: &[String],
    required_options: &[String],
    protected: &[ProtectedFlag],
    labels: &[String],
    startup_options: &[String],
) -> Result<Vec<String>, DxError> {
    let share = share();
    build_workflow_argv_with(
        ArgvPolicy {
            rc: current(),
            share: share.as_ref(),
        },
        bazel_command,
        user_options,
        required_options,
        protected,
        labels,
        startup_options,
    )
}

/// Build workflow argv with.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn build_workflow_argv_with(
    policy: ArgvPolicy<'_>,
    bazel_command: &str,
    user_options: &[String],
    required_options: &[String],
    protected: &[ProtectedFlag],
    labels: &[String],
    startup_options: &[String],
) -> Result<Vec<String>, DxError> {
    for arg in user_options {
        if is_startup_option(arg) {
            let flag = flag_name(arg).unwrap_or_default();
            return Err(startup_option(flag));
        }
        if is_test_binary_arg(arg) && !accepts_test_binary_arg(bazel_command) {
            let flag = flag_name(arg).unwrap_or_default();
            return Err(test_binary_args(flag));
        }
    }
    let canonical = check_protected(user_options, protected)?;
    let verb_options = policy
        .rc
        .verb_options(bazel_command, policy.share, &canonical);
    let mut argv = launcher_head(policy.rc, startup_options);
    argv.reserve(
        1usize
            .saturating_add(verb_options.len())
            .saturating_add(required_options.len())
            .saturating_add(canonical.len())
            .saturating_add(labels.len()),
    );
    argv.push(bazel_command.to_owned());
    argv.extend(verb_options);
    argv.extend(canonical);
    argv.extend(required_options.iter().cloned());
    if labels.iter().any(|label| label.starts_with('-')) {
        argv.push("--".to_owned());
    }
    argv.extend(labels.iter().cloned());
    Ok(argv)
}

/// Pre exec code.
#[must_use]
#[inline]
pub const fn pre_exec_code() -> i32 {
    EXIT_PRE_EXEC
}

/// Operational code.
#[must_use]
#[inline]
pub const fn operational_code() -> i32 {
    EXIT_OPERATIONAL
}

/// Broken pipe code.
#[must_use]
#[inline]
pub const fn broken_pipe_code() -> i32 {
    EXIT_BROKEN_PIPE
}

/// Interrupted code.
#[must_use]
#[inline]
pub const fn interrupted_code(signo: i32) -> i32 {
    128i32.saturating_add(signo)
}

/// Is broken pipe io.
#[must_use]
#[inline]
pub fn is_broken_pipe_io(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::BrokenPipe
}

/// Stdout io code.
#[must_use]
#[inline]
pub fn stdout_io_code(error: &io::Error) -> i32 {
    if is_broken_pipe_io(error) {
        EXIT_BROKEN_PIPE
    } else {
        EXIT_OPERATIONAL
    }
}

/// Disk space.
#[must_use]
#[inline]
pub fn disk_space(path: &Path) -> Option<DiskSpace> {
    let dir = path.ancestors().find(|ancestor| ancestor.is_dir())?;
    dir_disk_space(dir)
}

fn dir_disk_space(dir: &Path) -> Option<DiskSpace> {
    let space = disk_usage(dir).ok()?;
    (space.total != 0).then_some(DiskSpace {
        free: space.free,
        total: space.total,
    })
}

/// Pinned env.
#[must_use]
#[inline]
pub fn pinned_env(var: &str) -> PinnedVar {
    PinnedVar::classify(env::var_os(var))
}

/// Github token.
#[must_use]
#[inline]
pub fn github_token() -> Option<String> {
    github_token_from(|name| env::var(name).ok())
}

fn github_token_from(lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    ["GH_TOKEN", "GITHUB_TOKEN"]
        .into_iter()
        .find_map(|name| lookup(name).filter(|value| !value.is_empty()))
}

/// Version line.
#[must_use]
#[inline]
pub fn version_line(path: &Path, stop: &dyn Fn() -> Option<i32>) -> Option<String> {
    first_line_within(vec![path.as_os_str().to_owned(), "--version".into()], stop)
}

fn first_line_within(argv: Vec<OsString>, stop: &dyn Fn() -> Option<i32>) -> Option<String> {
    let spec = lifecycle::SpawnSpec::new(
        argv,
        lifecycle::CapturePolicy::new(64 * 1024),
        PathBuf::from("."),
        lifecycle::Descendants::Owned,
        lifecycle::EnvPolicy::Controlled { vars: Vec::new() },
        VERSION_TIMEOUT,
    );
    let outcome = lifecycle::run_within_until(&spec, VERSION_CLEANUP, stop).ok()?;
    if let lifecycle::ChildOutcome::Finished {
        exit: lifecycle::Exit::Code(0),
        stdout,
        stderr: _stderr,
    } = outcome
    {
        String::from_utf8_lossy(&stdout)
            .lines()
            .next()
            .map(|line| line.trim().to_owned())
    } else {
        None
    }
}

/// Remove tree.
#[must_use]
#[inline]
pub fn remove_tree(path: &Path) -> bool {
    if fs::remove_dir_all(path).is_err() {
        make_writable(path);
        dx_atomic_fs::discard_dir(path);
    }
    !path.exists()
}

/// Probe.
#[must_use]
#[inline]
pub fn probe<I, S>(program: &str, args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "the argv carries no build settings"
)]
#[path = "lib_tests.rs"]
mod lib_tests;
