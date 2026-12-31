use crate::layout::nested_root;
use crate::shared;
use dx_path::host::Os;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path;
use std::path::{Path, PathBuf};

pub const DEFAULT_HEAP: &str = "1g";

pub const PINNED_ENV: &str = "DX_NESTED_BAZEL_PINNED";

pub const SHIM_ENV: &str = "DX_NESTED_BAZEL_SHIM";

pub const TMPDIR_ENV: &str = "TEST_TMPDIR";

const OUTPUTS_ENV: &str = "TEST_UNDECLARED_OUTPUTS_DIR";

pub const REMOTE_RC: &str = "remote.bazelrc";

const SYSTEM_RC: &str = "/etc/bazel.bazelrc";

const TRUST_FLAG: &str = "--host_jvm_args=-Djavax.net.ssl.";

const UPLOADS: &str = "common --remote_upload_local_results";

pub const SHARED_ENV: &str = "DX_NESTED_SHARED";

pub const SHARED_LIMIT_ENV: &str = "DX_NESTED_SHARED_LIMIT";

pub const WINDOWS_SYMLINKS_ENV: &str = "DX_WINDOWS_SYMLINKS";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowsSymlinks {
    Off,
    On,
}

impl WindowsSymlinks {
    pub(crate) fn declared(value: Option<&str>) -> Result<Self, String> {
        match value {
            None | Some("on") => Ok(Self::On),
            Some("off") => Ok(Self::Off),
            Some(other) => Err(format!(
                "{WINDOWS_SYMLINKS_ENV} must be on or off, got {other:?}"
            )),
        }
    }

    pub(crate) fn matches_runfiles(self, linked: bool) -> Result<(), String> {
        let actual = if linked { Self::On } else { Self::Off };
        if self == actual {
            return Ok(());
        }
        Err(format!(
            "Bazel runs with {}, but the test declares {}; run Bazel with both {} and --test_env={WINDOWS_SYMLINKS_ENV}={}",
            actual.startup_option(),
            self.startup_option(),
            actual.startup_option(),
            actual.name(),
        ))
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
        }
    }

    #[must_use]
    #[inline]
    pub const fn startup_option(self) -> &'static str {
        match self {
            Self::Off => "--nowindows_enable_symlinks",
            Self::On => "--windows_enable_symlinks",
        }
    }
}

pub(crate) fn trust_options(rc: &Path) -> Result<Vec<String>, String> {
    let text = match fs::read_to_string(rc) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", rc.display())),
    };
    Ok(text
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("startup "))
        .flat_map(|flags| {
            flags
                .split_whitespace()
                .take_while(|flag| !flag.starts_with('#'))
        })
        .filter(|flag| flag.starts_with(TRUST_FLAG))
        .map(str::to_owned)
        .collect())
}

fn disk_bytes(dir: &Path) -> Result<u64, String> {
    let held = dir.ancestors().find(|path| path.is_dir()).unwrap_or(dir);
    dx_os_sys::fs::space(held)
        .map(|space| space.total)
        .map_err(|error| format!("cannot size the disk of {}: {error}", held.display()))
}

pub(crate) fn names_uploads(rc: &Path) -> bool {
    fs::read_to_string(rc).is_ok_and(|text| text.lines().any(|line| line == UPLOADS))
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Config {
    pub bazel: PathBuf,
    pub heap: String,
    pub limit: u64,
    pub outputs: Option<PathBuf>,
    pub remote: Option<PathBuf>,
    pub root: PathBuf,
    pub shared: Option<PathBuf>,
    pub shim: Option<PathBuf>,
    pub trust: Vec<String>,
    pub windows_symlinks: Option<WindowsSymlinks>,
}

impl Config {
    #[inline]
    pub fn from_env() -> Result<Self, String> {
        let mut config = Self::from_parts(&|name| env::var_os(name), &resolve_runfile)?;
        config.trust = trust_options(Path::new(SYSTEM_RC))?;
        if let Some(mode) = config.windows_symlinks {
            let pinned = env::var(PINNED_ENV).map_err(|error| format!("{PINNED_ENV}: {error}"))?;
            let linked = dx_testing::runfile_is_link(&pinned)
                .map_err(|error| format!("{PINNED_ENV} {error}"))?;
            mode.matches_runfiles(linked)?;
        }
        Ok(config)
    }

    #[inline]
    pub fn from_parts(
        lookup: &dyn Fn(&str) -> Option<OsString>,
        resolve: &dyn Fn(&str, &str) -> Result<PathBuf, String>,
    ) -> Result<Self, String> {
        let text = |name: &str| {
            let value = lookup(name)?;
            value.to_str().map(str::to_owned)
        };
        let tmpdir = env_path(lookup, TMPDIR_ENV).ok_or_else(|| {
            format!("{TMPDIR_ENV} is not set; a nested Bazel runs only inside a test")
        })?;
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
        let shared = match env_path(lookup, SHARED_ENV) {
            Some(path) => Some(
                path::absolute(&path)
                    .map_err(|error| format!("{SHARED_ENV} {}: {error}", path.display()))?,
            ),
            _ => None,
        };
        let root = nested_root(Os::host(), &tmpdir, shared.as_deref(), &|dir| {
            fs::create_dir_all(dir).is_ok()
        });
        let limit = match text(SHARED_LIMIT_ENV).filter(|limit| !limit.is_empty()) {
            Some(limit) => limit
                .parse()
                .map_err(|error| format!("{SHARED_LIMIT_ENV}={limit}: {error}"))?,
            None => shared::default_limit(disk_bytes(shared.as_deref().unwrap_or(&root))?),
        };
        let remote = shared
            .as_deref()
            .map(|dir| dir.join(REMOTE_RC))
            .filter(|rc| rc.is_file());
        let windows_symlinks = match Os::host() {
            Os::Windows => Some(WindowsSymlinks::declared(
                text(WINDOWS_SYMLINKS_ENV).as_deref(),
            )?),
            _ => None,
        };
        Ok(Self {
            bazel,
            heap,
            limit,
            outputs: env_path(lookup, OUTPUTS_ENV),
            remote,
            root,
            shared,
            shim,
            trust: Vec::new(),
            windows_symlinks,
        })
    }
}

#[inline]
pub fn resolve_runfile(name: &str, key: &str) -> Result<PathBuf, String> {
    let found = dx_testing::rlocation(key)
        .map_err(|error| format!("{name} {key} is not in the runfiles: {error}"))?;
    path::absolute(&found).map_err(|error| format!("{name} {}: {error}", found.display()))
}

fn env_path(lookup: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    lookup(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[inline]
pub fn pinned_bazel(pinned: PathBuf) -> Result<PathBuf, String> {
    if pinned.is_file() {
        return Ok(pinned);
    }
    Err(format!("{PINNED_ENV} {} is not a file", pinned.display()))
}
