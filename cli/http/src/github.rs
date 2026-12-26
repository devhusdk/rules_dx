use core::time::Duration;
use dx_process_core::capture::{RunError, run_checked};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use crate::{Body, Client, Error, Method, Response, Settings};
use std::env;

const GIT_TIMEOUT: Duration = Duration::from_secs(30);

pub const DEFAULT_API: &str = "https://api.github.com";

const REPLY_LIMIT: u64 = 16 << 20;

#[derive(Debug)]
pub struct GitHub {
    api: String,
    client: OnceLock<Result<Client, Error>>,
    git: PathBuf,
    graphql: String,
    repo: OnceLock<String>,
    root: PathBuf,
    token: Option<String>,
}

impl GitHub {
    fn authorization(&self) -> Result<String, Error> {
        self.token
            .as_deref()
            .map(|token| format!("Bearer {token}"))
            .ok_or_else(|| {
                Error::Config("GitHub needs a token; set GITHUB_TOKEN or GH_TOKEN".to_owned())
            })
    }

    fn client(&self) -> Result<&Client, Error> {
        self.client
            .get_or_init(|| {
                Client::new(Settings {
                    https_only: self.api.starts_with("https://"),
                    user_agent: "dx".to_owned(),
                    ..Settings::default()
                })
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    #[inline]
    pub fn download(&self, url: &str, dest: &Path, limit: u64) -> Result<String, Error> {
        let bearer = self.authorization()?;
        let headers = [
            ("Authorization", bearer.as_str()),
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ];
        self.client()?.download_to(url, &headers, dest, limit)
    }

    #[must_use]
    #[inline]
    pub fn from_env(token: Option<String>, root: &Path, git: &Path) -> Self {
        let env = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
        let mut github = Self::new(
            env("GITHUB_API_URL").as_deref().unwrap_or(DEFAULT_API),
            token,
            root,
            git,
        );
        if let Some(graphql) = env("GITHUB_GRAPHQL_URL") {
            github.graphql = graphql;
        }
        if let Some(name) = env("GITHUB_REPOSITORY") {
            let _unused = github.repo.get_or_init(|| name);
        }
        github
    }

    #[must_use]
    #[inline]
    pub fn graphql_endpoint(&self) -> &str {
        &self.graphql
    }

    #[must_use]
    #[inline]
    pub fn new(api: &str, token: Option<String>, root: &Path, git: &Path) -> Self {
        let api = api.trim_end_matches('/').to_owned();
        Self {
            graphql: graphql_url(&api),
            api,
            token,
            root: root.to_path_buf(),
            git: git.to_path_buf(),
            repo: OnceLock::new(),
            client: OnceLock::new(),
        }
    }

    #[inline]
    pub fn repo(&self) -> Result<&str, Error> {
        if let Some(repo) = self.repo.get() {
            return Ok(repo);
        }
        let output = run_checked(
            Command::new(&self.git)
                .args(["remote", "get-url", "origin"])
                .current_dir(&self.root),
            GIT_TIMEOUT,
        )
        .map_err(|error| match error {
            RunError::Failed { stderr, .. } => Error::Config(format!(
                "cannot read the origin remote: {}; set GITHUB_REPOSITORY to owner/name",
                stderr.trim()
            )),
            other => Error::Config(format!("cannot read the origin remote: {other}")),
        })?;
        let url = output.stdout_text();
        let slug = repo_slug(url.trim()).ok_or_else(|| {
            Error::Config(
                "cannot tell which GitHub repository origin points at; set GITHUB_REPOSITORY to owner/name"
                    .to_owned(),
            )
        })?;
        Ok(self.repo.get_or_init(|| slug))
    }

    #[inline]
    pub fn repo_url(&self, path: &str) -> Result<String, Error> {
        Ok(self.url_of(self.repo()?, path))
    }

    #[inline]
    pub fn send(&self, method: Method, url: &str, json: Option<&str>) -> Result<Response, Error> {
        let bearer = self.authorization()?;
        let headers = [
            ("Authorization", bearer.as_str()),
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
            ("Content-Type", "application/json"),
        ];
        let body = json.map_or(Body::Empty, |text| Body::Bytes(text.as_bytes()));
        self.client()?
            .send(method, url, &headers, body, REPLY_LIMIT)
    }

    #[must_use]
    #[inline]
    pub fn url_of(&self, repo: &str, path: &str) -> String {
        format!("{}/repos/{repo}{path}", self.api)
    }

    #[must_use]
    #[inline]
    pub fn with_repo(self, repo: &str) -> Self {
        let _unused = self.repo.get_or_init(|| repo.to_owned());
        self
    }
}

#[must_use]
#[inline]
pub fn graphql_url(api: &str) -> String {
    match api.strip_suffix("/api/v3") {
        Some(host) => format!("{host}/api/graphql"),
        None => format!("{api}/graphql"),
    }
}

#[must_use]
#[inline]
pub fn repo_slug(remote: &str) -> Option<String> {
    let trimmed = remote.trim().trim_end_matches('/');
    let without_git = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    let mut parts = without_git.rsplit(['/', ':']);
    let name = parts.next().filter(|part| !part.is_empty())?;
    let owner = parts.next().filter(|part| !part.is_empty())?;
    Some(format!("{owner}/{name}"))
}

#[must_use]
#[inline]
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

#[must_use]
#[inline]
pub fn encode_path(text: &str) -> String {
    text.split('/').map(encode).collect::<Vec<_>>().join("/")
}

#[cfg(test)]
#[path = "github_tests.rs"]
mod github_tests;
