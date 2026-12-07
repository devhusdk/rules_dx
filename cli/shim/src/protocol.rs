//! Resolves which `dx` release a workspace pins and where it is cached.

use core::fmt::{self, Display, Formatter};
use core::time::Duration;
use std::env;
use std::env::consts::{ARCH, OS};
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_process_core::capture;

pub(crate) const DEFAULT_RELEASE_BASE: &str =
    "https://github.com/devhusdk/rules_dx/releases/download";
pub(crate) const EXIT_FAILURE: i32 = dx_error::EXIT_FAILURE;
pub(crate) const EXIT_USAGE: i32 = dx_error::EXIT_USAGE;
/// The version of this shim.
pub const SHIM_VERSION: &str = "0.0.3";
pub(crate) const SUPPORTED: &str = "linux x86_64/arm64, macos x86_64/arm64, windows x86_64/arm64";
const SYSCTL_TIMEOUT: Duration = Duration::from_secs(10);

/// Looks up an environment variable by name.
pub type EnvGet<'env> = &'env dyn Fn(&str) -> Option<OsString>;

/// Where the release version came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VersionSource {
    Bazel,
    Env,
    ModuleBazel,
}

/// The route a launch takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Route {
    Bazel { own: bool },
    Env(String),
    Module { version: String },
}

/// A launch failure with the process exit code to report.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct LaunchError {
    /// Process exit code to report.
    pub code: i32,
    /// Failure message.
    pub message: String,
}

/// A supported host operating system and architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Platform {
    /// Architecture name.
    pub arch: &'static str,
    /// Operating system name.
    pub os: &'static str,
}

impl LaunchError {
    pub(crate) fn failure<S>(message: S) -> Self
    where
        S: Into<String>,
    {
        Self {
            code: EXIT_FAILURE,
            message: message.into(),
        }
    }

    pub(crate) fn usage<S>(message: S) -> Self
    where
        S: Into<String>,
    {
        Self {
            code: EXIT_USAGE,
            message: message.into(),
        }
    }
}

impl Display for LaunchError {
    #[inline]
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "dx: {}", self.message)
    }
}

impl Display for VersionSource {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match *self {
            Self::Bazel => "bazel",
            Self::Env => "DX_VERSION",
            Self::ModuleBazel => "MODULE.bazel",
        })
    }
}

pub(crate) fn version_is_valid(version: &str) -> bool {
    !version.is_empty() && semver::Version::parse(version).is_ok()
}

fn without_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

fn read_optional(path: &Path) -> Result<Option<String>, LaunchError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(LaunchError::failure(format!(
            "cannot read {}: {error}",
            path.display()
        ))),
    }
}

/// The arguments of each `call` in `body`, up to its first closing parenthesis, without spaces.
fn call_args<'src>(body: &'src str, call: &'src str) -> impl Iterator<Item = String> + 'src {
    body.split(call).skip(1).map(|rest| {
        rest.split(')')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .collect()
    })
}

/// Whether the `module(...)` call names the `rules_dx` repository itself.
fn is_rules_dx_module(body: &str) -> bool {
    body.lines().any(|line| line.starts_with("module("))
        && call_args(body, "module(").any(|args| {
            args.starts_with("name=\"rules_dx\"") || args.contains(",name=\"rules_dx\"")
        })
}

fn overrides_rules_dx(body: &str) -> bool {
    ["local_path_override(", "git_override(", "archive_override("]
        .iter()
        .any(|call| call_args(body, call).any(|args| args.contains("module_name=\"rules_dx\"")))
}

/// Whether `dx` must be built from source for a `MODULE.bazel`.
///
/// `Some(true)` is the `rules_dx` repository itself, `Some(false)` a workspace that overrides
/// the `rules_dx` source with a local path, git or archive override.
#[inline]
#[must_use]
pub fn module_source(text: &str) -> Option<bool> {
    let body = without_bom(text);
    if is_rules_dx_module(body) {
        Some(true)
    } else {
        overrides_rules_dx(body).then_some(false)
    }
}

/// The `rules_dx` version a `MODULE.bazel` depends on, when it is a plain release.
#[inline]
#[must_use]
pub fn module_version(text: &str) -> Option<String> {
    let body = without_bom(text);
    if module_source(body).is_some() {
        return None;
    }
    let mut deps = body.lines().filter_map(|line| {
        let rest = line.strip_prefix("bazel_dep(name = \"rules_dx\", version = \"")?;
        let (version, tail) = rest.split_once('"')?;
        (tail.strip_prefix(')')?.trim().is_empty()).then_some(version)
    });
    let version = deps.next()?;
    let plain = !version.is_empty()
        && !version.starts_with('.')
        && version
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '+' | '-'));
    (deps.next().is_none() && plain).then(|| version.to_owned())
}

fn utf8_env(env_get: EnvGet<'_>, name: &str) -> Result<Option<String>, LaunchError> {
    let Some(value) = env_get(name).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    value
        .into_string()
        .map(Some)
        .map_err(|_raw| LaunchError::usage(format!("{name} must be valid UTF-8")))
}

pub(crate) fn resolve_version(env_get: EnvGet<'_>, cwd: &Path) -> Result<Route, LaunchError> {
    if let Some(value) = utf8_env(env_get, "DX_VERSION")? {
        if !version_is_valid(&value) {
            return Err(LaunchError::usage(format!(
                "DX_VERSION must be a plain semver such as 1.2.3, got '{value}'"
            )));
        }
        return Ok(Route::Env(value));
    }
    let Some(module) = find_module_file(cwd) else {
        return Ok(Route::Bazel { own: false });
    };
    let text = read_optional(&module)?.unwrap_or_default();
    if let Some(own) = module_source(&text) {
        return Ok(Route::Bazel { own });
    }
    Ok(
        module_version(&text).map_or(Route::Bazel { own: false }, |version| Route::Module {
            version,
        }),
    )
}

pub(crate) fn find_module_file(cwd: &Path) -> Option<PathBuf> {
    cwd.ancestors()
        .map(|dir| dir.join("MODULE.bazel"))
        .find(|candidate| candidate.is_file())
}

/// The platform for `os` and `arch` names, when dx ships a binary for it.
#[inline]
#[must_use]
pub fn platform(os: &str, arch: &str) -> Option<Platform> {
    let os_name = match os {
        "linux" => "linux",
        "macos" => "macos",
        "windows" => "windows",
        _ => return None,
    };
    let arch_name = match arch {
        "x86_64" => "x86_64",
        "aarch64" => "arm64",
        _ => return None,
    };
    Some(Platform {
        arch: arch_name,
        os: os_name,
    })
}

pub(crate) fn unsupported_platform(version: &str, os: &str, arch: &str) -> LaunchError {
    LaunchError::failure(format!(
        "no dx {version} binary for {os} {arch}; supported: {SUPPORTED}; use bazel run @rules_dx//:dx -- ..."
    ))
}

/// The architecture to fetch for, preferring arm64 under Rosetta.
#[inline]
#[must_use]
pub fn effective_arch(
    os: &'static str,
    arch: &'static str,
    sysctl: &dyn Fn(&str) -> Option<String>,
) -> &'static str {
    if os != "macos" || arch != "x86_64" {
        return arch;
    }
    let on_apple_silicon = ["hw.optional.arm64", "sysctl.proc_translated"]
        .iter()
        .any(|key| sysctl(key).is_some_and(|value| value.trim() == "1"));
    if on_apple_silicon { "aarch64" } else { arch }
}

fn read_sysctl(key: &str) -> Option<String> {
    let path = env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<_> = env::split_paths(&path).collect();
    dirs.extend(["/usr/sbin".into(), "/sbin".into()]);
    let mut command = Command::new("sysctl");
    let _configured = command
        .args(["-n", key])
        .env("PATH", env::join_paths(dirs).ok()?);
    let output = capture::run_captured(&mut command, SYSCTL_TIMEOUT).ok()?;
    String::from_utf8(output.stdout).ok()
}

/// The host operating system and architecture names.
#[inline]
#[must_use]
pub fn host_platform() -> (&'static str, &'static str) {
    let (os, arch) = (OS, ARCH);
    (os, effective_arch(os, arch, &read_sysctl))
}

/// The release asset name for `platform`.
#[inline]
#[must_use]
pub fn asset_name(platform: Platform) -> String {
    format!("dx-{}-{}", platform.os, platform.arch)
}

/// The cached file name for `platform`.
#[inline]
#[must_use]
pub fn cache_file_name(platform: Platform) -> String {
    let exe = if platform.os == "windows" { ".exe" } else { "" };
    format!("{}{exe}", asset_name(platform))
}

/// The dx cache directory, or `None` when no home directory is known.
///
/// # Errors
///
/// Fails when `DX_CACHE_DIR` or the home variable is not an absolute path.
#[inline]
pub fn cache_root(env_get: EnvGet<'_>, windows: bool) -> Result<Option<PathBuf>, LaunchError> {
    let non_empty = |name: &str| env_get(name).filter(|value| !value.is_empty());
    if let Some(dir) = non_empty("DX_CACHE_DIR") {
        let path = PathBuf::from(dir);
        if !path.has_root() {
            return Err(LaunchError::usage(format!(
                "DX_CACHE_DIR must be an absolute path, got '{}'",
                path.display()
            )));
        }
        return Ok(Some(path));
    }
    if let Some(xdg) = non_empty("XDG_CACHE_HOME").map(PathBuf::from)
        && xdg.has_root()
    {
        return Ok(Some(xdg.join("dx")));
    }
    let name = if windows { "USERPROFILE" } else { "HOME" };
    let Some(home) = non_empty(name).map(PathBuf::from) else {
        return Ok(None);
    };
    if !home.has_root() {
        return Err(LaunchError::usage(format!(
            "{name} must be an absolute path, got '{}'; set DX_CACHE_DIR",
            home.display()
        )));
    }
    Ok(Some(home.join(".cache").join("dx")))
}

/// The directory holding the binaries of `version`.
#[inline]
#[must_use]
pub fn bin_dir(root: &Path, version: &str) -> PathBuf {
    root.join("bin").join(version)
}

/// The cached binary path of `version` for `platform`.
#[inline]
#[must_use]
pub fn bin_path(root: &Path, version: &str, platform: Platform) -> PathBuf {
    bin_dir(root, version).join(cache_file_name(platform))
}

pub(crate) fn release_url(base: &str, version: &str, asset: &str) -> String {
    format!("{}/v{version}/{asset}", base.trim_end_matches('/'))
}

pub(crate) fn release_base(env_get: EnvGet<'_>) -> Result<String, LaunchError> {
    let Some(base) = utf8_env(env_get, "DX_RELEASE_BASE_URL")? else {
        return Ok(DEFAULT_RELEASE_BASE.to_owned());
    };
    if base_is_allowed(&base) {
        Ok(base)
    } else {
        Err(LaunchError::usage(format!(
            "DX_RELEASE_BASE_URL must use https:// with a host and no credentials (http:// only to 127.0.0.1, [::1] or localhost), got '{}'",
            redact(&base)
        )))
    }
}

fn redact(base: &str) -> String {
    match base
        .split_once("://")
        .map(|(scheme, rest)| (scheme, rest.split_once('@')))
    {
        Some((scheme, Some((_, host)))) => format!("{scheme}://<redacted>@{host}"),
        _ => base.to_owned(),
    }
}

pub(crate) fn base_is_allowed(base: &str) -> bool {
    if let Some(rest) = base.strip_prefix("https://") {
        let authority = rest.split('/').next().unwrap_or("");
        return !authority.contains('@') && !authority.starts_with(':') && !authority.is_empty();
    }
    let Some(rest) = base.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let host = authority.strip_prefix('[').map_or_else(
        || authority.split(':').next().unwrap_or(""),
        |v6| v6.split(']').next().unwrap_or(""),
    );
    matches!(host, "127.0.0.1" | "::1" | "localhost")
}

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
