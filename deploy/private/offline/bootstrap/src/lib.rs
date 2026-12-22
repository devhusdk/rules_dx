#![deny(clippy::indexing_slicing, clippy::string_slice)]
#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;

use core::ops::Range;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use dx_atomic_fs::path_io::{self, PathIoError};
use dx_deploy_tools::Env;
use dx_host_env::Arch;
use dx_path::host::Os;
use dx_path::state;
use dx_path::state::ADVISORY;
use std::env;
use std::fs;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BootstrapError {
    #[error("advisory data holds something that is not a file or dir: {}", .0.display())]
    AdvisoryEntry(PathBuf),
    #[error("advisory dir must be a .dx/local/advisory/YYYY-MM-DD day: {0}")]
    AdvisoryNotADay(String),
    #[error("advisory dir does not exist: {0}")]
    AdvisoryNotFound(String),
    #[error("bundle has no {0}/ dir: {1}")]
    BundleMissingDir(&'static str, String),
    #[error("bundle dir does not exist: {0}")]
    BundleNotFound(String),
    #[error("checksum mismatch for {0}: got {1} want {2}")]
    ChecksumMismatch(String, String, String),
    #[error("cannot copy {} to {}: {}", .0.display(), .1.display(), .2)]
    Copy(PathBuf, PathBuf, #[source] io::Error),
    #[error("cannot create {}: {}", .0.display(), .1)]
    Create(PathBuf, #[source] io::Error),
    #[error("{0} needs a DIR")]
    FlagNeedsDir(String),
    #[error("installed {} does not match the verified launcher: got {} want {}", .0.display(), .1, .2)]
    InstalledMismatch(PathBuf, String, String),
    #[error(transparent)]
    Io(#[from] PathIoError),
    #[error("manifest names no files: {}", .0.display())]
    ManifestEmpty(PathBuf),
    #[error("manifest names missing file: {} (in {})", .0, .1.display())]
    ManifestMissingFile(String, PathBuf),
    #[error("missing --bundle DIR (vendored offline bundle)")]
    MissingBundle,
    #[error("missing manifest: {}", .0.display())]
    MissingManifest(PathBuf),
    #[error("bundle has no launcher for this host: {0}")]
    NoHostLauncher(&'static str),
    #[error("neither HOME nor USERPROFILE is set; pass --install-dir DIR")]
    NoInstallDir,
    #[error("cannot make {} executable: {}", .0.display(), .1)]
    Permissions(PathBuf, #[source] io::Error),
    #[error("cannot read {}: {}", .0.display(), .1)]
    Read(PathBuf, #[source] io::Error),
    #[error("unknown argument '{0}'")]
    UnknownArgument(String),
    #[error("manifest does not pin this host launcher: {0}")]
    UnpinnedLauncher(&'static str),
    #[error("unsupported host {0}-{1}")]
    UnsupportedHost(String, String),
}

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    pub advisory: Option<String>,
    pub bundle: Option<String>,
    pub install_dir: String,
    pub workspace: String,
}

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
    Bootstrap(Options),
    Help,
}

#[must_use]
#[inline]
pub fn usage() -> String {
    "usage: bootstrap-offline --bundle DIR [--advisory DIR] [--install-dir DIR] [--workspace DIR]"
        .to_owned()
}

#[inline]
pub fn parse_args(args: &[String], env: &Env) -> Result<Command, BootstrapError> {
    let mut options = Options {
        bundle: None,
        advisory: None,
        install_dir: String::new(),
        workspace: env::current_dir()
            .map_or_else(|_| ".".to_owned(), |dir| dir.to_string_lossy().into_owned()),
    };
    let mut install_dir = None;
    let mut index = 0;
    while let Some(flag) = args.get(index).map(String::as_str) {
        if matches!(
            flag,
            "--bundle" | "--advisory" | "--install-dir" | "--workspace"
        ) && args.len() < index.saturating_add(2)
        {
            return Err(BootstrapError::FlagNeedsDir(flag.to_owned()));
        }
        let value = args.get(index.saturating_add(1)).cloned();
        match flag {
            "--bundle" => options.bundle = value,
            "--advisory" => options.advisory = value,
            "--install-dir" => install_dir = value,
            "--workspace" => {
                if let Some(path) = value {
                    options.workspace = path;
                }
            }
            "-h" | "--help" => return Ok(Command::Help),
            _ => return Err(BootstrapError::UnknownArgument(flag.to_owned())),
        }
        index = index.saturating_add(2);
    }
    options.install_dir = install_dir
        .or_else(|| default_install_dir(env.var("HOME"), env.var("USERPROFILE")))
        .ok_or(BootstrapError::NoInstallDir)?;
    Ok(Command::Bootstrap(options))
}

#[must_use]
#[inline]
pub fn default_install_dir(home: Option<&str>, profile: Option<&str>) -> Option<String> {
    let base = home
        .filter(|dir| !dir.is_empty())
        .or_else(|| profile.filter(|dir| !dir.is_empty()))?;
    Some(
        PathBuf::from(base)
            .join(".local")
            .join("bin")
            .to_string_lossy()
            .into_owned(),
    )
}

#[must_use]
#[inline]
pub fn host_launcher(os: &str, arch: &str) -> Option<&'static str> {
    match (Os::parse(os)?, Arch::parse(arch)?) {
        (Os::Linux, Arch::X86_64) => Some("bazelisk-linux-amd64"),
        (Os::Linux, Arch::Arm64) => Some("bazelisk-linux-arm64"),
        (Os::Macos, Arch::X86_64) => Some("bazelisk-darwin-amd64"),
        (Os::Macos, Arch::Arm64) => Some("bazelisk-darwin-arm64"),
        (Os::Windows, Arch::X86_64) => Some("bazelisk-windows-amd64.exe"),
        (Os::Windows, Arch::Arm64) => Some("bazelisk-windows-arm64.exe"),
        _ => None,
    }
}

#[must_use]
#[inline]
pub fn is_plain_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if !value.is_ascii()
        || bytes.len() != 10
        || bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
    {
        return false;
    }
    let digits = |range: Range<usize>| -> Option<u32> {
        let part = value.get(range)?;
        part.bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| part.parse().ok())
            .flatten()
    };
    let (Some(year), Some(month), Some(day)) = (digits(0..4), digits(5..7), digits(8..10)) else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=last).contains(&day)
}

#[inline]
pub fn manifest_entry(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let want = parts.next()?.trim().to_owned();
    let name = parts.next().unwrap_or("").trim().to_owned();
    Some((want, name))
}

#[must_use]
#[inline]
pub fn pinned(manifest: &str, name: &str) -> Option<String> {
    manifest.lines().find_map(|line| {
        let (want, named) = manifest_entry(line)?;
        (named == name).then_some(want)
    })
}

#[inline]
pub fn run(options: &Options, os: &str, arch: &str) -> Result<(), BootstrapError> {
    let Some(raw) = options.bundle.as_deref().filter(|dir| !dir.is_empty()) else {
        return Err(BootstrapError::MissingBundle);
    };
    let bundle = match fs::canonicalize(raw) {
        Ok(path) if path.is_dir() => path,
        _ => return Err(BootstrapError::BundleNotFound(raw.to_owned())),
    };
    let bazelisk = bundle.join("bazelisk");
    if !bazelisk.is_dir() {
        return Err(BootstrapError::BundleMissingDir("bazelisk", raw.to_owned()));
    }
    let advisory = options.advisory.as_deref().map(advisory_day).transpose()?;
    let Some(asset) = host_launcher(os, arch) else {
        return Err(BootstrapError::UnsupportedHost(
            os.to_owned(),
            arch.to_owned(),
        ));
    };
    let launcher = bazelisk.join(asset);
    if !launcher.is_file() {
        return Err(BootstrapError::NoHostLauncher(asset));
    }

    let bazelisk_manifest = verify(&bazelisk)?;
    let Some(want) = pinned(&bazelisk_manifest, asset) else {
        return Err(BootstrapError::UnpinnedLauncher(asset));
    };
    let got = digest(&launcher)?;
    if got != want {
        return Err(BootstrapError::ChecksumMismatch(
            asset.to_owned(),
            got,
            want,
        ));
    }

    let installed = install(&launcher, &options.install_dir, asset, &want)?;
    let copied = advisory
        .map(|(from, day)| {
            let to = state::local_dir(Path::new(&options.workspace))
                .join(ADVISORY)
                .join(&day);
            copy_tree(&from, &to).map(|()| (day, to))
        })
        .transpose()?;
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "bootstrap-offline: installed {} (sha256 {got}, no network)",
        installed.display()
    )
    .unwrap_or_default();
    if let Some((day, to)) = copied {
        writeln!(
            out,
            "bootstrap-offline: copied the {day} advisory data to {}",
            to.display()
        )
        .unwrap_or_default();
    }
    writeln!(
        out,
        "bootstrap-offline: first Bazel module/toolchain fetch still needs network once; \
         steady-state offline after"
    )
    .unwrap_or_default();
    Ok(())
}

fn advisory_day(raw: &str) -> Result<(PathBuf, String), BootstrapError> {
    let dir = match fs::canonicalize(raw) {
        Ok(path) if path.is_dir() => path,
        _ => return Err(BootstrapError::AdvisoryNotFound(raw.to_owned())),
    };
    let day = dir
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| is_plain_date(name))
        .ok_or_else(|| BootstrapError::AdvisoryNotADay(raw.to_owned()))?
        .to_owned();
    Ok((dir, day))
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), BootstrapError> {
    path_io::create_dir_all(to)?;
    for path in path_io::read_dir(from)? {
        let target = to.join(path.file_name().unwrap_or_default());
        let plain = !path.is_symlink();
        if plain && path.is_dir() {
            copy_tree(&path, &target)?;
        } else if plain && path.is_file() {
            copy(&path, &target)?;
        } else {
            return Err(BootstrapError::AdvisoryEntry(path));
        }
    }
    Ok(())
}

fn verify(dir: &Path) -> Result<String, BootstrapError> {
    let path = dir.join("SHA256SUMS");
    if !path.is_file() {
        return Err(BootstrapError::MissingManifest(path));
    }
    let manifest = path_io::read_to_string(&path)?;
    let mut verified = 0usize;
    for line in manifest.lines() {
        let Some((want, name)) = manifest_entry(line) else {
            continue;
        };
        let file = dir.join(&name);
        if name.is_empty() || !file.is_file() {
            let named = if name.is_empty() { "<empty>" } else { &name };
            return Err(BootstrapError::ManifestMissingFile(named.to_owned(), path));
        }
        let got = digest(&file)?;
        if got != want {
            return Err(BootstrapError::ChecksumMismatch(name, got, want));
        }
        verified = verified.saturating_add(1);
    }
    if verified == 0 {
        return Err(BootstrapError::ManifestEmpty(path));
    }
    Ok(manifest)
}

fn installed_name(asset: &str) -> &'static str {
    if Path::new(asset)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        "bazel.exe"
    } else {
        "bazel"
    }
}

fn install(
    source: &Path,
    install_dir: &str,
    asset: &str,
    want: &str,
) -> Result<PathBuf, BootstrapError> {
    let dir = Path::new(install_dir);
    fs::create_dir_all(dir).map_err(|cause| BootstrapError::Create(dir.to_path_buf(), cause))?;
    let target = dir.join(installed_name(asset));
    copy(source, &target)?;
    let got = digest(&target)?;
    if got != want {
        return Err(BootstrapError::InstalledMismatch(
            target,
            got,
            want.to_owned(),
        ));
    }
    dx_os_sys_core::fs::set_executable(&target)
        .map_err(|cause| BootstrapError::Permissions(target.clone(), cause))?;
    Ok(target)
}

fn copy(from: &Path, to: &Path) -> Result<(), BootstrapError> {
    dx_atomic_fs::remove_stale_staging(to);
    dx_atomic_fs::copy_atomic(from, to)
        .map_err(|cause| BootstrapError::Copy(from.to_path_buf(), to.to_path_buf(), cause))
}

fn digest(path: &Path) -> Result<String, BootstrapError> {
    dx_digest::sha256_file_hex(path)
        .map_err(|cause| BootstrapError::Read(path.to_path_buf(), cause))
}
