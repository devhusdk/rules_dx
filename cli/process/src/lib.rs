#![forbid(unsafe_code)]
#![deny(
    clippy::indexing_slicing,
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::string_slice
)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use dx_error::DxError;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicI32, Ordering};

pub mod bazel_sh;
pub mod capture;
pub mod groups;
pub mod lifecycle;
#[cfg(unix)]
pub mod procs;
#[cfg(windows)]
#[path = "procs_windows.rs"]
pub mod procs;
#[cfg(test)]
#[path = "procs_tests.rs"]
mod procs_tests;
pub mod rc;
mod runner;
pub mod shell;
pub mod slot_pool;
mod stderr_tail;

pub use rc::{
    DISK_CACHE_GC_MAX_AGE, DISK_CACHE_GC_MAX_SIZE, LocalShare, PRESET_LOCAL_RESOURCES, RcColor,
    RcPolicy, ShareToken, StartupPaths, VerbMask, build_verb_options, clear_share,
    clear_share_source, configure, configure_real, configure_real_in, current, default_disk_cache,
    downloader_config, repository_caches, set_share, set_share_source, share, startup_output_paths,
    user_cache_dir,
};
pub use runner::{BinaryRunner, Holding};
pub use stderr_tail::last_bazel_stderr;

pub trait Fs {
    fn is_file(&self, path: &Path) -> bool;
    fn broken_marker_hint(&self, dir: &Path) -> Option<String> {
        let _: &Path = dir;
        None
    }
}

pub struct RealFs;

impl Fs for RealFs {
    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn broken_marker_hint(&self, dir: &Path) -> Option<String> {
        let marker = dir.join("MODULE.bazel");
        if self.is_file(&marker) {
            return None;
        }
        if std::fs::symlink_metadata(&marker).is_err() {
            return None;
        }
        match std::fs::metadata(&marker) {
            Ok(_) => Some("symlink target is not a regular file".to_owned()),
            Err(err) => Some(err.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiscoverError {
    #[error(
        "no MODULE.bazel in {searched_len} {directories}; run inside a workspace, pass --workspace <path>, or run dx init here to start one (workspace_not_found)",
        searched_len = searched.len(),
        directories = if searched.len() == 1 { "directory" } else { "directories" }
    )]
    NotFound { searched: Vec<PathBuf> },
    #[error(
        "{dir} has a WORKSPACE file but no MODULE.bazel; add MODULE.bazel to use dx (unsupported_workspace)",
        dir = dir.display()
    )]
    UnsupportedLegacy { dir: PathBuf },
    #[error("--workspace {path} has no MODULE.bazel (workspace_not_found)", path = path.display())]
    InvalidOverride { path: PathBuf },
    #[error("--workspace {path}: MODULE.bazel is unreadable ({reason}); check the symlink target or permissions (workspace_unreadable)", path = path.display())]
    UnreadableOverride { path: PathBuf, reason: String },
    #[error("{path}/MODULE.bazel is unreadable ({reason}); check the symlink target or permissions (workspace_unreadable)", path = path.display())]
    UnreadableMarker { path: PathBuf, reason: String },
}

fn has_module(fs: &dyn Fs, dir: &Path) -> bool {
    fs.is_file(&dir.join("MODULE.bazel"))
}

fn legacy_marker(fs: &dyn Fs, dir: &Path) -> bool {
    fs.is_file(&dir.join("WORKSPACE")) || fs.is_file(&dir.join("WORKSPACE.bazel"))
}

/// The user's home directory: a non-empty `HOME`, else a non-empty `USERPROFILE`.
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    home_with(|name| std::env::var_os(name)).map(PathBuf::from)
}

// An empty HOME (`env -i HOME=`, some CI containers) counts as unset; joining onto "" would
// turn `~/x` into a relative path.
pub(crate) fn home_with<T: AsRef<OsStr>>(env_get: impl Fn(&str) -> Option<T>) -> Option<T> {
    let non_empty = |name: &str| env_get(name).filter(|value| !value.as_ref().is_empty());
    non_empty("HOME").or_else(|| non_empty("USERPROFILE"))
}

#[must_use]
pub fn expand_tilde(path: &Path) -> PathBuf {
    expand_tilde_with(path, home_dir().map(PathBuf::into_os_string))
}

fn expand_tilde_with(path: &Path, home: Option<OsString>) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path.to_path_buf();
    };
    let is_bare = text == "~";
    let is_home_prefixed = text.starts_with("~/") || text.starts_with("~\\");
    if !is_bare && !is_home_prefixed {
        return path.to_path_buf();
    }
    let Some(home) = home else {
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
pub fn canonicalize_or_keep(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

#[must_use]
pub fn resolve_override_display(raw: &Path, base: &Path) -> PathBuf {
    let expanded = expand_tilde(raw);
    if expanded.is_absolute() {
        expanded
    } else {
        base.join(expanded)
    }
}

#[must_use]
pub fn resolve_override_effective(raw: &Path, base: &Path) -> (PathBuf, PathBuf) {
    let display = resolve_override_display(raw, base);
    let effective = canonicalize_or_keep(&display);
    (effective, display)
}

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

pub fn discover_real(start: &Path, override_dir: Option<&Path>) -> Result<PathBuf, DiscoverError> {
    let effective_start = canonicalize_or_keep(start);
    if let Some(raw) = override_dir {
        let (effective, display) = resolve_override_effective(raw, &effective_start);
        match discover(&effective_start, Some(&effective), &RealFs) {
            Ok(workspace) => Ok(workspace),
            Err(DiscoverError::InvalidOverride { .. }) => {
                Err(DiscoverError::InvalidOverride { path: display })
            }
            Err(DiscoverError::UnsupportedLegacy { .. }) => {
                Err(DiscoverError::UnsupportedLegacy { dir: display })
            }
            Err(DiscoverError::UnreadableOverride { reason, .. }) => {
                Err(DiscoverError::UnreadableOverride {
                    path: display,
                    reason,
                })
            }
            Err(err) => Err(err), // LCOV_EXCL_LINE - reason: discover with an override never returns another error, issue: 8104, policy: docs/cli/commands/build-test-coverage.md
        }
    } else {
        match discover(&effective_start, None, &RealFs) {
            Ok(workspace) => Ok(canonicalize_or_keep(&workspace)),
            Err(err) => Err(err),
        }
    }
}

/// Picks an absolute `bazel run` directory value, else `cwd`, canonicalized.
pub fn bazel_run_dir(value: Option<&std::ffi::OsStr>, cwd: &Path) -> PathBuf {
    let dir = value
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .unwrap_or_else(|| cwd.to_path_buf());
    canonicalize_or_keep(&dir)
}

/// Names the output base behind a `bazel run` execution root (`<output_base>/execroot/<repo>`).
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

/// Returns the output base of the enclosing `bazel run`, read from `BUILD_EXECROOT`.
#[must_use]
pub fn run_output_base() -> Option<PathBuf> {
    output_base_of_value(std::env::var_os("BUILD_EXECROOT"))
}

fn output_base_of_value(value: Option<OsString>) -> Option<PathBuf> {
    let value = value.filter(|value| !value.is_empty())?;
    output_base_of_execroot(Path::new(&value))
}

#[must_use]
pub fn workspace_start(cwd: &Path) -> PathBuf {
    bazel_run_dir(
        std::env::var_os("BUILD_WORKSPACE_DIRECTORY").as_deref(),
        cwd,
    )
}

/// Returns the user's current directory, honoring `bazel run`.
pub fn current_directory() -> std::io::Result<PathBuf> {
    Ok(bazel_run_dir(
        std::env::var_os("BUILD_WORKING_DIRECTORY").as_deref(),
        &std::env::current_dir()?,
    ))
}

#[must_use]
pub fn is_ci_value(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        value.eq_ignore_ascii_case("true") || value == "1" || value.eq_ignore_ascii_case("yes")
    })
}

#[must_use]
pub fn is_ci() -> bool {
    is_ci_value(std::env::var("CI").ok().as_deref())
}

/// Environment variables that mark a process started by a coding agent.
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

/// Whether any agent marker is set to a non-empty value.
#[must_use]
pub fn is_agent(get: &dyn Fn(&str) -> Option<String>) -> bool {
    AGENT_ENVS
        .iter()
        .any(|name| get(name).is_some_and(|value| !value.is_empty()))
}

pub const BAZEL_CHILD_ENV: &str = "DX_BAZEL_CHILD";

pub fn bazel_env_defaults(
    get: &dyn Fn(&str) -> Option<std::ffi::OsString>,
    linux: bool,
) -> Vec<(&'static str, &'static str)> {
    let tunables = get("GLIBC_TUNABLES")
        .is_some_and(|value| value.to_string_lossy().contains("glibc.malloc.arena_max"));
    let mut defaults = vec![(BAZEL_CHILD_ENV, "1")];
    if linux && get("MALLOC_ARENA_MAX").is_none() && !tunables {
        defaults.push(("MALLOC_ARENA_MAX", "2"));
    }
    defaults
}

/// One change dx makes to the environment of each Bazel it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnvChange {
    Set(OsString),
    Remove,
}

/// Changes dx decides at startup for every Bazel it starts, such as `BAZEL_SH`.
///
/// dx keeps them here instead of writing its own environment: `set_var` is
/// unsound once any thread runs, and the changes only matter to Bazel.
static BAZEL_ENV: std::sync::OnceLock<Vec<(&'static str, EnvChange)>> = std::sync::OnceLock::new();

/// Records the startup environment changes for every Bazel this process starts.
///
/// The first call wins; dx makes it once, after it parses the command line.
pub fn init_bazel_env(changes: Vec<(&'static str, EnvChange)>) {
    drop(BAZEL_ENV.set(changes));
}

/// Gives `command` the Bazel environment when it runs the Bazel launcher.
///
/// That is `bazel_env_defaults` for this host plus the changes recorded by
/// `init_bazel_env`. Other programs are left alone, and a variable the caller
/// already set or removed on `command` keeps the caller's choice.
pub fn apply_bazel_env(command: &mut Command) {
    let mut changes: Vec<(&'static str, EnvChange)> =
        bazel_env_defaults(&|name| std::env::var_os(name), cfg!(target_os = "linux"))
            .into_iter()
            .map(|(key, value)| (key, EnvChange::Set(OsString::from(value))))
            .collect();
    changes.extend(BAZEL_ENV.get().into_iter().flatten().cloned());
    apply_env_changes(command, &changes);
}

fn apply_env_changes(command: &mut Command, changes: &[(&'static str, EnvChange)]) {
    if command.get_program() != OsStr::new(launcher_argv0()) {
        return;
    }
    for (key, change) in changes {
        if command.get_envs().any(|(name, _)| name == OsStr::new(key)) {
            continue;
        }
        match change {
            EnvChange::Set(value) => command.env(key, value),
            EnvChange::Remove => command.env_remove(key),
        };
    }
}

#[must_use]
pub fn launcher_argv0() -> &'static str {
    "bazel"
}

pub const WORKFLOW_STARTUP_OPTS: &[&str] = &["--nohome_rc", "--nosystem_rc"];

pub const QUALIFIED_STARTUP_OPTIONS: &[&str] = &["output_base", "output_user_root"];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StartupOptionError {
    #[error("missing value: --bazel-startup-option --{flag} needs =<path>")]
    MissingValue { flag: String },
    #[error(
        "unsupported startup option: --{flag}; want --output_base=<path>|--output_user_root=<path>"
    )]
    UnsupportedStartup { flag: String },
}

/// Replaces the user and password of every `scheme://user:pass@host` in `text`.
#[must_use]
pub fn redact_url_credentials(text: &str) -> String {
    let mut redacted = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("://") {
        let (head, tail) = rest.split_at(start + 3);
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

#[must_use]
pub fn startup_argv(startup_options: &[String]) -> Vec<String> {
    launcher_head(current(), startup_options)
}

/// The launcher and startup flags under an explicit rc policy.
#[cfg(test)]
#[must_use]
pub fn startup_argv_with(policy: &RcPolicy, startup_options: &[String]) -> Vec<String> {
    launcher_head(policy, startup_options)
}

/// Verbs whose analysis depends on the shared dx settings.
pub const SHARED_SETTINGS_VERBS: [&str; 6] =
    ["build", "test", "coverage", "run", "cquery", "aquery"];

/// Whether `verb` must carry the shared dx settings.
#[must_use]
pub fn takes_shared_settings(verb: &str) -> bool {
    SHARED_SETTINGS_VERBS.contains(&verb)
}

pub const CLIPPY_DIAGNOSTICS_FLAG: &str = "--@rules_dx//config:clippy_output_diagnostics=true";

pub const RUSTC_DIAGNOSTICS_FLAG: &str = "--@rules_dx//config:rustc_output_diagnostics=true";

/// The settings dx adds to every build-like verb, spelled for `@rules_dx`.
pub const BAZEL_SETTINGS: [&str; 2] = [CLIPPY_DIAGNOSTICS_FLAG, RUSTC_DIAGNOSTICS_FLAG];

/// The shared settings spelled with `repo`, for a `BazelHead`.
#[must_use]
pub fn head_settings(repo: &str) -> Vec<String> {
    BAZEL_SETTINGS
        .iter()
        .map(|setting| setting.replacen("@rules_dx//", &format!("@{repo}//"), 1))
        .collect()
}

/// Whether the correctness bazelrc text `layer` sets every shared setting spelled with `repo`.
#[must_use]
pub fn layer_sets_settings(layer: &str, repo: &str) -> bool {
    let lines: Vec<&str> = layer.lines().map(str::trim).collect();
    head_settings(repo)
        .iter()
        .all(|setting| lines.contains(&format!("build {setting}").as_str()))
}

fn launcher_head(policy: &RcPolicy, startup_options: &[String]) -> Vec<String> {
    let opts = policy.startup_opts();
    let mut argv = Vec::with_capacity(2 + opts.len() + startup_options.len());
    argv.push(launcher_argv0().to_owned());
    for opt in opts {
        argv.push((*opt).to_owned());
    }
    if let Some(secs) = policy.slot_idle_secs {
        argv.push(format!("--max_idle_secs={secs}"));
    }
    if let Some(heap) = &policy.slot_heap_arg {
        argv.push(heap.clone());
    }
    argv.extend(startup_options.iter().cloned());
    argv
}

/// Startup flags and per-call options that every dx Bazel call starts with.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BazelHead {
    pub startup: Vec<String>,
    pub options: Vec<String>,
    /// Shared dx settings; added only for verbs in `SHARED_SETTINGS_VERBS`.
    pub settings: Vec<String>,
}

impl BazelHead {
    /// The launcher, startup flags, verb, verb options, then the head options.
    #[must_use]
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Repository,
    Pattern(String),
    Labels(Vec<String>),
    ResolvedOwners(Vec<String>),
    Count(usize),
}

#[must_use]
pub fn describe_scope(scope: &Scope) -> String {
    match scope {
        Scope::Repository => "//...".to_owned(),
        Scope::Pattern(pattern) => pattern.clone(),
        Scope::Labels(labels) => labels.join(" "),
        Scope::ResolvedOwners(owners) => owners.join(" "),
        Scope::Count(count) => {
            if *count == 1 {
                "1 target".to_owned()
            } else {
                format!("{count} targets")
            }
        }
    }
}

#[must_use]
pub fn operation_summary(command: &str, phase: &str, scope: &Scope) -> String {
    format!("Running {command} {phase} for {}", describe_scope(scope))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedFlag {
    pub name: String,
    pub required: Option<String>,
    pub allowed: Vec<String>,
}

/// Tells the user where to report a dx bug.
pub const BUG_REPORT_HINT: &str = "this is a dx bug; report it at https://github.com/devhusdk/rules_dx/issues/new?template=bug_report.md with the output of dx version";

fn forward_usage(code: &str, flag: &str, rest: &str) -> DxError {
    DxError::usage(format!("{code}: --{flag} {rest}"))
}

fn forward_internal(detail: &str) -> DxError {
    DxError::failure(format!("internal_error: {detail}; {BUG_REPORT_HINT}"))
}

pub fn conflicting_option(flag: impl AsRef<str>) -> DxError {
    forward_usage(
        "conflicting_option",
        flag.as_ref(),
        "conflicts with required workflow policy",
    )
}

pub fn startup_option(flag: impl AsRef<str>) -> DxError {
    forward_usage(
        "invalid_usage",
        flag.as_ref(),
        "is a startup option; use native bazel",
    )
}

pub fn test_binary_args(flag: impl AsRef<str>) -> DxError {
    forward_usage(
        "invalid_usage",
        flag.as_ref(),
        "targets the test binary; use native bazel",
    )
}

pub fn invalid_required_option(flag: impl AsRef<str>) -> DxError {
    forward_internal(&format!(
        "required workflow option --{} is missing",
        flag.as_ref()
    ))
}

pub fn invalid_setting(option: impl AsRef<str>) -> DxError {
    forward_internal(&format!(
        "malformed required setting {}; expected --name=value",
        option.as_ref()
    ))
}

pub fn unsupported_command(command: impl AsRef<str>) -> DxError {
    forward_internal(&format!("{} does not support this plan", command.as_ref()))
}

/// Returns the option name of a `--name` or `--name=value` token.
#[must_use]
pub fn flag_name(arg: &str) -> Option<String> {
    let bare = arg.strip_prefix("--")?;
    if bare.is_empty() {
        return None;
    }
    Some(bare.split('=').next().unwrap_or("").to_owned()).filter(|name| !name.is_empty())
}

/// Bazel startup options rejected after `--`.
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

#[must_use]
pub fn is_startup_option(arg: &str) -> bool {
    match flag_name(arg) {
        Some(name) => STARTUP_OPTIONS.contains(&name.as_str()),
        None => false,
    }
}

#[must_use]
pub fn is_test_binary_arg(arg: &str) -> bool {
    match flag_name(arg) {
        Some(name) => name == "test_arg",
        None => false,
    }
}

fn accepts_test_binary_arg(bazel_command: &str) -> bool {
    matches!(bazel_command, "test" | "coverage")
}

pub fn check_protected(
    user_args: &[String],
    protected: &[ProtectedFlag],
) -> Result<Vec<String>, DxError> {
    let mut kept = Vec::with_capacity(user_args.len());
    for arg in user_args {
        let name = flag_name(arg);
        let guard = match &name {
            Some(name) => protected.iter().find(|flag| flag.name == *name),
            None => None,
        };
        match (guard, name) {
            (Some(guard), _) => match &guard.required {
                Some(required) if arg == required => kept.push(required.clone()),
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

/// The rc policy and slot share a workflow argv is built under.
#[derive(Debug, Clone, Copy)]
pub struct ArgvPolicy<'a> {
    pub rc: &'a RcPolicy,
    pub share: Option<&'a LocalShare>,
}

/// Builds a workflow argv; required options follow user options so dx values win.
#[expect(
    clippy::disallowed_methods,
    reason = "the banned wrapper delegates to its policy form"
)]
pub fn build_workflow_argv(
    bazel_command: &str,
    user_options: &[String],
    required_options: &[String],
    protected: &[ProtectedFlag],
    labels: &[String],
    startup_options: &[String],
) -> Result<Vec<String>, DxError> {
    let share = rc::share();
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

/// The workflow argv under an explicit rc policy; required options follow user options.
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
    argv.reserve(1 + verb_options.len() + required_options.len() + canonical.len() + labels.len());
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

pub const EXIT_SUCCESS: i32 = dx_error::EXIT_SUCCESS;
pub const EXIT_OPERATIONAL: i32 = dx_error::EXIT_FAILURE;
pub const EXIT_PRE_EXEC: i32 = dx_error::EXIT_USAGE;
pub const EXIT_BROKEN_PIPE: i32 = 128 + 13;

#[must_use]
pub fn pre_exec_code() -> i32 {
    EXIT_PRE_EXEC
}

#[must_use]
pub fn operational_code() -> i32 {
    EXIT_OPERATIONAL
}

#[must_use]
pub fn broken_pipe_code() -> i32 {
    EXIT_BROKEN_PIPE
}

static INTERRUPT: AtomicI32 = AtomicI32::new(0);

/// Records a stop signal; safe inside a signal handler.
pub fn record_interrupt(signo: i32) {
    INTERRUPT.store(signo, Ordering::SeqCst);
}

/// The stop signal recorded so far, if any.
pub fn interrupted() -> Option<i32> {
    match INTERRUPT.load(Ordering::SeqCst) {
        0 => None,
        signo => Some(signo),
    }
}

/// The exit code for a run stopped by `signo`.
#[must_use]
pub fn interrupted_code(signo: i32) -> i32 {
    128_i32.saturating_add(signo)
}

#[must_use]
pub fn is_broken_pipe_io(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::BrokenPipe
}

#[must_use]
pub fn stdout_io_code(error: &io::Error) -> i32 {
    if is_broken_pipe_io(error) {
        EXIT_BROKEN_PIPE
    } else {
        EXIT_OPERATIONAL
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildStatus {
    pub code: Option<i32>,
    /// The signal that ended the child, when it died by a known signal.
    pub signal: Option<i32>,
}

impl ChildStatus {
    /// A child that exited with `code`.
    #[must_use]
    pub fn exited(code: i32) -> Self {
        Self {
            code: Some(code),
            signal: None,
        }
    }

    /// A child that died by `signal`; `None` or 0 means the signal is unknown.
    #[must_use]
    pub fn signalled(signal: Option<i32>) -> Self {
        Self {
            code: None,
            signal: signal.filter(|signo| *signo != 0),
        }
    }
}

impl From<lifecycle::Exit> for ChildStatus {
    fn from(exit: lifecycle::Exit) -> Self {
        match exit {
            lifecycle::Exit::Code(code) => Self::exited(code),
            lifecycle::Exit::Signal(signo) => Self::signalled(Some(signo)),
        }
    }
}

pub trait Runner {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus>;

    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.run(argv, cwd, env)
    }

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

    /// Runs one child in its own process group and stops that tree once `withdraw` holds; `None` means withdrawn.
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

    /// Runs a long-lived user app that may carry the invocation's `held` handles
    /// (for example the worktree busy lock), so a lock outlives dx while the app
    /// or a descendant keeps the descriptor. `None` means withdrawn. The default
    /// ignores `held`. On Windows the app runs in a kill-on-close job instead.
    fn run_app(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: Option<&dyn Fn() -> bool>,
        held: &[&std::fs::File],
    ) -> io::Result<Option<ChildStatus>> {
        let _: &[&std::fs::File] = held;
        match withdraw {
            Some(withdraw) => self.run_withdrawable(argv, cwd, env, withdraw),
            None => self.run(argv, cwd, env).map(Some),
        }
    }

    /// Names the absolute path one pinned-tool variable points at.
    fn pinned_tool(&self, var: &str) -> PinnedVar {
        let _: &str = var;
        PinnedVar::Unset
    }

    /// Reads the first line `path --version` prints; `None` when it cannot run.
    fn tool_version(&self, path: &Path) -> Option<String> {
        let _: &Path = path;
        None
    }

    /// Reads the free bytes on the disk holding `path`; `None` when it cannot tell.
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        let _: &Path = path;
        None
    }
}

/// Free and total bytes on one disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskSpace {
    pub free: u64,
    pub total: u64,
}

/// Reads the free and total bytes on the disk holding `path` or its nearest existing ancestor.
#[must_use]
pub fn disk_space(path: &Path) -> Option<DiskSpace> {
    let dir = path.ancestors().find(|ancestor| ancestor.is_dir())?;
    dir_disk_space(dir)
}

fn dir_disk_space(dir: &Path) -> Option<DiskSpace> {
    let space = dx_os_sys::fs::space(dir).ok()?;
    (space.total != 0).then_some(DiskSpace {
        free: space.free,
        total: space.total,
    })
}

/// What one pinned-tool variable holds, read once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinnedVar {
    /// Unset or empty: the caller may fall back to its hermetic source.
    Unset,
    /// An absolute path.
    Path(PathBuf),
    /// Set to a non-empty value that is not absolute; never searched on `PATH`.
    NotAbsolute,
}

impl PinnedVar {
    /// Sorts a raw variable value into its state.
    #[must_use]
    pub fn classify(value: Option<std::ffi::OsString>) -> Self {
        match value {
            None => Self::Unset,
            Some(value) if value.is_empty() => Self::Unset,
            Some(value) => {
                let path = PathBuf::from(value);
                if path.is_absolute() {
                    Self::Path(path)
                } else {
                    Self::NotAbsolute
                }
            }
        }
    }

    /// The absolute path, when there is one.
    #[must_use]
    pub fn path(self) -> Option<PathBuf> {
        match self {
            Self::Path(path) => Some(path),
            Self::Unset | Self::NotAbsolute => None,
        }
    }
}

/// Reads one pinned-tool variable exactly once.
#[must_use]
pub fn pinned_env(var: &str) -> PinnedVar {
    PinnedVar::classify(std::env::var_os(var))
}

/// The GitHub token `gh` authenticates with: `GH_TOKEN`, then `GITHUB_TOKEN`, skipping empty values.
#[must_use]
pub fn github_token() -> Option<String> {
    github_token_from(|name| std::env::var(name).ok())
}

fn github_token_from(lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    ["GH_TOKEN", "GITHUB_TOKEN"]
        .into_iter()
        .find_map(|name| lookup(name).filter(|value| !value.is_empty()))
}

/// Bound for one `--version` probe; a tool that cannot answer in this time is treated as absent.
const VERSION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Cleanup bound for a version probe that overran or was stopped.
const VERSION_CLEANUP: lifecycle::CleanupBudget = lifecycle::CleanupBudget {
    graceful: std::time::Duration::from_secs(1),
    forced: std::time::Duration::from_secs(1),
    drain: std::time::Duration::from_secs(1),
};

/// Reads the first line `path --version` prints with an empty environment.
///
/// The probe is bounded by [`VERSION_TIMEOUT`] and ends early when `stop` reports a signal.
/// A timeout, a stop, a failure to start, or a non-zero exit all give `None`.
pub fn version_line(path: &Path, stop: &dyn Fn() -> Option<i32>) -> Option<String> {
    first_line_within(vec![path.as_os_str().to_owned(), "--version".into()], stop)
}

fn first_line_within(
    argv: Vec<std::ffi::OsString>,
    stop: &dyn Fn() -> Option<i32>,
) -> Option<String> {
    let spec = lifecycle::SpawnSpec {
        argv,
        cwd: PathBuf::from("."),
        env: lifecycle::EnvPolicy::Controlled { vars: Vec::new() },
        capture: lifecycle::CapturePolicy {
            max_bytes: 64 * 1024,
        },
        timeout: VERSION_TIMEOUT,
        descendants: lifecycle::Descendants::Owned,
    };
    match lifecycle::run_within_until(&spec, VERSION_CLEANUP, stop).ok()? {
        lifecycle::ChildOutcome::Finished {
            exit: lifecycle::Exit::Code(0),
            stdout,
            ..
        } => String::from_utf8_lossy(&stdout)
            .lines()
            .next()
            .map(|line| line.trim().to_owned()),
        lifecycle::ChildOutcome::Finished { .. }
        | lifecycle::ChildOutcome::TimedOut
        | lifecycle::ChildOutcome::OutputTooLarge { .. } => None,
    }
}

/// Gives the owner full access to `path` and everything under it, never following a symlink.
pub fn make_writable(path: &Path) {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return;
    };
    if metadata.file_type().is_symlink() {
        return;
    }
    let mut permissions = metadata.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        permissions.set_mode(permissions.mode() | 0o700);
    }
    #[cfg(not(unix))]
    {
        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "the directory must be writable to be removed"
        )]
        permissions.set_readonly(false);
    }
    // A directory we cannot chmod is still walked: its children may be ours, and remove_tree reports what stays.
    if std::fs::set_permissions(path, permissions).is_err() && !metadata.is_dir() {
        return;
    }
    if metadata.is_dir() {
        for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
            make_writable(&entry.path());
        }
    }
}

/// Removes a directory tree, including read-only entries, and reports whether it is gone.
#[must_use]
pub fn remove_tree(path: &Path) -> bool {
    if std::fs::remove_dir_all(path).is_err() {
        make_writable(path);
        dx_atomic_fs::discard_dir(path);
    }
    !path.exists()
}

/// Runs one host query with the inherited environment and returns its stdout only when it succeeds.
pub fn probe<I, S>(program: &str, args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let output = Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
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
