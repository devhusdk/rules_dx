#[cfg(test)]
#[path = "remote_cache_tests.rs"]
mod tests;

use core::time::Duration;
use dx_atomic_fs::path_io::PathIoError;
use dx_env_vars::REMOTE_CACHE_KEY;
use dx_path::host::Os;
use std::fs;
use std::io;
use std::net::{TcpStream, ToSocketAddrs as _};
use std::path::{Path, PathBuf};

use crate::remote_key::{self, KeyAnswer};

const REACH_TIMEOUT: Duration = Duration::from_secs(2);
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
    UnreadableKey { path: PathBuf, reason: String },
}

pub type ReadKey<'read> = dyn Fn(&Path) -> Result<Option<String>, PathIoError> + 'read;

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
    pub nested_helper: Option<PathBuf>,
    pub port: u16,
    pub status: RemoteStatus,
}

impl RemoteState {
    #[must_use]
    #[inline]
    pub fn resolve(
        cache: RemoteCache,
        env_get: &dyn Fn(&str) -> Option<String>,
        read_key: &ReadKey<'_>,
        rc_has_key: impl FnOnce() -> bool,
    ) -> Option<Self> {
        let (host, port) = endpoint(&cache.url)?;
        let set = |name: &str| env_get(name).filter(|value| !value.trim().is_empty());
        let key_envs = key_envs(&host);
        let key_files = key_files(env_get, &host);
        let mut unreadable = None;
        let mut holds_key = |path: &&PathBuf| match read_key(path) {
            Ok(text) => text.is_some_and(|key| !key.trim().is_empty()),
            Err(error) => {
                let _first: &RemoteStatus =
                    unreadable.get_or_insert_with(|| RemoteStatus::UnreadableKey {
                        path: (*path).clone(),
                        reason: format!("cannot read {}: {}", path.display(), error.io_error()),
                    });
                false
            }
        };
        let status = if crate::is_ci_value(env_get(dx_env_vars::REMOTE_CACHE_OFF).as_deref()) {
            RemoteStatus::TurnedOff
        } else if cache.header.is_none() {
            RemoteStatus::Active(Credential::NotNeeded)
        } else if let Some(name) = key_envs.iter().find(|name| set(name).is_some()) {
            RemoteStatus::Active(Credential::Env(name))
        } else if let Some(path) = key_files.iter().find(&mut holds_key) {
            RemoteStatus::Active(Credential::File(path.clone()))
        } else if rc_has_key() {
            RemoteStatus::Active(Credential::RcFiles)
        } else {
            unreadable.unwrap_or_else(|| RemoteStatus::MissingKey(key_files.first().cloned()))
        };
        Some(Self {
            cache,
            helper: None,
            host,
            key_accepted: false,
            key_envs,
            key_files,
            nested_helper: None,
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
                format!(
                    "set {REMOTE_CACHE_KEY} or write the key to {}",
                    path.display()
                ),
            ),
            RemoteStatus::MissingKey(None) => {
                ("no key found".to_owned(), format!("set {REMOTE_CACHE_KEY}"))
            }
            RemoteStatus::UnreadableKey { reason, .. } => (
                reason.clone(),
                format!("make that file readable or set {REMOTE_CACHE_KEY}"),
            ),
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
        match remote_key::ask(&self.cache.url, header, &key) {
            KeyAnswer::Accepted => self.key_accepted = true,
            KeyAnswer::Rejected => self.status = RemoteStatus::RejectedKey(credential.clone()),
            KeyAnswer::Untested => {}
        }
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
        self.flag_of(self.helper.as_deref())
    }

    pub(crate) fn nested_helper_flag(&self) -> Option<String> {
        self.flag_of(self.nested_helper.as_deref())
    }

    fn flag_of(&self, helper: Option<&Path>) -> Option<String> {
        Some(format!(
            "--credential_helper={}={}",
            self.host,
            helper?.display()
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
            dx_atomic_fs::write_dx_file(&path, script.as_bytes())?;
            dx_os_sys::fs::set_executable(&path)?;
        }
        self.helper = Some(path);
        Ok(())
    }

    #[must_use]
    #[inline]
    pub fn reachable(&self) -> bool {
        (self.host.as_str(), self.port)
            .to_socket_addrs()
            .ok()
            .and_then(|mut addrs| addrs.next())
            .is_some_and(|addr| TcpStream::connect_timeout(&addr, REACH_TIMEOUT).is_ok())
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
        vec![REMOTE_CACHE_KEY, dx_env_vars::BUILDBUDDY_API_KEY]
    } else {
        vec![REMOTE_CACHE_KEY]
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

const POSIX_READ_KEY: &str = r#"set -f
IFS=$(printf ' \t\n\v\f\r')
read_key() {
    while read -r line || [ -n "$line" ]; do
        for part in $line; do key=$key$part; done
    done < "$1"
}
"#;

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
            format!("[ -n \"$key\" ] || [ ! -r '{quoted}' ] || read_key '{quoted}'\n")
        }))
        .collect();
    format!(
        "#!/bin/sh\n{POSIX_READ_KEY}key=\n{reads}printf '{{\"headers\":{{\"{header}\":[\"%s\"]}}}}\\n' \"$key\"\n"
    )
}
