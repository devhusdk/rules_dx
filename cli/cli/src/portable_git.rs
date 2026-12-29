#[cfg(test)]
#[path = "portable_git_tests.rs"]
mod portable_git_tests;
use alloc::sync::Arc;
use core::fmt::Display;
use core::time::Duration;
use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::Cursor;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;

use dx_error::stdio;
use dx_http::Client;
use dx_http::Settings;
use dx_path::host::Os;
use dx_path_resolve::lookup;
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
const INSTALL_LOCK: &str = ".lock";
const PARTIAL: &str = ".partial-";
const INTERRUPTED: &str = "interrupted";
const STOP_POLL: Duration = Duration::from_millis(50);

pub const PINS: [Pin; 2] = [
    Pin {
        arch: "x86_64",
        prefix: env!("DX_PORTABLE_GIT_X86_64_PREFIX"),
        sha256: env!("DX_PORTABLE_GIT_X86_64_SHA256"),
        url: env!("DX_PORTABLE_GIT_X86_64_URL"),
        version: env!("DX_PORTABLE_GIT_VERSION"),
    },
    Pin {
        arch: "aarch64",
        prefix: env!("DX_PORTABLE_GIT_ARM64_PREFIX"),
        sha256: env!("DX_PORTABLE_GIT_ARM64_SHA256"),
        url: env!("DX_PORTABLE_GIT_ARM64_URL"),
        version: env!("DX_PORTABLE_GIT_VERSION"),
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pin {
    pub arch: &'static str,
    pub prefix: &'static str,
    pub sha256: &'static str,
    pub url: &'static str,
    pub version: &'static str,
}

impl Pin {
    #[must_use]
    #[inline]
    pub fn asset(&self) -> &'static str {
        self.url.rsplit('/').next().unwrap_or(self.url)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortableGit {
    pub prefix: &'static str,
    pub root: PathBuf,
}

impl PortableGit {
    #[must_use]
    #[inline]
    pub fn bash(&self) -> PathBuf {
        self.root.join("usr").join("bin").join("bash.exe")
    }

    #[inline]
    pub fn bazel_env(
        &self,
        path: Option<OsString>,
    ) -> Result<Vec<(&'static str, OsString)>, String> {
        let joined = lookup::join_around(
            [self.root.join("cmd")],
            &path.unwrap_or_default(),
            [self.root.join("usr").join("bin")],
        )
        .map_err(|error| format!("cannot build PATH for PortableGit: {error}"))?;
        Ok(vec![
            ("BAZEL_SH", self.bash().into_os_string()),
            ("PATH", joined),
        ])
    }

    #[must_use]
    #[inline]
    pub fn git(&self) -> PathBuf {
        self.git_for(env::var_os("MSYSTEM").as_deref())
    }

    fn git_for(&self, msystem: Option<&OsStr>) -> PathBuf {
        if msystem.is_none_or(OsStr::is_empty) {
            self.real_git()
        } else {
            self.git_wrapper()
        }
    }

    fn git_wrapper(&self) -> PathBuf {
        self.root.join("cmd").join("git.exe")
    }

    fn real_git(&self) -> PathBuf {
        self.root.join(self.prefix).join("bin").join("git.exe")
    }
}

#[must_use]
#[inline]
pub fn pin_for(arch: &str) -> Option<&'static Pin> {
    PINS.iter().find(|pin| pin.arch == arch)
}

pub type Download = Arc<dyn Fn(&Path) -> Result<String, String> + Send + Sync>;

#[inline]
pub fn ensure(
    cache_root: &Path,
    pin: &Pin,
    download: Download,
    stop: &dyn Fn() -> bool,
) -> Result<PortableGit, String> {
    let parent = cache_root.join("portable-git");
    let name = format!("{}-{}", pin.version, pin.arch);
    let git = PortableGit {
        prefix: pin.prefix,
        root: parent.join(&name),
    };
    if git.root.join(MARKER).is_file() {
        return Ok(git);
    }
    let lock = lock_installs(&parent, stop)?;
    if git.root.join(MARKER).is_file() {
        return Ok(git);
    }
    remove_abandoned(&parent);
    let staging = parent.join(format!("{name}{PARTIAL}{}", process::id()));
    let (sender, staged) = mpsc::channel();
    let (work_dir, work_pin, destination) = (staging.clone(), *pin, git.root.clone());
    let _detached = thread::spawn(move || {
        let result = stage(&work_dir, &work_pin, &*download)
            .and_then(|content| install(&content, &destination));
        dx_atomic_fs::discard_dir(&work_dir);
        drop(lock);
        drop(sender.send(result));
    });
    let result = loop {
        if stop() {
            break Err(INTERRUPTED.to_owned());
        }
        match staged.recv_timeout(STOP_POLL) {
            Ok(result) => break result,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                break Err("the PortableGit install stopped unexpectedly".to_owned());
            }
        }
    };
    if result.is_err() {
        dx_atomic_fs::discard_dir(&staging);
    }
    result.map(|()| git)
}

fn lock_installs(parent: &Path, stop: &dyn Fn() -> bool) -> Result<File, String> {
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    let path = parent.join(INSTALL_LOCK);
    let failed = |error: &dyn Display| format!("cannot lock {}: {error}", path.display());
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| failed(&error))?;
    let mut waiting = false;
    loop {
        match dx_atomic_fs::lock_exclusive(&file, STOP_POLL) {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(failed(&error)),
        }
        if stop() {
            return Err(INTERRUPTED.to_owned());
        }
        if !waiting {
            waiting = true;
            stdio::eprint_line(format_args!(
                "dx: waiting for another dx to install PortableGit"
            ));
        }
    }
}

fn remove_abandoned(parent: &Path) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().contains(PARTIAL) {
            dx_atomic_fs::discard_dir(entry.path());
        }
    }
}

fn stage(
    staging: &Path,
    pin: &Pin,
    download: &dyn Fn(&Path) -> Result<String, String>,
) -> Result<PathBuf, String> {
    dx_atomic_fs::discard_dir(staging);
    fs::create_dir_all(staging)
        .map_err(|error| format!("cannot create {}: {error}", staging.display()))?;
    let archive = staging.join(pin.asset());
    let sha256 = download(&archive)?;
    if !sha256.eq_ignore_ascii_case(pin.sha256) {
        return Err(format!(
            "{} has SHA-256 {sha256}, expected {}",
            pin.asset(),
            pin.sha256
        ));
    }
    let content = staging.join("root");
    extract_sfx(&archive, &content)?;
    let probe = PortableGit {
        prefix: pin.prefix,
        root: content.clone(),
    };
    for tool in [probe.bash(), probe.git_wrapper(), probe.real_git()] {
        if !tool.is_file() {
            return Err(format!(
                "{} does not contain {}",
                pin.asset(),
                tool.strip_prefix(&content).unwrap_or(&tool).display()
            ));
        }
    }
    dx_atomic_fs::write_dx_file(&content.join(MARKER), pin.sha256.as_bytes())
        .map_err(|error| format!("cannot write {MARKER}: {error}"))?;
    Ok(content)
}

fn install(content: &Path, root: &Path) -> Result<(), String> {
    dx_atomic_fs::discard_dir(root);
    fs::rename(content, root)
        .map_err(|error| format!("cannot move PortableGit to {}: {error}", root.display()))
}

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

#[inline]
pub fn provision(env_get: EnvGet<'_>) -> Result<PortableGit, String> {
    let arch = ARCH;
    let pin = pin_for(arch).ok_or_else(|| format!("no PortableGit is pinned for {arch}"))?;
    let cache_root = protocol::cache_root(env_get, Os::Windows)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "cannot find a cache directory; set DX_CACHE_DIR".to_owned())?;
    ensure(
        &cache_root,
        pin,
        Arc::new(|dest: &Path| fetch(pin, dest)),
        &|| dx_process_core::interrupted().is_some(),
    )
}

fn fetch(pin: &Pin, dest: &Path) -> Result<String, String> {
    stdio::eprint_line(format_args!(
        "dx: downloading PortableGit {} from {}",
        pin.version, pin.url
    ));
    let client = Client::new(Settings::default()).map_err(|error| error.to_string())?;
    client
        .download_to(pin.url, &[], dest, DOWNLOAD_LIMIT)
        .map_err(|error| error.to_string())
}
