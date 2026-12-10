#[cfg(test)]
#[path = "remote_cache_tests.rs"]
mod tests;

use core::time::Duration;
use std::fs;
use std::io;
use std::net::{TcpStream, ToSocketAddrs as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const KEY_ENV: &str = "DX_REMOTE_CACHE_KEY";
pub const SWITCH_ENV: &str = "DX_REMOTE_CACHE";
pub const BUILDBUDDY_KEY_ENV: &str = "BUILDBUDDY_API_KEY";

const REACH_TIMEOUT: Duration = Duration::from_secs(2);
const REACH_FRESH: Duration = Duration::from_secs(300);
const DOWNLOAD_FLAGS: [&str; 4] = [
    "--remote_download_outputs",
    "--remote_download_toplevel",
    "--remote_download_minimal",
    "--remote_download_all",
];
const UPLOAD_FLAGS: [&str; 2] = [
    "--remote_upload_local_results",
    "--noremote_upload_local_results",
];

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RemoteCache {
    pub header: Option<String>,
    pub upload: bool,
    pub url: String,
}

impl RemoteCache {
    #[must_use]
    #[inline]
    pub const fn new(url: String, header: Option<String>, upload: bool) -> Self {
        Self {
            header,
            upload,
            url,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Credential {
    Env(&'static str),
    File(PathBuf),
    NotNeeded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteStatus {
    Active(Credential),
    MissingKey(Option<PathBuf>),
    TurnedOff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RemoteState {
    pub cache: RemoteCache,
    pub helper: Option<PathBuf>,
    pub host: String,
    pub key_envs: Vec<&'static str>,
    pub key_files: Vec<PathBuf>,
    pub port: u16,
    pub status: RemoteStatus,
}

impl RemoteState {
    /// Decides whether this machine can use `cache`, without keeping the key.
    #[must_use]
    #[inline]
    pub fn resolve(
        cache: RemoteCache,
        env_get: &dyn Fn(&str) -> Option<String>,
        read_file: &dyn Fn(&Path) -> Option<String>,
    ) -> Option<Self> {
        let (host, port) = endpoint(&cache.url)?;
        let set = |name: &str| env_get(name).filter(|value| !value.trim().is_empty());
        let key_envs = key_envs(&host);
        let key_files = key_files(env_get, &host);
        let status = if set(SWITCH_ENV).is_some_and(|value| value.trim() == "off") {
            RemoteStatus::TurnedOff
        } else if cache.header.is_none() {
            RemoteStatus::Active(Credential::NotNeeded)
        } else if let Some(name) = key_envs.iter().find(|name| set(name).is_some()) {
            RemoteStatus::Active(Credential::Env(name))
        } else if let Some(path) = key_files
            .iter()
            .find(|path| read_file(path).is_some_and(|key| !key.trim().is_empty()))
        {
            RemoteStatus::Active(Credential::File(path.clone()))
        } else {
            RemoteStatus::MissingKey(key_files.first().cloned())
        };
        Some(Self {
            cache,
            helper: None,
            host,
            key_envs,
            key_files,
            port,
            status,
        })
    }

    #[must_use]
    #[inline]
    pub const fn active(&self) -> bool {
        matches!(self.status, RemoteStatus::Active(_))
    }

    /// One line naming what keeps the cache off and how to turn it on, if anything does.
    #[must_use]
    #[inline]
    pub fn gap(&self) -> Option<String> {
        let RemoteStatus::MissingKey(file) = &self.status else {
            return None;
        };
        let fix = file.as_ref().map_or_else(
            || format!("set {KEY_ENV}"),
            |path| format!("set {KEY_ENV} or write the key to {}", path.display()),
        );
        Some(format!(
            "remote cache {} is off: no key found; {fix}",
            self.cache.url
        ))
    }

    /// The Bazel options that point one command at this cache.
    #[must_use]
    #[inline]
    pub fn options(&self, bazel_command: &str, user_sets: &dyn Fn(&str) -> bool) -> Vec<String> {
        let mut options = vec![
            format!("--remote_cache={}", self.cache.url),
            "--remote_cache_compression".to_owned(),
            "--remote_local_fallback".to_owned(),
            "--incompatible_remote_local_fallback_for_remote_cache".to_owned(),
        ];
        if !DOWNLOAD_FLAGS.into_iter().any(user_sets) {
            options.push("--remote_download_toplevel".to_owned());
        }
        if bazel_command == "coverage" {
            options.push("--experimental_fetch_all_coverage_outputs".to_owned());
        }
        if !self.cache.upload && !UPLOAD_FLAGS.into_iter().any(user_sets) {
            options.push("--noremote_upload_local_results".to_owned());
        }
        if let Some(helper) = self.helper.as_ref() {
            options.push(format!(
                "--credential_helper={}={}",
                self.host,
                helper.display()
            ));
        }
        options
    }

    /// Writes the credential helper Bazel runs to read the key from the environment or a key file.
    #[inline]
    pub fn ensure_helper(&mut self, cache_dir: &Path) -> io::Result<()> {
        let (Some(header), RemoteStatus::Active(_)) = (self.cache.header.as_deref(), &self.status)
        else {
            return Ok(());
        };
        let extension = if cfg!(windows) { "cmd" } else { "sh" };
        let path = cache_dir
            .join("dx")
            .join("remote-cache")
            .join(format!("{}-{header}.{extension}", self.host));
        let script = helper_script(header, &self.key_envs, &self.key_files, cfg!(windows));
        if fs::read_to_string(&path).ok().as_deref() != Some(script.as_str()) {
            dx_atomic_fs::write_atomic(&path, script.as_bytes())?;
            make_executable(&path)?;
        }
        self.helper = Some(path);
        Ok(())
    }

    /// Whether a TCP connection to the cache opens, remembered for five minutes.
    #[must_use]
    #[inline]
    pub fn reachable(&self, cache_dir: Option<&Path>) -> bool {
        let memo = cache_dir.map(|dir| {
            dir.join("dx")
                .join("remote-cache")
                .join(format!("{}-{}.reachable", self.host, self.port))
        });
        let fresh = memo.as_ref().and_then(|path| {
            let age = fs::metadata(path)
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|modified| SystemTime::now().duration_since(modified).ok())?;
            (age < REACH_FRESH)
                .then(|| fs::read_to_string(path).ok())
                .flatten()
        });
        if let Some(seen) = fresh {
            return seen.trim() == "yes";
        }
        let open = (self.host.as_str(), self.port)
            .to_socket_addrs()
            .ok()
            .and_then(|mut addrs| addrs.next())
            .is_some_and(|addr| TcpStream::connect_timeout(&addr, REACH_TIMEOUT).is_ok());
        if let Some(path) = memo {
            drop(dx_atomic_fs::write_scratch(
                &path,
                if open { b"yes\n" } else { b"no\n" },
            ));
        }
        open
    }
}

#[must_use]
#[inline]
pub fn configured(workspace: &Path) -> Option<RemoteCache> {
    let cache = dx_config::load(workspace).ok().flatten()?.cache;
    cache
        .remote
        .map(|url| RemoteCache::new(url, cache.header, cache.upload))
}

/// The host and port a cache URL names.
#[must_use]
#[inline]
pub fn endpoint(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let default_port = match scheme {
        "grpcs" | "https" => 443,
        "grpc" | "http" => 80,
        _ => return None,
    };
    let authority = rest.split('/').next()?;
    if authority.contains('@') {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !authority.ends_with(']') => (host, port.parse().ok()?),
        _ => (authority, default_port),
    };
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    (!bare.is_empty()).then(|| (bare.to_owned(), port))
}

fn buildbuddy(host: &str) -> bool {
    host == "buildbuddy.io" || host.ends_with(".buildbuddy.io")
}

/// The variables that may hold the key for `host`, in the order dx reads them.
#[must_use]
#[inline]
pub fn key_envs(host: &str) -> Vec<&'static str> {
    if buildbuddy(host) {
        vec![KEY_ENV, BUILDBUDDY_KEY_ENV]
    } else {
        vec![KEY_ENV]
    }
}

/// The files that may hold the key for `host`, in the order dx reads them.
#[must_use]
#[inline]
pub fn key_files(env_get: &dyn Fn(&str) -> Option<String>, host: &str) -> Vec<PathBuf> {
    let non_empty = |name: &str| env_get(name).filter(|value| !value.is_empty());
    let Some(config) = non_empty("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.has_root())
        .or_else(|| non_empty("HOME").map(|home| PathBuf::from(home).join(".config")))
        .or_else(|| non_empty("APPDATA").map(PathBuf::from))
    else {
        return Vec::new();
    };
    let mut files = vec![config.join("dx").join("remote-cache").join(host)];
    if buildbuddy(host) {
        files.push(config.join("buildbuddy").join("key"));
    }
    files
}

fn helper_script(header: &str, envs: &[&str], files: &[PathBuf], windows: bool) -> String {
    if windows {
        let reads: String = envs
            .iter()
            .map(|name| format!("if not defined key set \"key=%{name}%\"\r\n"))
            .chain(files.iter().map(|path| {
                let file = path.display();
                format!("if not defined key if exist \"{file}\" set /p key=<\"{file}\"\r\n")
            }))
            .collect();
        return format!(
            "@echo off\r\nsetlocal\r\nset key=\r\n{reads}echo {{\"headers\":{{\"{header}\":[\"%key%\"]}}}}\r\n"
        );
    }
    let reads: String = envs
        .iter()
        .map(|name| format!("[ -n \"$key\" ] || key=\"${{{name}:-}}\"\n"))
        .chain(files.iter().map(|path| {
            let quoted = path.display().to_string().replace('\'', "'\\''");
            format!(
                "[ -n \"$key\" ] || [ ! -r '{quoted}' ] || key=$(tr -d '[:space:]' < '{quoted}')\n"
            )
        }))
        .collect();
    format!(
        "#!/bin/sh\nkey=\n{reads}printf '{{\"headers\":{{\"{header}\":[\"%s\"]}}}}\\n' \"$key\"\n"
    )
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(path: &Path) -> io::Result<()> {
    let _: &Path = path;
    Ok(())
}
