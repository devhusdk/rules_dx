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

pub(crate) const EXIT_FAILURE: i32 = dx_error::EXIT_FAILURE;
pub(crate) const EXIT_USAGE: i32 = dx_error::EXIT_USAGE;
pub const SHIM_VERSION: &str = "0.0.1";
pub(crate) const SUPPORTED: &str = "linux x86_64/arm64, macos arm64, windows x86_64/arm64";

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
            Self::Env => dx_env_vars::VERSION,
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
    if let Some(value) = utf8_env(env_get, dx_env_vars::VERSION)? {
        if !version_is_valid(&value) {
            return Err(LaunchError::usage(format!(
                "DX_VERSION must be a plain semver such as 1.2.3, got '{value}'"
            )));
        }
        return Ok(Route::Env(value));
    }
    find_module_file(cwd).map_or(Ok(Route::Shim), |file| {
        let base =
            env_get(dx_env_vars::RELEASE_BASE_URL).and_then(|value| value.into_string().ok());
        module::route(&file, base.as_deref())
    })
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
    if intel_mac(os, arch) {
        return None;
    }
    Some(Platform {
        arch: arch.as_str(),
        os,
    })
}

fn intel_mac(os: Os, arch: Arch) -> bool {
    os == Os::Macos && arch == Arch::X86_64
}

pub(crate) fn unsupported_platform(version: &str, os: &str, arch: &str) -> LaunchError {
    let intel = Os::parse(os)
        .zip(Arch::parse(arch))
        .is_some_and(|(parsed_os, parsed_arch)| intel_mac(parsed_os, parsed_arch));
    let next = if intel {
        "rules_dx does not support Intel Macs".to_owned()
    } else {
        format!("use bazel run {DX} -- ...")
    };
    LaunchError::of(
        ErrorCode::UnsupportedPlatform,
        format!("no dx {version} binary for {os} {arch}; supported: {SUPPORTED}; {next}"),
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
    if let Some(dir) = non_empty(dx_env_vars::CACHE_DIR) {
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

pub(crate) fn release_base(env_get: EnvGet<'_>) -> Result<String, LaunchError> {
    let value = utf8_env(env_get, dx_env_vars::RELEASE_BASE_URL)?;
    dx_module_bazel::binary_release_base(value.as_deref()).map_err(LaunchError::usage)
}

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
