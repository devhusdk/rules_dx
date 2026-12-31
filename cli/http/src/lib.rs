extern crate alloc;

pub mod credential_helper;
pub mod github;
mod grpc;
mod netrc;
mod proxy;
mod remote_file;
mod rewrites;
mod ring_provider;
mod throttle;

#[cfg(test)]
mod grpc_tests;
#[cfg(test)]
mod lib_tests;

use alloc::sync::Arc;
use core::fmt;
use core::num::NonZeroUsize;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
use std::fs::File;
use std::io::{self, Read as _, Seek as _};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use dx_digest::Sha256Writer;
use dx_process_core::{CA_BUNDLE_ENV, DOWNLOADER_CONFIG_ENV};
use ureq::RequestBuilder;
use ureq::tls::{PemItem, RootCerts, TlsConfig, TlsProvider};
use ureq::typestate::WithBody;

use credential_helper::CredentialHelpers;
use netrc::Netrc;
use proxy::Proxies;
use std::env;
use std::fs;
use std::thread;
use throttle::{Refusal, Throttles};
use ureq::http::StatusCode;
use ureq::tls;

pub use proxy::{ProxyInUse, proxy_in_use};
pub use remote_file::RemoteFile;
pub use rewrites::Rewrites;

pub use ureq::http::HeaderMap;

const CHUNK: usize = 64 * 1024;
const MAX_REDIRECTS: u32 = 10;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Settings {
    pub attempts: u32,
    pub connect_timeout: Duration,
    pub first_backoff: Duration,
    pub follow_redirects: bool,
    pub https_only: bool,
    pub idle_timeout: Duration,
    pub max_backoff: Duration,
    pub user_agent: String,
}

impl Default for Settings {
    #[inline]
    fn default() -> Self {
        Self {
            https_only: true,
            user_agent: "rules_dx".to_owned(),
            connect_timeout: Duration::from_secs(30),
            idle_timeout: Duration::from_secs(60),
            attempts: 3,
            first_backoff: Duration::from_millis(500),
            max_backoff: Duration::from_secs(8),
            follow_redirects: true,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Blocked(String),
    #[error("{0}")]
    Config(String),
    #[error("HTTP {code} from {url}")]
    Status { url: String, code: u16 },
    #[error("every URL failed: {}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    Tried(Vec<Self>),
    #[error("{url}: the body is larger than {limit} bytes")]
    TooLarge { url: String, limit: u64 },
    #[error("{url}: {message}")]
    Transport { url: String, message: String },
    #[error("cannot store {url}: {message}")]
    Write { url: String, message: String },
}

impl Error {
    fn of(mut errors: Vec<Self>, url: &str) -> Self {
        let code = |error: &Self| match *error {
            Self::Status { code, .. } => Some(code),
            _ => None,
        };
        let shared = errors.last().and_then(code);
        let agreed = shared.is_some() && errors.iter().all(|error| code(error) == shared);
        if errors.len() > 1 && !agreed {
            return Self::Tried(errors);
        }
        errors
            .pop()
            .unwrap_or_else(|| Self::Blocked(url.to_owned()))
    }
}

struct Token(String);

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

#[derive(Debug)]
pub struct Client {
    agent: ureq::Agent,
    github_token: LazyLock<Option<Token>, Box<dyn FnOnce() -> Option<Token> + Send>>,
    helpers: Option<CredentialHelpers>,
    netrc: Option<Netrc>,
    proxies: Proxies,
    rewrites: Rewrites,
    roots: RootCerts,
    settings: Settings,
    throttles: Throttles,
}

impl Client {
    #[inline]
    pub fn bytes(&self, url: &str, headers: &[(&str, &str)], limit: u64) -> Result<Vec<u8>, Error> {
        let mut body = Vec::new();
        self.stream(url, headers, limit, &mut body)?;
        Ok(body)
    }

    #[must_use]
    #[inline]
    pub fn bytes_of_all(&self, urls: &[String], limit: u64) -> Vec<Result<Vec<u8>, Error>> {
        let workers = thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
        self.bytes_by(workers, urls, limit)
    }

    fn bytes_by(
        &self,
        workers: NonZeroUsize,
        urls: &[String],
        limit: u64,
    ) -> Vec<Result<Vec<u8>, Error>> {
        let next = AtomicUsize::new(0);
        let mut answers: Vec<_> = thread::scope(|scope| {
            let running: Vec<_> = core::iter::repeat_with(|| {
                scope.spawn(|| {
                    let mut own = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(url) = urls.get(index) else {
                            return own;
                        };
                        own.push((index, self.throttled_bytes(url, limit)));
                    }
                })
            })
            .take(workers.get().min(urls.len()))
            .collect();
            running
                .into_iter()
                .flat_map(|worker| {
                    worker
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                })
                .collect()
        });
        answers.sort_by_key(|&(index, _)| index);
        answers.into_iter().map(|(_, answer)| answer).collect()
    }

    fn call(
        &self,
        method: Method,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<ureq::http::Response<ureq::Body>, Failure> {
        let response = self.request(method, url, headers, Body::Empty)?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let error = Error::Status {
            url: url.to_owned(),
            code: status.as_u16(),
        };
        if matches!(
            status,
            StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
        ) {
            let after = response
                .headers()
                .get("Retry-After")
                .and_then(|value| value.to_str().ok()?.parse().ok())
                .map(Duration::from_secs);
            return Err(Failure::Throttled(error, Refusal { after, status }));
        }
        Err(if retryable(status.as_u16()) {
            Failure::Transient(error)
        } else {
            Failure::Final(error)
        })
    }

    #[inline]
    pub fn download_into(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        file: &mut File,
        limit: u64,
    ) -> Result<String, Error> {
        let mut sink = FileSink {
            file,
            hash: Sha256Writer::new(),
        };
        self.stream(url, headers, limit, &mut sink)?;
        Ok(sink.hash.finish_hex())
    }

    #[inline]
    pub fn download_to(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        dest: &Path,
        limit: u64,
    ) -> Result<String, Error> {
        let store_failed = |error: io::Error| Error::Write {
            url: url.to_owned(),
            message: format!("{}: {error}", dest.display()),
        };
        dx_atomic_fs::remove_stale_staging(dest);
        let mut staged = dx_atomic_fs::StagedFile::create(dest).map_err(store_failed)?;
        let sha = self.download_into(url, headers, staged.file_mut(), limit)?;
        staged.commit().map_err(store_failed)?;
        Ok(sha)
    }

    fn each_url<T>(
        &self,
        url: &str,
        mut attempt: impl FnMut(&str) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut errors = Vec::new();
        for candidate in self.rewrites.amend(url)? {
            match attempt(&candidate) {
                Ok(value) => return Ok(value),
                Err(error) => errors.push(error),
            }
        }
        Err(Error::of(errors, url))
    }

    fn exchange(
        &self,
        method: Method,
        url: &str,
        headers: &[(&str, &str)],
        body: Body<'_>,
        keep: u64,
    ) -> Result<Response, Failure> {
        let response = self.request(method, url, headers, body)?;
        let status = response.status().as_u16();
        let response_headers = response.headers().clone();
        let mut received = Vec::new();
        let _unused = response
            .into_body()
            .into_reader()
            .take(keep)
            .read_to_end(&mut received)
            .map_err(|error| classify(url, &ureq::Error::from(error)))?;
        Ok(Response {
            body: received,
            headers: response_headers,
            status,
        })
    }

    #[inline]
    pub fn head(&self, url: &str, headers: &[(&str, &str)]) -> Result<HeaderMap, Error> {
        self.each_url(url, |url| {
            self.retrying(|| {
                self.call(Method::Head, url, headers)
                    .map(|response| response.headers().clone())
            })
        })
    }

    #[inline]
    pub fn downloads_with(
        settings: Settings,
        config: Option<&Path>,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, Error> {
        let client = Self::with_env(settings, env)?;
        match config {
            Some(path) => Ok(client.with_rewrites(Rewrites::load(path)?)),
            None => Ok(client),
        }
    }

    #[inline]
    pub fn for_downloads(settings: Settings, config: Option<&Path>) -> Result<Self, Error> {
        let from_env = env::var_os(DOWNLOADER_CONFIG_ENV)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        Self::downloads_with(settings, config.or(from_env.as_deref()), |name| {
            env::var(name).ok()
        })
    }

    fn authorization(&self, url: &str, headers: &[(&str, &str)]) -> Option<String> {
        let given = headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("Authorization"));
        if given {
            return None;
        }
        self.github_bearer(url)
            .or_else(|| self.netrc.as_ref()?.authorization(url))
    }

    #[must_use]
    #[inline]
    pub fn credential_hint(&self, url: &str, code: u16) -> Option<String> {
        if let Some(helper) = self.helpers.as_ref().and_then(|all| all.helper(url)) {
            return matches!(code, 401 | 403)
                .then(|| format!("the credential helper {helper} does not grant access"));
        }
        self.netrc.as_ref()?.hint(url, code)
    }

    fn github_bearer(&self, url: &str) -> Option<String> {
        let path = url.strip_prefix(github::DEFAULT_API)?;
        if !path.starts_with('/') {
            return None;
        }
        let token = self.github_token.as_ref()?;
        Some(format!("Bearer {}", token.0))
    }

    #[inline]
    pub fn new(settings: Settings) -> Result<Self, Error> {
        Self::with_env(settings, |name| env::var(name).ok())
    }

    fn receive(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        limit: u64,
        sink: &mut dyn Sink,
    ) -> Result<(), Failure> {
        let store_failed = |error: &io::Error| {
            Failure::Final(Error::Write {
                url: url.to_owned(),
                message: error.to_string(),
            })
        };
        sink.restart().map_err(|error| store_failed(&error))?;
        let response = self.call(Method::Get, url, headers)?;
        let mut reader = response
            .into_body()
            .into_with_config()
            .limit(limit)
            .reader();
        let mut buf = vec![0u8; CHUNK];
        loop {
            let read = match reader.read(&mut buf) {
                Ok(0) => return Ok(()),
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(classify(url, &ureq::Error::from(error))),
            };
            let Some(chunk) = buf.get(..read) else {
                return Err(store_failed(&io::ErrorKind::InvalidData.into()));
            };
            sink.write_all(chunk)
                .map_err(|error| store_failed(&error))?;
        }
    }

    fn request(
        &self,
        method: Method,
        url: &str,
        headers: &[(&str, &str)],
        body: Body<'_>,
    ) -> Result<ureq::http::Response<ureq::Body>, Failure> {
        let Some(helpers) = self.helpers.as_ref() else {
            let authorization = self.authorization(url, headers);
            let mut all = headers.to_vec();
            if let Some(value) = authorization.as_deref() {
                all.push(("Authorization", value));
            }
            return self.dispatch(method, url, &all, body, None);
        };
        if matches!(method, Method::Get | Method::Head) {
            return self.follow(helpers, method, url, headers);
        }
        let supplied = Self::helper_headers(helpers, url)?;
        let authorization = match supplied {
            Some(_) => None,
            None => self.authorization(url, headers),
        };
        let all = merged(headers, supplied.as_deref(), authorization.as_deref());
        self.dispatch(method, url, &all, body, supplied.is_some().then_some(0))
    }

    fn follow(
        &self,
        helpers: &CredentialHelpers,
        method: Method,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<ureq::http::Response<ureq::Body>, Failure> {
        let mut current = url.to_owned();
        let mut own = headers.to_vec();
        let mut hops = 0;
        loop {
            let supplied = Self::helper_headers(helpers, &current)?;
            let authorization = match supplied {
                None if hops == 0 => self.authorization(&current, &own),
                _ => None,
            };
            let all = merged(&own, supplied.as_deref(), authorization.as_deref());
            let response = self.dispatch(method, &current, &all, Body::Empty, Some(0))?;
            let next = redirect_target(&current, &response);
            let Some(next) = next.filter(|_| self.settings.follow_redirects) else {
                return Ok(response);
            };
            if hops == MAX_REDIRECTS {
                return Err(Failure::Final(Error::Transport {
                    url: url.to_owned(),
                    message: "too many redirects".to_owned(),
                }));
            }
            own.retain(|(name, _)| {
                !name.eq_ignore_ascii_case("Authorization") && !name.eq_ignore_ascii_case("Cookie")
            });
            current = next;
            hops += 1;
        }
    }

    fn helper_headers(
        helpers: &CredentialHelpers,
        url: &str,
    ) -> Result<Option<Vec<(String, String)>>, Failure> {
        helpers
            .helper(url)
            .map(|helper| helpers.headers(helper, url))
            .transpose()
            .map_err(|message| Failure::Final(Error::Config(message)))
    }

    fn dispatch(
        &self,
        method: Method,
        url: &str,
        headers: &[(&str, &str)],
        body: Body<'_>,
        max_redirects: Option<u32>,
    ) -> Result<ureq::http::Response<ureq::Body>, Failure> {
        let proxy = self.proxies.for_url(url).map_err(Failure::Final)?;
        let max = max_redirects;
        match method {
            Method::Get => prepare(self.agent.get(url), headers, proxy, max).call(),
            Method::Head => prepare(self.agent.head(url), headers, proxy, max).call(),
            Method::Post => body.send(prepare(self.agent.post(url), headers, proxy, max)),
            Method::Put => body.send(prepare(self.agent.put(url), headers, proxy, max)),
            Method::Patch => body.send(prepare(self.agent.patch(url), headers, proxy, max)),
            Method::Delete => prepare(self.agent.delete(url), headers, proxy, max).call(),
        }
        .map_err(|error| classify(url, &error))
    }

    fn retrying<T>(&self, mut attempt: impl FnMut() -> Result<T, Failure>) -> Result<T, Error> {
        let mut tries = 1;
        let mut backoff = self.settings.first_backoff;
        loop {
            match attempt() {
                Ok(value) => return Ok(value),
                Err(Failure::Final(error)) => return Err(error),
                Err(Failure::Transient(error) | Failure::Throttled(error, _))
                    if tries >= self.settings.attempts =>
                {
                    return Err(error);
                }
                Err(Failure::Transient(_) | Failure::Throttled(..)) => {
                    thread::sleep(backoff);
                    backoff = backoff.saturating_mul(2).min(self.settings.max_backoff);
                    tries += 1;
                }
            }
        }
    }

    #[inline]
    pub fn send(
        &self,
        method: Method,
        url: &str,
        headers: &[(&str, &str)],
        body: Body<'_>,
        keep: u64,
    ) -> Result<Response, Error> {
        if matches!(method, Method::Post | Method::Put | Method::Patch) {
            return self
                .exchange(method, url, headers, body, keep)
                .map_err(Failure::into_error);
        }
        let mut tries = 1;
        let mut backoff = self.settings.first_backoff;
        loop {
            let last = tries >= self.settings.attempts;
            match self.exchange(method, url, headers, Body::Empty, keep) {
                Ok(response) if last || !retryable(response.status) => return Ok(response),
                Err(Failure::Final(error)) => return Err(error),
                Err(Failure::Transient(error) | Failure::Throttled(error, _)) if last => {
                    return Err(error);
                }
                Ok(_) | Err(Failure::Transient(_) | Failure::Throttled(..)) => {}
            }
            thread::sleep(backoff);
            backoff = backoff.saturating_mul(2).min(self.settings.max_backoff);
            tries += 1;
        }
    }

    #[inline]
    pub fn sha256(&self, url: &str, headers: &[(&str, &str)], limit: u64) -> Result<String, Error> {
        let mut sink = Sha256Writer::new();
        self.stream(url, headers, limit, &mut sink)?;
        Ok(sink.finish_hex())
    }

    fn stream(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        limit: u64,
        sink: &mut dyn Sink,
    ) -> Result<(), Error> {
        self.each_url(url, |url| {
            self.retrying(|| self.receive(url, headers, limit, sink))
        })
    }

    fn throttled_bytes(&self, url: &str, limit: u64) -> Result<Vec<u8>, Error> {
        let mut body = Vec::new();
        self.each_url(url, |url| {
            self.retrying(|| {
                self.throttles.pass(url, &self.settings, || {
                    self.receive(url, &[], limit, &mut body)
                })
            })
        })?;
        Ok(body)
    }

    #[inline]
    pub fn text(&self, url: &str, headers: &[(&str, &str)], limit: u64) -> Result<String, Error> {
        String::from_utf8(self.bytes(url, headers, limit)?).map_err(|error| Error::Transport {
            url: url.to_owned(),
            message: format!("the body is not UTF-8 text: {error}"),
        })
    }

    #[inline]
    pub fn with_env(
        settings: Settings,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, Error> {
        let env = |name: &str| set_value(&env, name);
        let proxies = Proxies::from_env(&env);
        let roots = root_certs(&env)?;
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(Arc::new(ring_provider::provider()))
            .root_certs(roots.clone())
            .build();
        let agent = ureq::Agent::config_builder()
            .https_only(settings.https_only)
            .http_status_as_error(false)
            .tls_config(tls)
            .user_agent(settings.user_agent.as_str())
            .timeout_resolve(Some(settings.connect_timeout))
            .timeout_connect(Some(settings.connect_timeout))
            .timeout_per_read(Some(settings.idle_timeout))
            .timeout_per_write(Some(settings.idle_timeout))
            .max_redirects(if settings.follow_redirects {
                MAX_REDIRECTS
            } else {
                0
            })
            .build()
            .into();
        Ok(Self {
            agent,
            github_token: LazyLock::new(Box::new(|| None)),
            helpers: None,
            netrc: None,
            proxies,
            roots,
            settings,
            rewrites: Rewrites::default(),
            throttles: Throttles::default(),
        })
    }

    #[must_use]
    #[inline]
    pub fn with_github_token(
        self,
        token: impl FnOnce() -> Option<String> + Send + 'static,
    ) -> Self {
        Self {
            github_token: LazyLock::new(Box::new(|| {
                token().filter(|value| !value.is_empty()).map(Token)
            })),
            ..self
        }
    }

    #[inline]
    pub fn with_netrc(self, env: impl Fn(&str) -> Option<String>) -> Result<Self, Error> {
        let netrc = Netrc::from_env(&|name| set_value(&env, name))?;
        Ok(Self {
            netrc: Some(netrc),
            ..self
        })
    }

    #[must_use]
    #[inline]
    pub fn with_credential_helpers(self, helpers: Option<CredentialHelpers>) -> Self {
        Self { helpers, ..self }
    }

    #[must_use]
    #[inline]
    pub fn with_rewrites(self, rewrites: Rewrites) -> Self {
        Self { rewrites, ..self }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Method {
    Delete,
    Get,
    Head,
    Patch,
    Post,
    Put,
}

#[derive(Debug)]
pub enum Body<'a> {
    Bytes(&'a [u8]),
    Empty,
    File(Box<File>),
}

impl Body<'_> {
    fn send(
        self,
        request: RequestBuilder<WithBody>,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        match self {
            Body::Empty => request.send_empty(),
            Body::Bytes(bytes) => request.send(bytes),
            Body::File(file) => request.send(*file),
        }
    }
}

#[derive(Debug)]
pub struct Response {
    pub body: Vec<u8>,
    pub headers: HeaderMap,
    pub status: u16,
}

impl Response {
    #[must_use]
    #[inline]
    pub fn header(&self, name: &str) -> Option<&str> {
        let value = self.headers.get(name)?;
        value.to_str().ok()
    }

    #[must_use]
    #[inline]
    pub fn text(&self) -> alloc::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.body)
    }
}

enum Failure {
    Final(Error),
    Throttled(Error, Refusal),
    Transient(Error),
}

impl Failure {
    fn into_error(self) -> Error {
        match self {
            Self::Transient(error) | Self::Throttled(error, _) | Self::Final(error) => error,
        }
    }
}

trait Sink: io::Write {
    fn restart(&mut self) -> io::Result<()>;
}

impl Sink for Vec<u8> {
    fn restart(&mut self) -> io::Result<()> {
        self.clear();
        Ok(())
    }
}

impl Sink for Sha256Writer {
    fn restart(&mut self) -> io::Result<()> {
        *self = Self::new();
        Ok(())
    }
}

struct FileSink<'a> {
    file: &'a mut File,
    hash: Sha256Writer,
}

impl io::Write for FileSink<'_> {
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.file.write(buf)?;
        let Some(chunk) = buf.get(..written) else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        self.hash.write_all(chunk)?;
        Ok(written)
    }
}

impl Sink for FileSink<'_> {
    fn restart(&mut self) -> io::Result<()> {
        self.file.set_len(0)?;
        self.file.rewind()?;
        self.hash = Sha256Writer::new();
        Ok(())
    }
}

const fn retryable(status: u16) -> bool {
    matches!(status, 408 | 429 | 500 | 502 | 503 | 504)
}

fn prepare<B>(
    mut request: RequestBuilder<B>,
    headers: &[(&str, &str)],
    proxy: Option<ureq::Proxy>,
    max_redirects: Option<u32>,
) -> RequestBuilder<B> {
    for &(name, value) in headers {
        request = request.header(name, value);
    }
    let config = request.config().proxy(proxy);
    match max_redirects {
        Some(max) => config.max_redirects(max).build(),
        None => config.build(),
    }
}

fn merged<'a>(
    own: &[(&'a str, &'a str)],
    supplied: Option<&'a [(String, String)]>,
    authorization: Option<&'a str>,
) -> Vec<(&'a str, &'a str)> {
    let mut all = own.to_vec();
    for (name, value) in supplied.into_iter().flatten() {
        if !own
            .iter()
            .any(|(given, _)| given.eq_ignore_ascii_case(name))
        {
            all.push((name, value));
        }
    }
    if let Some(value) = authorization {
        all.push(("Authorization", value));
    }
    all
}

fn redirect_target(from: &str, response: &ureq::http::Response<ureq::Body>) -> Option<String> {
    if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
        return None;
    }
    let location = response.headers().get("Location")?.to_str().ok()?;
    join(from, location)
}

fn join(from: &str, location: &str) -> Option<String> {
    if location.contains("://") {
        return Some(location.to_owned());
    }
    let (scheme, rest) = from.split_once("://")?;
    if location.starts_with("//") {
        return Some(format!("{scheme}:{location}"));
    }
    let path_start = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at_checked(path_start)?;
    if location.starts_with('/') {
        return Some(format!("{scheme}://{authority}{location}"));
    }
    let path = path.split('?').next().unwrap_or_default();
    let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
    Some(format!("{scheme}://{authority}{dir}/{location}"))
}

fn classify(url: &str, error: &ureq::Error) -> Failure {
    if let ureq::Error::BodyExceedsLimit(limit) = *error {
        return Failure::Final(Error::TooLarge {
            url: url.to_owned(),
            limit,
        });
    }
    let transient = matches!(
        error,
        ureq::Error::Timeout(_)
            | ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed
            | ureq::Error::Protocol(_)
    ) || matches!(
        error,
        ureq::Error::Io(io) if !io.get_ref().is_some_and(<dyn std::error::Error + Send + Sync + 'static>::is::<rustls::Error>)
    );
    let error = Error::Transport {
        url: url.to_owned(),
        message: error.to_string(),
    };
    if transient {
        Failure::Transient(error)
    } else {
        Failure::Final(error)
    }
}

fn set_value(env: &dyn Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    env(name).filter(|value| !value.trim().is_empty())
}

#[inline]
pub fn ca_bundle_in_use(env: &dyn Fn(&str) -> Option<String>) -> Result<Option<String>, Error> {
    let env = |name: &str| set_value(env, name);
    match root_certs(&env)? {
        RootCerts::Specific(_) => Ok(env(CA_BUNDLE_ENV)),
        _ => Ok(None),
    }
}

fn root_certs(env: &dyn Fn(&str) -> Option<String>) -> Result<RootCerts, Error> {
    let Some(path) = env(CA_BUNDLE_ENV) else {
        return Ok(RootCerts::PlatformVerifier);
    };
    let unusable =
        |reason: &dyn fmt::Display| Error::Config(format!("{CA_BUNDLE_ENV}={path}: {reason}"));
    let pem = fs::read(&path).map_err(|error| unusable(&error))?;
    let mut certs = Vec::new();
    for item in tls::parse_pem(&pem) {
        if let PemItem::Certificate(cert) = item.map_err(|error| unusable(&error))? {
            certs.push(cert);
        }
    }
    if certs.is_empty() {
        return Err(unusable(&"the file holds no PEM certificate"));
    }
    Ok(RootCerts::from(certs))
}
