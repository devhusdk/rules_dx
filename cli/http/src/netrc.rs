use core::fmt;
use std::fs;
use std::io;
use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ureq::http::Uri;

use crate::Error;

const GITHUB_HOSTS: [&str; 4] = [
    "api.github.com",
    "codeload.github.com",
    "github.com",
    "raw.githubusercontent.com",
];

pub(crate) struct Netrc {
    path: String,
    entries: Vec<Entry>,
}

impl fmt::Debug for Netrc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

#[derive(Default)]
struct Entry {
    host: String,
    login: Option<String>,
    password: Option<String>,
}

impl Netrc {
    pub(crate) fn from_env(env: &dyn Fn(&str) -> Option<String>) -> Result<Self, Error> {
        let home_variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let named = env("NETRC");
        let in_home = env(home_variable).map(|home| PathBuf::from(home).join(".netrc"));
        let required = named.is_some();
        let Some(path) = named.map(PathBuf::from).or(in_home) else {
            return Ok(Self {
                path: "~/.netrc".to_owned(),
                entries: Vec::new(),
            });
        };
        let shown = path.display().to_string();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if !required && error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(Error::Config(format!("cannot read {shown}: {error}"))),
        };
        Ok(Self {
            path: shown,
            entries: parse(&text),
        })
    }

    pub(crate) fn authorization(&self, url: &str) -> Option<String> {
        let (secure, host) = split(url)?;
        if !secure {
            return None;
        }
        let entry = self.entry(&host)?;
        let password = entry.password.as_deref()?;
        Some(match entry.login.as_deref() {
            Some(login) => format!("Basic {}", STANDARD.encode(format!("{login}:{password}"))),
            None => format!("Bearer {password}"),
        })
    }

    pub(crate) fn hint(&self, url: &str, code: u16) -> Option<String> {
        let (secure, host) = split(url)?;
        let private_github = code == 404 && GITHUB_HOSTS.contains(&host.as_str());
        if !matches!(code, 401 | 403) && !private_github {
            return None;
        }
        let path = &self.path;
        let configured = self
            .entry(&host)
            .is_some_and(|entry| entry.password.is_some());
        Some(match (configured, secure) {
            (true, true) => format!("the credential for {host} in {path} does not grant access"),
            (true, false) => {
                format!("{path} has a credential for {host}, which is sent over HTTPS only")
            }
            (false, _) => {
                let reason = if private_github {
                    "if the repository is private"
                } else {
                    "if it needs credentials"
                };
                format!("{reason}, add `machine {host} login <user> password <token>` to {path}")
            }
        })
    }

    fn entry(&self, host: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.host.eq_ignore_ascii_case(host))
    }
}

fn split(url: &str) -> Option<(bool, String)> {
    let uri: Uri = url.parse().ok()?;
    let secure = uri.scheme_str()?.eq_ignore_ascii_case("https");
    let host = uri.host()?.to_ascii_lowercase();
    Some((secure, host))
}

fn parse(text: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut current: Option<Entry> = None;
    let mut in_macro = false;
    for line in text.lines() {
        if in_macro {
            in_macro = !line.trim().is_empty();
            continue;
        }
        let mut tokens = line.split_whitespace();
        while let Some(token) = tokens.next() {
            match token {
                comment if comment.starts_with('#') => break,
                "machine" => {
                    entries.extend(current.take());
                    current = tokens.next().map(|host| Entry {
                        host: host.to_owned(),
                        ..Entry::default()
                    });
                }
                "default" => entries.extend(current.take()),
                "macdef" => {
                    in_macro = true;
                    break;
                }
                "login" | "password" | "account" => {
                    let value = tokens.next().map(str::to_owned);
                    if let Some(entry) = current.as_mut() {
                        match token {
                            "login" => entry.login = value,
                            "password" => entry.password = value,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }
    entries.extend(current);
    entries
}
