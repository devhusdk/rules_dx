#![forbid(unsafe_code)]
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

pub mod bazel_sh;
pub mod rc;
pub mod remote_cache;
pub mod root_lock;
pub mod runner;
pub mod slot_pool;
pub mod stderr_tail;

extern crate alloc;

use dx_error::DxError;
use dx_os_sys::fs::{make_writable, space as disk_usage};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use core::time::Duration;
use dx_process_core::{capture, interrupted, launcher_argv0, lifecycle};
use rc::{BazelRcPolicy, LocalShare, build_verb_options, current, share, user_cache_dir};
use std::env;
use std::fs;
use std::fs::File;
use std::process::Stdio;

pub const AGENT_BYPASS_ENV: &str = "DX_AGENT_BYPASS";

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

pub const WORKFLOW_STARTUP_OPTS: &[&str] = &["--nohome_rc", "--nosystem_rc"];

pub const QUALIFIED_STARTUP_OPTIONS: &[&str] = &["output_base", "output_user_root"];

pub const SHARED_SETTINGS_VERBS: [&str; 6] =
    ["build", "test", "coverage", "run", "cquery", "aquery"];

pub const CLIPPY_DIAGNOSTICS_FLAG: &str = "--@rules_dx//config:clippy_output_diagnostics=true";

pub const RUSTC_DIAGNOSTICS_FLAG: &str = "--@rules_dx//config:rustc_output_diagnostics=true";

pub const BAZEL_SETTINGS: [&str; 2] = [CLIPPY_DIAGNOSTICS_FLAG, RUSTC_DIAGNOSTICS_FLAG];

pub const BUG_REPORT_HINT: &str = "this is a dx bug; report it at https://github.com/devhusdk/rules_dx/issues/new?template=bug_report.md with the output of dx version";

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

pub const EXIT_SUCCESS: i32 = dx_error::EXIT_SUCCESS;
pub const EXIT_OPERATIONAL: i32 = dx_error::EXIT_FAILURE;
pub const EXIT_PRE_EXEC: i32 = dx_error::EXIT_USAGE;
pub const EXIT_BROKEN_PIPE: i32 = 128 + 13;

const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

const VERSION_CLEANUP: lifecycle::CleanupBudget = lifecycle::CleanupBudget::new(
    Duration::from_secs(1),
    Duration::from_secs(1),
    Duration::from_secs(1),
);

pub trait Fs {
    #[inline]
    fn broken_marker_hint(&self, dir: &Path) -> Option<String> {
        let _: &Path = dir;
        None
    }
    fn is_file(&self, path: &Path) -> bool;
}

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

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DiscoverError {
    #[error("--workspace {path} has no MODULE.bazel (workspace_not_found)", path = path.display())]
    InvalidOverride { path: PathBuf },
    #[error(
        "no MODULE.bazel in {searched_len} {directories}; run inside a workspace, pass --workspace <path>, or run dx init here to start one (workspace_not_found)",
        searched_len = searched.len(),
        directories = if searched.len() == 1 { "directory" } else { "directories" }
    )]
    NotFound { searched: Vec<PathBuf> },
    #[error("{path}/MODULE.bazel is unreadable ({reason}); check the symlink target or permissions (workspace_unreadable)", path = path.display())]
    UnreadableMarker { path: PathBuf, reason: String },
    #[error("--workspace {path}: MODULE.bazel is unreadable ({reason}); check the symlink target or permissions (workspace_unreadable)", path = path.display())]
    UnreadableOverride { path: PathBuf, reason: String },
    #[error(
        "{dir} has a WORKSPACE file but no MODULE.bazel; add MODULE.bazel to use dx (unsupported_workspace)",
        dir = dir.display()
    )]
    UnsupportedLegacy { dir: PathBuf },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum StartupOptionError {
    #[error("missing value: --bazel-startup-option --{flag} needs =<path>")]
    MissingValue { flag: String },
    #[error(
        "unsupported startup option: --{flag}; want --output_base=<path>|--output_user_root=<path>"
    )]
    UnsupportedStartup { flag: String },
}

impl StartupOptionError {
    #[must_use]
    #[inline]
    pub fn offending(&self) -> String {
        match *self {
            Self::MissingValue { ref flag } => format!("--{flag}"),
            Self::UnsupportedStartup { ref flag } => flag.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct BazelHead {
    pub options: Vec<String>,
    pub settings: Vec<String>,
    pub startup: Vec<String>,
}

impl BazelHead {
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

    #[must_use]
    #[inline]
    pub const fn new(options: Vec<String>, settings: Vec<String>, startup: Vec<String>) -> Self {
        Self {
            options,
            settings,
            startup,
        }
    }

    #[must_use]
    #[inline]
    pub fn with_options(self, options: Vec<String>) -> Self {
        Self { options, ..self }
    }

    #[must_use]
    #[inline]
    pub fn with_settings(self, settings: Vec<String>) -> Self {
        Self { settings, ..self }
    }

    #[must_use]
    #[inline]
    pub fn with_startup(self, startup: Vec<String>) -> Self {
        Self { startup, ..self }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Scope {
    Count(usize),
    Labels(Vec<String>),
    Pattern(String),
    Repository,
    ResolvedOwners(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ProtectedFlag {
    pub allowed: Vec<String>,
    pub name: String,
    pub required: Option<String>,
}

impl ProtectedFlag {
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

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct ArgvPolicy<'policy> {
    pub rc: &'policy BazelRcPolicy,
    pub share: Option<&'policy LocalShare>,
}

impl<'policy> ArgvPolicy<'policy> {
    #[must_use]
    #[inline]
    pub const fn new(rc: &'policy BazelRcPolicy, share: Option<&'policy LocalShare>) -> Self {
        Self { rc, share }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ChildStatus {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

impl ChildStatus {
    #[must_use]
    #[inline]
    pub const fn exited(code: i32) -> Self {
        Self {
            code: Some(code),
            signal: None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn new(code: Option<i32>, signal: Option<i32>) -> Self {
        Self { code, signal }
    }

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

pub trait Runner {
    #[inline]
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        let _: &Path = path;
        None
    }

    #[inline]
    fn pinned_tool(&self, var: &str) -> PinnedVar {
        let _: &str = var;
        PinnedVar::Unset
    }
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus>;

    #[inline]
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

    #[inline]
    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.run(argv, cwd, env)
    }

    #[inline]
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

    #[inline]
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

    #[inline]
    fn tool_version(&self, path: &Path) -> Option<String> {
        let _: &Path = path;
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiskSpace {
    pub free: u64,
    pub total: u64,
}

impl DiskSpace {
    #[must_use]
    #[inline]
    pub const fn new(free: u64, total: u64) -> Self {
        Self { free, total }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PinnedVar {
    NotAbsolute,
    Path(PathBuf),
    Unset,
}

impl PinnedVar {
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

#[must_use]
#[inline]
pub fn canonicalize_or_keep(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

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

#[must_use]
#[inline]
pub fn resolve_override_effective(raw: &Path, base: &Path) -> (PathBuf, PathBuf) {
    let display = resolve_override_display(raw, base);
    let effective = canonicalize_or_keep(&display);
    (effective, display)
}

#[inline]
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

#[inline]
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

#[must_use]
#[inline]
pub fn bazel_run_dir(value: Option<&OsStr>, cwd: &Path) -> PathBuf {
    let dir = value
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .unwrap_or_else(|| cwd.to_path_buf());
    canonicalize_or_keep(&dir)
}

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

#[must_use]
#[inline]
pub fn run_output_base() -> Option<PathBuf> {
    output_base_of_value(env::var_os("BUILD_EXECROOT"))
}

fn output_base_of_value(value: Option<OsString>) -> Option<PathBuf> {
    let execroot = value.filter(|raw| !raw.is_empty())?;
    output_base_of_execroot(Path::new(&execroot))
}

#[must_use]
#[inline]
pub fn workspace_start(cwd: &Path) -> PathBuf {
    bazel_run_dir(env::var_os("BUILD_WORKSPACE_DIRECTORY").as_deref(), cwd)
}

#[inline]
pub fn current_directory() -> io::Result<PathBuf> {
    Ok(bazel_run_dir(
        env::var_os("BUILD_WORKING_DIRECTORY").as_deref(),
        &env::current_dir()?,
    ))
}

#[must_use]
#[inline]
pub fn is_ci_value(value: Option<&str>) -> bool {
    value.is_some_and(|text| {
        text.eq_ignore_ascii_case("true") || text == "1" || text.eq_ignore_ascii_case("yes")
    })
}

#[must_use]
#[inline]
pub fn is_ci() -> bool {
    is_ci_value(env::var("CI").ok().as_deref())
}

#[must_use]
#[inline]
pub fn is_agent(get: &dyn Fn(&str) -> Option<String>) -> bool {
    AGENT_ENVS
        .iter()
        .any(|name| get(name).is_some_and(|value| !value.is_empty()))
}

#[must_use]
#[inline]
pub fn is_agent_bypass(get: &dyn Fn(&str) -> Option<String>) -> bool {
    get(AGENT_BYPASS_ENV).as_deref() == Some("1")
}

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

#[inline]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettinglessVerb {
    Clean,
    Info,
    Mod,
    Query,
}

impl SettinglessVerb {
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Info => "info",
            Self::Mod => "mod",
            Self::Query => "query",
        }
    }
}

#[must_use]
#[inline]
pub fn settingless_argv(verb: SettinglessVerb, startup_options: &[String]) -> Vec<String> {
    let mut argv = startup_argv(startup_options);
    argv.push(verb.name().to_owned());
    argv
}

#[must_use]
#[inline]
pub(crate) fn startup_argv(startup_options: &[String]) -> Vec<String> {
    launcher_head(current(), startup_options)
}

#[cfg(test)]
#[must_use]
#[inline]
pub fn startup_argv_with(policy: &BazelRcPolicy, startup_options: &[String]) -> Vec<String> {
    launcher_head(policy, startup_options)
}

const UPSTREAM_SETTINGS: [&str; 2] = [
    "--@rules_rust//rust/settings:clippy_output_diagnostics=true",
    "--@rules_rust//rust/settings:rustc_output_diagnostics=true",
];

const PROBE_TIMEOUT: Duration = Duration::from_secs(60);

#[must_use]
#[inline]
pub fn settings_in(repo: &str, bazel_command: &str, rust: bool) -> Vec<String> {
    if rust && takes_settings(bazel_command) {
        head_settings(repo)
    } else {
        Vec::new()
    }
}

#[inline]
pub fn setting_name(option: &str) -> Result<String, DxError> {
    let bare = option
        .strip_prefix("--")
        .ok_or_else(|| invalid_setting(option))?;
    let name = bare.split('=').next().unwrap_or("");
    if name.is_empty() {
        return Err(invalid_setting(option));
    }
    Ok(name.to_owned())
}

fn takes_settings(bazel_command: &str) -> bool {
    takes_shared_settings(bazel_command) || matches!(bazel_command, "fetch" | "vendor")
}

#[must_use]
#[inline]
pub fn takes_shared_settings(verb: &str) -> bool {
    SHARED_SETTINGS_VERBS.contains(&verb)
}

#[must_use]
#[inline]
pub fn head_settings(repo: &str) -> Vec<String> {
    BAZEL_SETTINGS
        .iter()
        .map(|setting| setting.replacen("@rules_dx//", &format!("@{repo}//"), 1))
        .collect()
}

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
    argv.extend(policy.slot_startup_options());
    argv.extend(startup_options.iter().cloned());
    argv
}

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

#[must_use]
#[inline]
pub fn unsupported_command<Text>(command: Text) -> DxError
where
    Text: AsRef<str>,
{
    forward_internal(&format!("{} does not support this plan", command.as_ref()))
}

#[must_use]
#[inline]
pub fn flag_name(arg: &str) -> Option<String> {
    let bare = arg.strip_prefix("--")?;
    if bare.is_empty() {
        return None;
    }
    Some(bare.split('=').next().unwrap_or("").to_owned()).filter(|name| !name.is_empty())
}

#[must_use]
#[inline]
pub fn is_startup_option(arg: &str) -> bool {
    flag_name(arg).is_some_and(|name| STARTUP_OPTIONS.contains(&name.as_str()))
}

#[must_use]
#[inline]
pub fn is_test_binary_arg(arg: &str) -> bool {
    flag_name(arg).is_some_and(|name| name == "test_arg")
}

fn accepts_test_binary_arg(bazel_command: &str) -> bool {
    matches!(bazel_command, "test" | "coverage")
}

#[inline]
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

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SharedSettingGuards {
    guards: Vec<ProtectedFlag>,
    required: Vec<String>,
}

impl SharedSettingGuards {
    #[inline]
    pub fn new(repo: &str, bazel_command: &str, rust: bool) -> Result<Self, DxError> {
        let required = settings_in(repo, bazel_command, rust);
        let upstream: &[&str] = if required.is_empty() {
            &[]
        } else {
            &UPSTREAM_SETTINGS
        };
        let mut guards = Vec::with_capacity(required.len().saturating_add(upstream.len()));
        for setting in required
            .iter()
            .map(String::as_str)
            .chain(upstream.iter().copied())
        {
            guards.push(ProtectedFlag::new(
                Vec::new(),
                setting_name(setting)?,
                Some(setting.to_owned()),
            ));
        }
        Ok(Self { guards, required })
    }
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct WorkflowArgv<'req> {
    pub bazel_command: &'req str,
    pub labels: &'req [String],
    pub protected: &'req [ProtectedFlag],
    pub required_options: &'req [String],
    pub settings: SharedSettingGuards,
    pub startup_options: &'req [String],
    pub user_options: &'req [String],
}

impl<'req> WorkflowArgv<'req> {
    #[must_use]
    #[inline]
    pub const fn new(bazel_command: &'req str, settings: SharedSettingGuards) -> Self {
        Self {
            bazel_command,
            labels: &[],
            protected: &[],
            required_options: &[],
            settings,
            startup_options: &[],
            user_options: &[],
        }
    }

    #[must_use]
    #[inline]
    pub fn with_labels(self, labels: &'req [String]) -> Self {
        Self { labels, ..self }
    }

    #[must_use]
    #[inline]
    pub fn with_protected(self, protected: &'req [ProtectedFlag]) -> Self {
        Self { protected, ..self }
    }

    #[must_use]
    #[inline]
    pub fn with_required_options(self, required_options: &'req [String]) -> Self {
        Self {
            required_options,
            ..self
        }
    }

    #[must_use]
    #[inline]
    pub fn with_startup_options(self, startup_options: &'req [String]) -> Self {
        Self {
            startup_options,
            ..self
        }
    }

    #[must_use]
    #[inline]
    pub fn with_user_options(self, user_options: &'req [String]) -> Self {
        Self {
            user_options,
            ..self
        }
    }
}

#[inline]
pub fn build_workflow_argv(request: WorkflowArgv<'_>) -> Result<Vec<String>, DxError> {
    let share = share();
    build_workflow_argv_with(
        ArgvPolicy {
            rc: current(),
            share: share.as_ref(),
        },
        request,
    )
}

#[inline]
pub fn build_workflow_argv_with(
    policy: ArgvPolicy<'_>,
    request: WorkflowArgv<'_>,
) -> Result<Vec<String>, DxError> {
    let WorkflowArgv {
        bazel_command,
        labels,
        protected: caller_guards,
        required_options: caller_required,
        settings,
        startup_options,
        user_options,
    } = request;
    let SharedSettingGuards {
        guards: setting_guards,
        required: mut required_all,
    } = settings;
    required_all.extend(caller_required.iter().cloned());
    let required_options = required_all.as_slice();
    let mut protected_all = caller_guards.to_vec();
    protected_all.extend(setting_guards);
    let protected = protected_all.as_slice();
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

#[must_use]
#[inline]
pub const fn pre_exec_code() -> i32 {
    EXIT_PRE_EXEC
}

#[must_use]
#[inline]
pub const fn operational_code() -> i32 {
    EXIT_OPERATIONAL
}

#[must_use]
#[inline]
pub const fn broken_pipe_code() -> i32 {
    EXIT_BROKEN_PIPE
}

#[must_use]
#[inline]
pub const fn interrupted_code(signo: i32) -> i32 {
    128i32.saturating_add(signo)
}

#[must_use]
#[inline]
pub fn is_broken_pipe_io(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::BrokenPipe
}

#[must_use]
#[inline]
pub fn stdout_io_code(error: &io::Error) -> i32 {
    if is_broken_pipe_io(error) {
        EXIT_BROKEN_PIPE
    } else {
        EXIT_OPERATIONAL
    }
}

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

#[must_use]
#[inline]
pub fn pinned_env(var: &str) -> PinnedVar {
    PinnedVar::classify(env::var_os(var))
}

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

#[must_use]
#[inline]
pub fn remove_tree(path: &Path) -> bool {
    if fs::remove_dir_all(path).is_err() {
        make_writable(path);
        dx_atomic_fs::discard_dir(path);
    }
    !path.exists()
}

#[must_use]
#[inline]
pub fn probe<I, S>(program: &str, args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut command = Command::new(program);
    let command = command.args(args).stdin(Stdio::null());
    capture::run_checked(command, PROBE_TIMEOUT)
        .ok()
        .map(|done| done.stdout_text())
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
