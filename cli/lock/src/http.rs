use std::env;

use dx_http::credential_helper::CredentialHelpers;
use dx_http::{Client, Settings};
use dx_process_core::CREDENTIAL_HELPERS_ENV;

use crate::{Download, Error, Fetch};

const BODY_LIMIT: u64 = 1 << 30u32;

#[derive(Debug)]
pub struct HttpFetch(Result<Client, Error>);

impl HttpFetch {
    #[inline]
    pub fn accepting(&self, url: &str, accept: &str) -> Result<Vec<u8>, Error> {
        self.client()?
            .bytes(url, &[("Accept", accept)], BODY_LIMIT)
            .map_err(|error| self.lock_error(error))
    }

    fn client(&self) -> Result<&Client, Error> {
        self.0.as_ref().map_err(Clone::clone)
    }

    #[must_use]
    #[inline]
    pub fn new() -> Self {
        Self::over(
            Client::for_downloads(Settings::default(), None)
                .and_then(|client| client.with_netrc(|name| env::var(name).ok()))
                .map(|client| {
                    let helpers = env::var(CREDENTIAL_HELPERS_ENV)
                        .ok()
                        .and_then(|text| CredentialHelpers::decode(&text));
                    client.with_credential_helpers(helpers)
                }),
        )
    }

    fn over(client: Result<Client, dx_http::Error>) -> Self {
        Self(client.map_err(|error| Error::new(error.to_string())))
    }

    fn lock_error(&self, error: dx_http::Error) -> Error {
        let hint = match (&self.0, &error) {
            (Ok(client), dx_http::Error::Status { url, code }) => {
                client.credential_hint(url, *code)
            }
            _ => None,
        };
        let hint = hint.map(|hint| format!("; {hint}")).unwrap_or_default();
        match error {
            dx_http::Error::Status { code: 404, .. } => Error::missing(format!("HTTP 404{hint}")),
            dx_http::Error::Status { code, .. } => Error::new(format!("HTTP {code}{hint}")),
            other @ (dx_http::Error::Config(_)
            | dx_http::Error::Blocked(_)
            | dx_http::Error::Transport { .. }
            | dx_http::Error::TooLarge { .. }
            | dx_http::Error::Tried(_)
            | dx_http::Error::Write { .. }) => Error::new(other.to_string()),
        }
    }
}

impl Default for HttpFetch {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl Download for HttpFetch {
    #[inline]
    fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
        self.accepting(url, "*/*")
    }
}

impl Fetch for HttpFetch {
    #[inline]
    fn sha256(&self, url: &str) -> Result<String, Error> {
        self.client()?
            .sha256(url, &[], BODY_LIMIT)
            .map_err(|error| self.lock_error(error))
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    use super::*;
    use core::time::Duration;
    use std::fs;
    use std::path::Path;
    use std::thread;

    fn serve(responses: &[(&'static str, &'static str)]) -> String {
        let queued = responses.to_vec();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        drop(thread::spawn(move || {
            for (status, body) in queued {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut request = Vec::new();
                let mut byte = [0u8; 1];
                while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).expect("read") == 1
                {
                    request.push(byte[0]);
                }
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).expect("head");
                stream.write_all(body.as_bytes()).expect("body");
            }
        }));
        format!("http://127.0.0.1:{port}/archive")
    }

    fn plain_settings() -> Settings {
        Settings {
            https_only: false,
            first_backoff: Duration::from_millis(10),
            ..Settings::default()
        }
    }

    fn with_config(settings: Settings, config: &Path) -> HttpFetch {
        HttpFetch::over(Client::downloads_with(settings, Some(config), |_| None))
    }

    fn plain() -> HttpFetch {
        HttpFetch::over(Client::downloads_with(plain_settings(), None, |_| None))
    }

    #[test]
    fn a_download_returns_the_sha256_of_its_bytes() {
        let url = serve(&[("200 OK", "alpha")]);
        assert_eq!(plain().sha256(&url), Ok(dx_digest::sha256_hex(b"alpha")));
    }

    #[test]
    fn a_download_returns_its_bytes() {
        let url = serve(&[("200 OK", "alpha")]);
        assert_eq!(plain().bytes(&url), Ok(b"alpha".to_vec()));
    }

    #[test]
    fn a_flaky_server_is_retried() {
        let url = serve(&[("503 Service Unavailable", "busy"), ("200 OK", "alpha")]);
        assert_eq!(plain().sha256(&url), Ok(dx_digest::sha256_hex(b"alpha")));
    }

    #[test]
    fn a_missing_archive_names_the_status() {
        let url = serve(&[("404 Not Found", "gone")]);
        assert_eq!(plain().sha256(&url), Err(Error::missing("HTTP 404")));
    }

    #[test]
    fn a_refused_download_says_where_to_put_the_credential() {
        let url = serve(&[("401 Unauthorized", "no")]);
        let fetch = HttpFetch::over(
            Client::downloads_with(plain_settings(), None, |_| None)
                .and_then(|client| client.with_netrc(|_| None)),
        );
        assert_eq!(
            fetch.sha256(&url),
            Err(Error::new(
                "HTTP 401; if it needs credentials, add `machine 127.0.0.1 login <user> password <token>` to ~/.netrc"
            ))
        );
    }

    fn configured(text: &str) -> HttpFetch {
        let dir = dx_test_scratch::tempdir("dx-lock-");
        let path = dir.path().join("downloader.cfg");
        fs::write(&path, text).expect("config");
        with_config(plain_settings(), &path)
    }

    #[test]
    fn a_blocked_upstream_is_fetched_from_its_mirror() {
        let mirror = serve(&[("200 OK", "alpha")]);
        let base = mirror.strip_suffix("/archive").expect("mirror base");
        let fetch = configured(&format!(
            "block upstream.invalid\nrewrite upstream\\.invalid/(.*) {base}/$1\n"
        ));
        assert_eq!(
            fetch.sha256("https://upstream.invalid/archive"),
            Ok(dx_digest::sha256_hex(b"alpha"))
        );
    }

    #[test]
    fn a_config_that_blocks_everything_names_its_message() {
        let fetch = configured("block *\nall_blocked_message Use the corporate mirror.\n");
        let error = fetch
            .sha256("https://upstream.invalid/archive")
            .expect_err("blocked");
        assert!(
            error.to_string().ends_with(" - Use the corporate mirror."),
            "{error}"
        );
    }

    #[test]
    fn an_unreadable_config_fails_each_download() {
        let fetch = with_config(
            Settings::default(),
            Path::new("/nonexistent/downloader.cfg"),
        );
        let error = fetch
            .bytes("https://upstream.invalid/a")
            .expect_err("config");
        assert!(error.to_string().contains("downloader.cfg"), "{error}");
    }

    #[test]
    fn a_plain_http_url_is_refused() {
        let error = HttpFetch::new()
            .sha256(&format!("{}/archive", dx_testing::closed_port_url()))
            .expect_err("refused");
        assert!(
            error.to_string().to_lowercase().contains("https"),
            "{error}"
        );
    }
}
