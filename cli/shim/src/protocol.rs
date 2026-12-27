use core::ffi::CStr;
use core::fmt::{self, Display, Formatter};
use std::env::consts::{ARCH, OS};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use dx_archive::Format;
use dx_error::code::ErrorCode;
use dx_families::DX;
use dx_host_env::{Arch, home_for, home_var, host_arch};
use dx_os_sys::host::sysctl_flag;
use dx_output::{
    Excerpt, FailureFacts, FinishedCounts, OutputError, command_finished, failure_event,
};
use dx_path::host::Os;

use crate::module;

pub(crate) const DEFAULT_RELEASE_BASE: &str =
    "https://github.com/devhusdk/rules_dx/releases/download";
pub(crate) const EXIT_FAILURE: i32 = dx_error::EXIT_FAILURE;
pub(crate) const EXIT_USAGE: i32 = dx_error::EXIT_USAGE;
pub const SHIM_VERSION: &str = "0.0.3";
pub(crate) const SUPPORTED: &str = "linux x86_64/arm64, macos x86_64/arm64, windows x86_64/arm64";

pub type EnvGet<'env> = &'env dyn Fn(&str) -> Option<OsString>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VersionSource {
    Bazel,
    Env,
    ModuleBazel,
    Shim,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Route {
    Bazel { own: bool },
    Env(String),
    Module { version: String },
    Shim,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct LaunchError {
    pub code: i32,
    pub message: String,
    pub excerpt: Option<Excerpt>,
    pub kind: ErrorCode,
    pub status: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Platform {
    pub arch: &'static str,
    pub os: Os,
}

impl LaunchError {
    pub(crate) fn failure<S>(message: S) -> Self
    where
        S: Into<String>,
    {
        Self::of(ErrorCode::IoFailed, message)
    }

    pub(crate) fn of<S>(kind: ErrorCode, message: S) -> Self
    where
        S: Into<String>,
    {
        Self {
            code: EXIT_FAILURE,
            excerpt: None,
            kind,
            message: message.into(),
            status: None,
        }
    }

    pub(crate) fn usage<S>(message: S) -> Self
    where
        S: Into<String>,
    {
        Self {
            code: EXIT_USAGE,
            ..Self::of(ErrorCode::InvalidArguments, message)
        }
    }

    pub(crate) fn events(&self) -> Result<[serde_json::Value; 2], OutputError> {
        let next = matches!(
            self.kind,
            ErrorCode::BazelFailed | ErrorCode::BazelSignalled | ErrorCode::LaunchFailed
        )
        .then(|| self.kind.step());
        let facts = FailureFacts {
            cause: self.kind.cause().name(),
            excerpt: self.excerpt.as_ref(),
            location: None,
            next,
            status: self.status,
        };
        let finished = FinishedCounts {
            results_complete: Some(false),
            ..FinishedCounts::default()
        };
        Ok([
            failure_event(self.kind, &self.message, Some("launch"), &facts)?,
            command_finished(self.code, &finished),
        ])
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
            Self::Shim => "dx-shim",
        })
    }
}

pub(crate) fn version_is_valid(version: &str) -> bool {
    !version.is_empty() && semver::Version::parse(version).is_ok()
}

pub(crate) fn utf8_env(env_get: EnvGet<'_>, name: &str) -> Result<Option<String>, LaunchError> {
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
    find_module_file(cwd).map_or(Ok(Route::Shim), |file| module::route(&file))
}

pub(crate) fn find_module_file(cwd: &Path) -> Option<PathBuf> {
    cwd.ancestors()
        .map(|dir| dir.join("MODULE.bazel"))
        .find(|candidate| candidate.is_file())
}

#[inline]
#[must_use]
pub fn platform(os: &str, arch: &str) -> Option<Platform> {
    let os = Os::parse(os)?;
    let arch = Arch::parse(arch)?;
    Some(Platform {
        arch: arch.as_str(),
        os,
    })
}

pub(crate) fn unsupported_platform(version: &str, os: &str, arch: &str) -> LaunchError {
    LaunchError::of(
        ErrorCode::UnsupportedPlatform,
        format!(
            "no dx {version} binary for {os} {arch}; supported: {SUPPORTED}; use bazel run {DX} -- ..."
        ),
    )
}

#[inline]
#[must_use]
pub fn effective_arch(
    os: &'static str,
    arch: &'static str,
    sysctl_flag: &dyn Fn(&CStr) -> bool,
) -> &'static str {
    let Some(host_os) = Os::parse(os) else {
        return arch;
    };
    if arch == "x86_64" && host_arch(host_os, Arch::X86_64, sysctl_flag) == Arch::Arm64 {
        "aarch64"
    } else {
        arch
    }
}

#[inline]
#[must_use]
pub fn host_platform() -> (&'static str, &'static str) {
    let (os, arch) = (OS, ARCH);
    (os, effective_arch(os, arch, &sysctl_flag))
}

#[inline]
#[must_use]
pub fn asset_name(platform: Platform) -> String {
    format!("dx-{}-{}", platform.os.as_str(), platform.arch)
}

#[inline]
#[must_use]
pub fn archive_name(asset: &str) -> String {
    let suffix = if windows_asset(asset) {
        Format::Zip.suffix()
    } else {
        Format::TarGz.suffix()
    };
    format!("{asset}{suffix}")
}

pub(crate) fn archive_format(asset: &str) -> Format {
    if windows_asset(asset) {
        Format::Zip
    } else {
        Format::TarGz
    }
}

pub(crate) fn archive_member(asset: &str) -> &'static str {
    if windows_asset(asset) { "dx.exe" } else { "dx" }
}

fn windows_asset(asset: &str) -> bool {
    asset.starts_with("dx-windows-")
}

#[inline]
#[must_use]
pub fn cache_file_name(platform: Platform) -> String {
    format!("{}{}", asset_name(platform), platform.os.exe_suffix())
}

#[inline]
pub fn cache_root(env_get: EnvGet<'_>, os: Os) -> Result<Option<PathBuf>, LaunchError> {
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
    let name = home_var(os);
    let Some(home) = home_for(env_get, os).map(PathBuf::from) else {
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

#[inline]
#[must_use]
pub fn bin_dir(root: &Path, version: &str) -> PathBuf {
    root.join("bin").join(version)
}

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
