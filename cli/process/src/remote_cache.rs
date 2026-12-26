#[cfg(test)]
#[path = "remote_cache_tests.rs"]
mod tests;

use core::time::Duration;
use dx_digest::sha256_hex;
use dx_path::host::Os;
use std::fs;
use std::io;
use std::net::{TcpStream, ToSocketAddrs as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::remote_key::{self, KeyAnswer};

pub const KEY_ENV: &str = "DX_REMOTE_CACHE_KEY";
pub const OFF_ENV: &str = "DX_REMOTE_CACHE_OFF";
pub const BUILDBUDDY_KEY_ENV: &str = "BUILDBUDDY_API_KEY";

const REACH_TIMEOUT: Duration = Duration::from_secs(2);
const MEMO_FRESH: Duration = Duration::from_secs(300);
const DOWNLOAD_FLAGS: [&str; 4] = [
    "--remote_download_outputs",
    "--remote_download_toplevel",
    "--remote_download_minimal",
    "--remote_download_all",
];
const COMPRESSION_FLAGS: [&str; 2] = ["--remote_cache_compression", "--noremote_cache_compression"];

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RemoteCache {
    pub header: Option<String>,
    pub needs_config: bool,
    pub url: String,
}

impl RemoteCache {
    #[must_use]
    #[inline]
    pub const fn new(url: String, header: Option<String>, needs_config: bool) -> Self {
        Self {
            header,
            needs_config,
            url,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Credential {
    Env(&'static str),
    File(PathBuf),
    NotNeeded,
    RcFiles,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteStatus {
    Active(Credential),
    HelperFailed(String),
    MissingKey(Option<PathBuf>),
    RejectedKey(Credential),
    TurnedOff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RemoteProblem {
    #[error("dx finds no host in the --remote_cache of the rc files, so it adds no key")]
    NoHost,
    #[error("dx cannot read its settings, so it adds no key for the remote cache")]
    Settings,
}

impl RemoteProblem {
    #[must_use]
    #[inline]
    pub const fn hint(self) -> &'static str {
        match self {
            Self::NoHost => "write it as grpcs://<host>",
            Self::Settings => "fix the `dx` tags in MODULE.bazel",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RemoteState {
    pub cache: RemoteCache,
    pub helper: Option<PathBuf>,
    pub host: String,
    pub key_accepted: bool,
    pub key_envs: Vec<&'static str>,
    pub key_files: Vec<PathBuf>,
    pub port: u16,
    pub status: RemoteStatus,
}

impl RemoteState {
    #[must_use]
    #[inline]
    pub fn resolve(
        cache: RemoteCache,
        env_get: &dyn Fn(&str) -> Option<String>,
        read_file: &dyn Fn(&Path) -> Option<String>,
        rc_has_key: impl FnOnce() -> bool,
    ) -> Option<Self> {
        let (host, port) = endpoint(&cache.url)?;
        let set = |name: &str| env_get(name).filter(|value| !value.trim().is_empty());
        let key_envs = key_envs(&host);
        let key_files = key_files(env_get, &host);
        let status = if crate::is_ci_value(env_get(OFF_ENV).as_deref()) {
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
        } else if rc_has_key() {
            RemoteStatus::Active(Credential::RcFiles)
        } else {
            RemoteStatus::MissingKey(key_files.first().cloned())
        };
        Some(Self {
            cache,
            helper: None,
            host,
            key_accepted: false,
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

    #[must_use]
    #[inline]
    pub fn gap(&self) -> Option<String> {
        let (problem, fix) = match &self.status {
            RemoteStatus::MissingKey(Some(path)) => (
                "no key found".to_owned(),
                format!("set {KEY_ENV} or write the key to {}", path.display()),
            ),
            RemoteStatus::MissingKey(None) => ("no key found".to_owned(), format!("set {KEY_ENV}")),
            RemoteStatus::RejectedKey(Credential::Env(name)) => (
                format!("it rejected the key from {name}"),
                format!("set {name} to a working key"),
            ),
            RemoteStatus::RejectedKey(Credential::File(path)) => (
                format!("it rejected the key from {}", path.display()),
                "write a working key to that file".to_owned(),
            ),
            RemoteStatus::Active(_)
            | RemoteStatus::HelperFailed(_)
            | RemoteStatus::RejectedKey(Credential::NotNeeded | Credential::RcFiles)
            | RemoteStatus::TurnedOff => return None,
        };
        Some(format!(
            "remote cache {} is off: {problem}; {fix}",
            self.cache.url
        ))
    }

    #[inline]
    pub fn check_key(
        &mut self,
        cache_dir: Option<&Path>,
        env_get: &dyn Fn(&str) -> Option<String>,
        read_file: &dyn Fn(&Path) -> Option<String>,
    ) {
        let (Some(header), RemoteStatus::Active(credential)) = (&self.cache.header, &self.status)
        else {
            return;
        };
        let found = match credential {
            Credential::Env(name) => env_get(name),
            Credential::File(path) => {
                read_file(path).map(|text| text.split_whitespace().collect::<String>())
            }
            Credential::NotNeeded | Credential::RcFiles => None,
        };
        let Some(key) = found else {
            return;
        };
        let question = sha256_hex(format!("{}\n{header}\n{key}", self.cache.url).as_bytes());
        let memo = self.memo(cache_dir, "key");
        let answer = memo
            .as_deref()
            .and_then(remembered)
            .and_then(|text| {
                let (asked, answer) = text.trim().split_once(' ')?;
                (asked == question).then(|| KeyAnswer::named(answer))?
            })
            .unwrap_or_else(|| {
                let answer = remote_key::ask(&self.cache.url, header, &key);
                remember(memo.as_deref(), &format!("{question} {}\n", answer.name()));
                answer
            });
        match answer {
            KeyAnswer::Accepted => self.key_accepted = true,
            KeyAnswer::Rejected => self.status = RemoteStatus::RejectedKey(credential.clone()),
            KeyAnswer::Untested => {}
        }
    }

    fn memo(&self, cache_dir: Option<&Path>, kind: &str) -> Option<PathBuf> {
        let dir = cache_dir?.join("dx").join("remote-cache");
        Some(dir.join(format!("{}-{}.{kind}", self.host, self.port)))
    }

    #[must_use]
    #[inline]
    pub fn options(&self, user_sets: &dyn Fn(&str) -> bool) -> Vec<String> {
        let mut options = Vec::new();
        if !COMPRESSION_FLAGS.into_iter().any(user_sets) {
            options.push("--remote_cache_compression".to_owned());
        }
        options.extend([
            "--remote_local_fallback".to_owned(),
            "--incompatible_remote_local_fallback_for_remote_cache".to_owned(),
        ]);
        if !DOWNLOAD_FLAGS.into_iter().any(user_sets) {
            options.push("--remote_download_toplevel".to_owned());
        }
        options.extend(self.helper_flag());
        options
    }

    #[must_use]
    #[inline]
    pub fn helper_flag(&self) -> Option<String> {
        let helper = self.helper.as_ref()?;
        Some(format!(
            "--credential_helper={}={}",
            self.host,
            helper.display()
        ))
    }

    #[inline]
    pub fn ensure_helper(&mut self, cache_dir: Option<&Path>) -> io::Result<()> {
        let (Some(header), RemoteStatus::Active(Credential::Env(_) | Credential::File(_))) =
            (self.cache.header.as_deref(), &self.status)
        else {
            return Ok(());
        };
        let Some(cache_dir) = cache_dir else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no user cache directory",
            ));
        };
        let os = Os::host();
        let extension = if os == Os::Windows { "cmd" } else { "sh" };
        let path = cache_dir
            .join("dx")
            .join("remote-cache")
            .join(format!("{}-{header}.{extension}", self.host));
        let script = helper_script(header, &self.key_envs, &self.key_files, os);
        if fs::read_to_string(&path).ok().as_deref() != Some(script.as_str()) {
            dx_atomic_fs::write_atomic(&path, script.as_bytes())?;
            dx_os_sys::fs::set_executable(&path)?;
        }
        self.helper = Some(path);
        Ok(())
    }

    #[must_use]
    #[inline]
    pub fn reachable(&self, cache_dir: Option<&Path>) -> bool {
        let memo = self.memo(cache_dir, "reachable");
        if let Some(seen) = memo.as_deref().and_then(remembered) {
            return seen.trim() == "yes";
        }
        let open = (self.host.as_str(), self.port)
            .to_socket_addrs()
            .ok()
            .and_then(|mut addrs| addrs.next())
            .is_some_and(|addr| TcpStream::connect_timeout(&addr, REACH_TIMEOUT).is_ok());
        remember(memo.as_deref(), if open { "yes\n" } else { "no\n" });
        open
    }
}

fn remembered(memo: &Path) -> Option<String> {
    let modified = fs::metadata(memo).and_then(|meta| meta.modified()).ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    (age < MEMO_FRESH)
        .then(|| fs::read_to_string(memo).ok())
        .flatten()
}

fn remember(memo: Option<&Path>, answer: &str) {
    if let Some(path) = memo {
        drop(dx_atomic_fs::write_scratch(path, answer.as_bytes()));
    }
}

#[must_use]
#[inline]
pub fn endpoint(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://").unwrap_or(("grpcs", url));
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

#[must_use]
#[inline]
pub fn key_envs(host: &str) -> Vec<&'static str> {
    if buildbuddy(host) {
        vec![KEY_ENV, BUILDBUDDY_KEY_ENV]
    } else {
        vec![KEY_ENV]
    }
}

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

fn helper_script(header: &str, envs: &[&str], files: &[PathBuf], os: Os) -> String {
    if os == Os::Windows {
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
