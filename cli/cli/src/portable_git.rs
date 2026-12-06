#[cfg(test)]
#[path = "portable_git_tests.rs"]
mod portable_git_tests;
use std::ffi::OsString;
use std::io::Cursor;

use dx_http::Client;
use dx_http::Settings;
use dx_process_core::EnvChange;
use dx_shim::protocol;
use dx_shim::protocol::EnvGet;
use std::env;
use std::env::consts::ARCH;
use std::fs;
use std::path::{Path, PathBuf};

use std::process;
const SIGNATURE: [u8; 6] = [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C];
const MAX_SIGNATURE_CANDIDATES: usize = 16;
const DOWNLOAD_LIMIT: u64 = 1 << 30;
const MARKER: &str = ".dx-complete";

const RELEASES: &str = "https://github.com/git-for-windows/git/releases/download";

/// The pins constant.
pub const PINS: [Pin; 2] = [
    Pin {
        arch: "x86_64",
        asset: "PortableGit-2.56.1.2-64-bit.7z.exe",
        sha256: "61c3b2828a05e801c8b0f70abfd6df3d8af8c25dfd117d96aadb28f6f326f391",
        tag: "v2.56.1.windows.2",
        version: "2.56.1.2",
    },
    Pin {
        arch: "aarch64",
        asset: "PortableGit-2.56.1.2-arm64.7z.exe",
        sha256: "6f417e0941afd7fb2db81ffea2984bb77b8df23e595cb183bc38fb3b6d43e30e",
        tag: "v2.56.1.windows.2",
        version: "2.56.1.2",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The pin type.
pub struct Pin {
    /// The arch field.
    pub arch: &'static str,
    /// The asset field.
    pub asset: &'static str,
    /// The sha256 field.
    pub sha256: &'static str,
    /// The tag field.
    pub tag: &'static str,
    /// The version field.
    pub version: &'static str,
}

impl Pin {
    #[must_use]
    /// Url.
    #[inline]
    pub fn url(&self) -> String {
        format!("{RELEASES}/{}/{}", self.tag, self.asset)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The portable git type.
pub struct PortableGit {
    /// The root field.
    pub root: PathBuf,
}

impl PortableGit {
    #[must_use]
    /// Bash.
    #[inline]
    pub fn bash(&self) -> PathBuf {
        self.root.join("usr").join("bin").join("bash.exe")
    }

    /// Bazel env.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn bazel_env(
        &self,
        path: Option<OsString>,
    ) -> Result<Vec<(&'static str, EnvChange)>, String> {
        let mut dirs = vec![self.root.join("cmd")];
        dirs.extend(env::split_paths(&path.unwrap_or_default()));
        dirs.push(self.root.join("usr").join("bin"));
        let joined = env::join_paths(dirs)
            .map_err(|error| format!("cannot build PATH for PortableGit: {error}"))?;
        Ok(vec![
            ("BAZEL_SH", EnvChange::Set(self.bash().into_os_string())),
            ("PATH", EnvChange::Set(joined)),
        ])
    }

    #[must_use]
    /// Git.
    #[inline]
    pub fn git(&self) -> PathBuf {
        self.root.join("cmd").join("git.exe")
    }
}

#[must_use]
/// Pin for.
#[inline]
pub fn pin_for(arch: &str) -> Option<&'static Pin> {
    PINS.iter().find(|pin| pin.arch == arch)
}

/// Ensure.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn ensure(
    cache_root: &Path,
    pin: &Pin,
    download: &dyn Fn(&Path) -> Result<String, String>,
) -> Result<PortableGit, String> {
    let parent = cache_root.join("portable-git");
    let name = format!("{}-{}", pin.version, pin.arch);
    let git = PortableGit {
        root: parent.join(&name),
    };
    if git.root.join(MARKER).is_file() {
        return Ok(git);
    }
    let staging = parent.join(format!("{name}.partial-{}", process::id()));
    let result = stage(&staging, pin, download).and_then(|content| install(&content, &git.root));
    dx_atomic_fs::discard_dir(&staging);
    result.map(|()| git)
}

fn stage(
    staging: &Path,
    pin: &Pin,
    download: &dyn Fn(&Path) -> Result<String, String>,
) -> Result<PathBuf, String> {
    dx_atomic_fs::discard_dir(staging);
    fs::create_dir_all(staging)
        .map_err(|error| format!("cannot create {}: {error}", staging.display()))?;
    let archive = staging.join(pin.asset);
    let sha256 = download(&archive)?;
    if !sha256.eq_ignore_ascii_case(pin.sha256) {
        return Err(format!(
            "{} has SHA-256 {sha256}, expected {}",
            pin.asset, pin.sha256
        ));
    }
    let content = staging.join("root");
    extract_sfx(&archive, &content)?;
    let probe = PortableGit {
        root: content.clone(),
    };
    for tool in [probe.bash(), probe.git()] {
        if !tool.is_file() {
            return Err(format!(
                "{} does not contain {}",
                pin.asset,
                tool.strip_prefix(&content).unwrap_or(&tool).display()
            ));
        }
    }
    dx_atomic_fs::write_atomic(&content.join(MARKER), pin.sha256.as_bytes())
        .map_err(|error| format!("cannot write {MARKER}: {error}"))?;
    Ok(content)
}

fn install(content: &Path, root: &Path) -> Result<(), String> {
    dx_atomic_fs::discard_dir(root);
    match fs::rename(content, root) {
        Ok(()) => Ok(()),
        Err(_) if root.join(MARKER).is_file() => Ok(()),
        Err(error) => Err(format!(
            "cannot move PortableGit to {}: {error}",
            root.display()
        )),
    }
}

/// Extract sfx.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn extract_sfx(archive: &Path, dest: &Path) -> Result<(), String> {
    let bytes =
        fs::read(archive).map_err(|error| format!("cannot read {}: {error}", archive.display()))?;
    let mut last = format!("{} holds no 7z archive", archive.display());
    let offsets = bytes
        .windows(SIGNATURE.len())
        .enumerate()
        .filter(|entry| {
            let window = &entry.1;
            *window == SIGNATURE
        })
        .map(|(offset, _)| offset)
        .take(MAX_SIGNATURE_CANDIDATES);
    for offset in offsets {
        let Some(tail) = bytes.get(offset..) else {
            continue;
        };
        match sevenz_rust2::decompress(Cursor::new(tail), dest) {
            Ok(()) => return Ok(()),
            Err(error) => {
                last = format!("cannot unpack {}: {error}", archive.display());
                dx_atomic_fs::discard_dir(dest);
            }
        }
    }
    Err(last)
}

/// Provision.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn provision(env_get: EnvGet<'_>) -> Result<PortableGit, String> {
    let arch = ARCH;
    let pin = pin_for(arch).ok_or_else(|| format!("no PortableGit is pinned for {arch}"))?;
    let cache_root = protocol::cache_root(env_get, true)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "cannot find a cache directory; set DX_CACHE_DIR".to_owned())?;
    ensure(&cache_root, pin, &|dest| fetch(pin, dest))
}

fn fetch(pin: &Pin, dest: &Path) -> Result<String, String> {
    let client = Client::new(Settings::default()).map_err(|error| error.to_string())?;
    client
        .download_to(&pin.url(), &[], dest, DOWNLOAD_LIMIT)
        .map_err(|error| error.to_string())
}
