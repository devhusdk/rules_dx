use std::io::{BufRead as _, BufReader, Read as _, Seek as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Condvar, Mutex};

use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

use super::*;

const CA: &str = include_str!("../testdata/ca.pem");
const SERVER_CA: &str = include_str!("../testdata/server_ca.pem");
const SERVER_CERT: &[u8] = include_bytes!("../testdata/server.der");
const SERVER_KEY: &[u8] = include_bytes!("../testdata/server_key.der");

#[derive(Clone)]
enum Reply {
    Cut(usize, &'static [u8]),
    Full(u16, &'static [u8]),
    Limited(u16, &'static str),
    Part(&'static str, &'static [u8]),
    Redirect(&'static str),
    Stall(usize, &'static [u8]),
}

#[derive(Clone, Debug, Default)]
struct Seen {
    body: Vec<u8>,
    headers: Vec<(String, String)>,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|pair| pair.0 == name)
            .map(|pair| pair.1.as_str())
    }
}

#[derive(Default)]
struct Requests {
    added: Condvar,
    lines: Mutex<Vec<String>>,
}

impl Requests {
    fn once(&self, ready: impl Fn(&[String]) -> bool) -> Vec<String> {
        self.added
            .wait_timeout_while(
                self.lines.lock().expect("log"),
                dx_test_wait::time_left(),
                |lines| !ready(lines),
            )
            .expect("log")
            .0
            .clone()
    }
}

struct Server {
    full: Arc<Mutex<Vec<Seen>>>,
    seen: Arc<Requests>,
    url: String,
}

impl Server {
    fn requests(&self) -> Vec<String> {
        self.seen.lines.lock().expect("log").clone()
    }

    fn requests_once(&self, count: usize) -> Vec<String> {
        self.seen.once(|lines| lines.len() >= count)
    }

    fn seen(&self) -> Vec<Seen> {
        self.full.lock().expect("log").clone()
    }

    fn replying(reply: impl Fn(usize, &str, &Requests) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let seen = Arc::new(Requests::default());
        let log = Arc::clone(&seen);
        let full = Arc::new(Mutex::new(Vec::new()));
        let full_log = Arc::clone(&full);
        let reply = Arc::new(reply);
        let _unused = thread::spawn(move || {
            for (index, stream) in listener.incoming().enumerate() {
                let Ok(stream) = stream else { return };
                let reply = Arc::clone(&reply);
                let log = Arc::clone(&log);
                let full_log = Arc::clone(&full_log);
                let _unused = thread::spawn(move || {
                    answer(stream, |line| reply(index, line, &log), &log, &full_log);
                });
            }
        });
        Self { full, seen, url }
    }

    fn start(replies: &[Reply]) -> Self {
        let replies = replies.to_vec();
        Self::replying(move |index, _, _| {
            replies
                .get(index)
                .or_else(|| replies.last())
                .cloned()
                .expect("a reply")
        })
    }
}

fn answer(
    stream: TcpStream,
    reply: impl FnOnce(&str) -> Reply,
    log: &Requests,
    full: &Mutex<Vec<Seen>>,
) {
    let mut reader = BufReader::new(stream.try_clone().expect("clone"));
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    log.lines
        .lock()
        .expect("log")
        .push(first.trim_end().to_owned());
    log.added.notify_all();
    let mut seen = Seen::default();
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) if line == "\r\n" => break,
            Ok(_) => {
                if let Some((name, value)) = line.trim_end().split_once(':') {
                    seen.headers
                        .push((name.to_ascii_lowercase(), value.trim().to_owned()));
                }
            }
        }
    }
    let content_length = seen
        .header("content-length")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    drop(
        (&mut reader)
            .take(content_length)
            .read_to_end(&mut seen.body),
    );
    full.lock().expect("log").push(seen);
    let mut out = stream;
    let reply = reply(first.trim_end());
    let (code, length, body, extra) = match reply {
        Reply::Full(code, body) => (code, body.len(), body, String::new()),
        Reply::Cut(length, body) | Reply::Stall(length, body) => (200, length, body, String::new()),
        Reply::Limited(code, after) => (code, 0, &b""[..], format!("{after}\r\n")),
        Reply::Part(range, body) => (206, body.len(), body, format!("Content-Range: {range}\r\n")),
        Reply::Redirect(to) => (302, 0, &b""[..], format!("Location: {to}\r\n")),
    };
    let head = format!(
        "HTTP/1.1 {code} X\r\nContent-Length: {length}\r\n{extra}Connection: close\r\n\r\n"
    );
    drop(out.write_all(head.as_bytes()));
    drop(out.write_all(body));
    drop(out.flush());
    if matches!(reply, Reply::Stall(..)) {
        drop(out.set_read_timeout(Some(dx_test_wait::time_left())));
        drop(io::copy(&mut reader, &mut io::sink()));
    }
}

fn no_env(_: &str) -> Option<String> {
    None
}

fn quick() -> Settings {
    Settings {
        https_only: false,
        idle_timeout: dx_test_wait::time_left(),
        attempts: 3,
        first_backoff: Duration::from_millis(10),
        max_backoff: Duration::from_millis(20),
        ..Settings::default()
    }
}

fn client(settings: Settings) -> Client {
    Client::with_env(settings, no_env).expect("client")
}

#[test]
fn a_body_downloads_in_full() {
    let server = Server::start(&[Reply::Full(200, b"alpha")]);
    let url = format!("{}/a", server.url);
    assert_eq!(
        client(quick()).bytes(&url, &[], 1024),
        Ok(b"alpha".to_vec())
    );
    assert_eq!(
        client(quick()).text(&url, &[], 1024),
        Ok("alpha".to_owned())
    );
    assert_eq!(
        client(quick()).sha256(&url, &[], 1024),
        Ok(dx_digest::sha256_hex(b"alpha"))
    );
}

fn urls(server: &Server, paths: &[&str]) -> Vec<String> {
    paths
        .iter()
        .map(|path| format!("{}/{path}", server.url))
        .collect()
}

const TWO: NonZeroUsize = NonZeroUsize::MIN.saturating_add(1);
const WORKERS: NonZeroUsize = TWO.saturating_mul(TWO);

#[test]
fn many_urls_answer_in_order_and_each_failure_stays_with_its_own_url() {
    let asked = |lines: &[String], path: &str| lines.iter().any(|line| line.contains(path));
    let server = Server::replying(move |_, line, log| {
        let (reply, awaited) = match line {
            "GET /first HTTP/1.1" => (Reply::Full(200, b"first"), "/slow"),
            "GET /slow HTTP/1.1" => (Reply::Full(200, b"slow"), "/last"),
            "GET /last HTTP/1.1" => (Reply::Full(200, b"last"), "/last"),
            _ => (Reply::Full(404, b""), "/gone"),
        };
        drop(log.once(|lines| asked(lines, awaited)));
        reply
    });
    let urls = urls(&server, &["first", "slow", "gone", "last"]);
    assert_eq!(
        client(quick()).bytes_by(TWO, &urls, 1024),
        [
            Ok(b"first".to_vec()),
            Ok(b"slow".to_vec()),
            Err(Error::Status {
                url: urls[2].clone(),
                code: 404,
            }),
            Ok(b"last".to_vec()),
        ]
    );
    assert_eq!(client(quick()).bytes_of_all(&[], 1024), []);
}

#[test]
fn a_server_with_a_rate_limit_loses_no_url() {
    let settings = quick();
    let refusals = usize::try_from(settings.attempts).expect("small") + 1;
    let server = Server::replying(move |_, line, log| {
        let lines = log.lines.lock().expect("log");
        if lines.iter().filter(|seen| *seen == line).count() <= refusals {
            Reply::Limited(429, "X-Limit: 1")
        } else {
            Reply::Full(200, b"alpha")
        }
    });
    let urls = urls(&server, &["a", "b", "c", "d", "e"]);
    let answers = client(settings).bytes_by(TWO, &urls, 1024);
    assert_eq!(answers, vec![Ok(b"alpha".to_vec()); urls.len()]);
}

#[test]
fn a_refusal_of_parallel_requests_is_not_a_failed_try() {
    for code in [429, 503] {
        let server = Server::replying(move |index, _, log| {
            if index < TWO.get() {
                drop(log.once(|lines| lines.len() >= TWO.get()));
                Reply::Full(code, b"")
            } else {
                Reply::Full(200, b"alpha")
            }
        });
        let urls = urls(&server, &["a", "b", "c"]);
        assert_eq!(
            client(once()).bytes_by(TWO, &urls, 1024),
            vec![Ok(b"alpha".to_vec()); urls.len()],
            "{code}"
        );
    }
}

fn many_urls(server: &Server) -> Vec<String> {
    (0..64)
        .map(|path| format!("{}/{path}", server.url))
        .collect()
}

#[test]
fn a_host_that_refused_once_gets_one_request_at_a_time() {
    let running = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let peak = Arc::clone(&most);
    let server = Server::replying(move |index, _, log| {
        if index < WORKERS.get() {
            drop(log.once(|lines| lines.len() >= WORKERS.get()));
            return Reply::Full(429, b"");
        }
        let now = running.fetch_add(1, Ordering::SeqCst) + 1;
        let _most = most.fetch_max(now, Ordering::SeqCst);
        thread::yield_now();
        let _running = running.fetch_sub(1, Ordering::SeqCst);
        Reply::Full(200, b"alpha")
    });
    let urls = many_urls(&server);
    let answers = client(quick()).bytes_by(WORKERS, &urls, 1024);
    assert_eq!(answers, vec![Ok(b"alpha".to_vec()); urls.len()]);
    assert_eq!(peak.load(Ordering::SeqCst), 1);
}

#[test]
fn a_url_uses_its_tries_before_the_next_url_gets_a_turn() {
    let server = Server::replying(|index, _, log| {
        if index < WORKERS.get() {
            drop(log.once(|lines| lines.len() >= WORKERS.get()));
            Reply::Full(503, b"")
        } else if index.is_multiple_of(2) {
            Reply::Full(503, b"")
        } else {
            Reply::Full(200, b"alpha")
        }
    });
    let settings = Settings {
        attempts: 2,
        ..quick()
    };
    let urls = many_urls(&server);
    let answers = client(settings).bytes_by(WORKERS, &urls, 1024);
    assert_eq!(answers, vec![Ok(b"alpha".to_vec()); urls.len()]);
}

#[test]
fn one_broken_url_does_not_cost_the_other_urls_of_its_host() {
    let server = Server::replying(|_, line, _| {
        if line == "GET /broken HTTP/1.1" {
            Reply::Full(503, b"")
        } else {
            Reply::Full(200, b"alpha")
        }
    });
    let urls = urls(&server, &["a", "broken", "b"]);
    assert_eq!(
        client(quick()).bytes_by(NonZeroUsize::MIN, &urls, 1024),
        [
            Ok(b"alpha".to_vec()),
            Err(Error::Status {
                url: urls[1].clone(),
                code: 503,
            }),
            Ok(b"alpha".to_vec()),
        ]
    );
}

#[test]
fn a_host_that_asks_for_too_long_a_pause_is_not_asked_again_by_a_later_batch() {
    for code in [429, 503] {
        let limited = Server::start(&[
            Reply::Limited(code, "Retry-After: 18446744073709551615"),
            Reply::Full(200, b"late"),
        ]);
        let open = Server::start(&[Reply::Full(200, b"alpha")]);
        let mut all = urls(&limited, &["a", "b"]);
        all.extend(urls(&open, &["c"]));
        let refused = |url: &String| {
            Err(Error::Status {
                url: url.clone(),
                code,
            })
        };
        let client = client(quick());
        for _batch in 0..2 {
            assert_eq!(
                client.bytes_by(NonZeroUsize::MIN, &all, 1024),
                [refused(&all[0]), refused(&all[1]), Ok(b"alpha".to_vec())]
            );
        }
        assert_eq!(limited.requests(), ["GET /a HTTP/1.1"]);
    }
}

#[test]
fn a_busy_server_is_retried_until_it_answers() {
    let server = Server::start(&[
        Reply::Full(503, b""),
        Reply::Full(429, b""),
        Reply::Full(200, b"alpha"),
    ]);
    let url = format!("{}/a", server.url);
    assert_eq!(
        client(quick()).bytes(&url, &[], 1024),
        Ok(b"alpha".to_vec())
    );
    assert_eq!(server.requests().len(), 3);
}

#[test]
fn retries_stop_after_the_last_attempt() {
    let server = Server::start(&[Reply::Full(503, b"")]);
    let url = format!("{}/a", server.url);
    assert_eq!(
        client(quick()).bytes(&url, &[], 1024),
        Err(Error::Status { url, code: 503 })
    );
    assert_eq!(server.requests().len(), 3);
}

#[test]
fn a_missing_file_is_not_retried() {
    let server = Server::start(&[Reply::Full(404, b"")]);
    let url = format!("{}/a", server.url);
    assert_eq!(
        client(quick()).bytes(&url, &[], 1024),
        Err(Error::Status { url, code: 404 })
    );
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn a_cut_download_starts_over_and_the_file_holds_one_copy() {
    let server = Server::start(&[Reply::Cut(5, b"al"), Reply::Full(200, b"alpha")]);
    let url = format!("{}/a", server.url);
    let mut file = tempfile::tempfile().expect("file");
    assert_eq!(
        client(quick()).download_into(&url, &[], &mut file, 1024),
        Ok(dx_digest::sha256_hex(b"alpha"))
    );
    file.rewind().expect("rewind");
    let mut written = Vec::new();
    let _unused = io::Read::read_to_end(&mut file, &mut written).expect("read");
    assert_eq!(written, b"alpha");
    assert_eq!(server.requests().len(), 2);
}

#[test]
fn a_cut_body_starts_over_and_counts_once() {
    let read = |read: fn(&Client, &str) -> Result<String, Error>| {
        let server = Server::start(&[Reply::Cut(5, b"al"), Reply::Full(200, b"alpha")]);
        let got = read(&client(quick()), &format!("{}/a", server.url));
        (got, server.requests().len())
    };
    assert_eq!(
        read(|client, url| client.text(url, &[], 1024)),
        (Ok("alpha".to_owned()), 2)
    );
    assert_eq!(
        read(|client, url| client.sha256(url, &[], 1024)),
        (Ok(dx_digest::sha256_hex(b"alpha")), 2)
    );
}

#[test]
fn a_stalled_server_fails_after_the_idle_timeout() {
    let server = Server::start(&[Reply::Stall(1_000_000, b"partial")]);
    let url = format!("{}/a", server.url);
    let settings = Settings {
        idle_timeout: Duration::from_millis(200),
        attempts: 2,
        ..quick()
    };
    let error = client(settings)
        .sha256(&url, &[], 10_000_000)
        .expect_err("stalled");
    assert!(
        matches!(&error, Error::Transport { url: failed, .. } if *failed == url),
        "{error}"
    );
    assert_eq!(server.requests_once(2).len(), 2, "the stall is retried");
}

#[test]
fn a_body_over_the_limit_is_refused_without_a_retry() {
    let server = Server::start(&[Reply::Full(200, b"0123456789")]);
    let url = format!("{}/a", server.url);
    assert_eq!(
        client(quick()).bytes(&url, &[], 4),
        Err(Error::TooLarge { url, limit: 4 })
    );
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn a_refused_connection_is_reported() {
    let error = client(quick())
        .bytes("http://127.0.0.1:0/a", &[], 1024)
        .expect_err("refused");
    assert!(matches!(&error, Error::Transport { .. }), "{error}");
}

#[test]
fn head_returns_the_headers() {
    let server = Server::start(&[Reply::Full(200, b"")]);
    let url = format!("{}/a", server.url);
    let headers = client(quick())
        .head(&url, &[("Accept", "x/y")])
        .expect("head");
    assert_eq!(
        headers
            .get("content-length")
            .and_then(|value| value.to_str().ok()),
        Some("0")
    );
    assert_eq!(server.requests(), ["HEAD /a HTTP/1.1"]);
}

#[test]
fn https_only_refuses_plain_http() {
    let error = client(Settings::default())
        .bytes(&format!("{}/a", dx_testing::closed_port_url()), &[], 1024)
        .expect_err("refused");
    assert!(error.to_string().contains("https"), "{error}");
}

fn closed_address() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = listener.local_addr().expect("address").to_string();
    drop(listener);
    address
}

fn once() -> Settings {
    Settings {
        attempts: 1,
        ..quick()
    }
}

#[test]
fn an_https_url_tunnels_through_https_proxy() {
    let proxy = Server::start(&[Reply::Full(502, b"")]);
    let proxy_url = proxy.url.clone();
    let env = move |name: &str| (name == "HTTPS_PROXY").then(|| proxy_url.clone());
    let client = Client::with_env(once(), env).expect("client");
    let _unused = client
        .bytes("https://mirror.example/a", &[], 1024)
        .expect_err("the proxy refuses the tunnel");
    assert_eq!(proxy.requests(), ["CONNECT mirror.example:443 HTTP/1.1"]);
}

#[test]
fn http_proxy_alone_still_carries_https_urls() {
    let proxy = Server::start(&[Reply::Full(502, b"")]);
    let proxy_url = proxy.url.clone();
    let env = move |name: &str| (name == "http_proxy").then(|| proxy_url.clone());
    let client = Client::with_env(once(), env).expect("client");
    let _unused = client
        .bytes("https://mirror.example/a", &[], 1024)
        .expect_err("the proxy refuses the tunnel");
    assert_eq!(proxy.requests(), ["CONNECT mirror.example:443 HTTP/1.1"]);
}

#[test]
fn a_plain_http_url_goes_direct() {
    let proxy = Server::start(&[Reply::Full(200, b"via proxy")]);
    let direct = Server::start(&[Reply::Full(200, b"direct")]);
    let proxy_url = proxy.url.clone();
    let env =
        move |name: &str| matches!(name, "http_proxy" | "HTTPS_PROXY").then(|| proxy_url.clone());
    let client = Client::with_env(once(), env).expect("client");
    assert_eq!(
        client.bytes(&format!("{}/a", direct.url), &[], 1024),
        Ok(b"direct".to_vec())
    );
    assert_eq!(proxy.requests(), Vec::<String>::new());
}

#[test]
fn no_proxy_hosts_skip_the_proxy() {
    let proxy = Server::start(&[Reply::Full(502, b"")]);
    let url = format!("https://{}/a", closed_address());
    let proxy_url = proxy.url.clone();
    let env = move |name: &str| match name {
        "HTTPS_PROXY" => Some(proxy_url.clone()),
        "NO_PROXY" => Some("localhost,127.0.0.1".to_owned()),
        _ => None,
    };
    let error = Client::with_env(once(), env)
        .expect("client")
        .bytes(&url, &[], 1024)
        .expect_err("nothing listens");
    assert!(matches!(&error, Error::Transport { .. }), "{error}");
    assert_eq!(proxy.requests(), Vec::<String>::new());
}

#[test]
fn an_empty_proxy_variable_counts_as_unset() {
    let proxy = Server::start(&[Reply::Full(502, b"")]);
    let proxy_url = proxy.url.clone();
    let env = move |name: &str| match name {
        "HTTPS_PROXY" => Some(" ".to_owned()),
        "http_proxy" => Some(proxy_url.clone()),
        _ => None,
    };
    let client = Client::with_env(once(), env).expect("client");
    let _unused = client
        .bytes("https://mirror.example/a", &[], 1024)
        .expect_err("the proxy refuses the tunnel");
    assert_eq!(proxy.requests(), ["CONNECT mirror.example:443 HTTP/1.1"]);
}

#[test]
fn a_bad_proxy_variable_fails_only_the_requests_that_use_it() {
    let direct = Server::start(&[Reply::Full(200, b"direct")]);
    let env = |name: &str| (name == "https_proxy").then(|| "gopher://proxy".to_owned());
    let client = Client::with_env(once(), env).expect("client");
    let error = client
        .bytes("https://mirror.example/a", &[], 1024)
        .expect_err("bad proxy");
    assert!(
        matches!(&error, Error::Config(message) if message.contains("https_proxy")),
        "{error}"
    );
    assert_eq!(
        client.bytes(&format!("{}/a", direct.url), &[], 1024),
        Ok(b"direct".to_vec())
    );
}

fn bundle_env(path: &Path) -> impl Fn(&str) -> Option<String> {
    let path = path.display().to_string();
    move |name| (name == CA_BUNDLE_ENV).then(|| path.clone())
}

#[test]
fn the_ca_bundle_replaces_the_os_trust_store() {
    let dir = dx_test_scratch::tempdir("dx-http-");
    let path = dir.path().join("ca.pem");
    fs::write(&path, CA).expect("write");
    assert!(matches!(
        root_certs(&bundle_env(&path)),
        Ok(RootCerts::Specific(certs)) if certs.len() == 1
    ));
    assert!(matches!(
        root_certs(&no_env),
        Ok(RootCerts::PlatformVerifier)
    ));
}

fn start_tls() -> String {
    let server_config = ServerConfig::builder_with_provider(Arc::new(ring_provider::provider()))
        .with_safe_default_protocol_versions()
        .expect("protocol versions")
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(SERVER_CERT)],
            PrivatePkcs8KeyDer::from(SERVER_KEY).into(),
        )
        .expect("server configuration");
    let config = Arc::new(server_config);
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("https://{}/a", listener.local_addr().expect("address"));
    let _unused = thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let connection = ServerConnection::new(Arc::clone(&config)).expect("server connection");
            let _unused = thread::spawn(move || answer_tls(StreamOwned::new(connection, stream)));
        }
    });
    url
}

fn answer_tls(stream: StreamOwned<ServerConnection, TcpStream>) {
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    let mut line = String::new();
    while line != "\r\n" {
        line.clear();
        if !matches!(reader.read_line(&mut line), Ok(1..)) {
            return;
        }
        head.push(line.trim_end().to_owned());
    }
    let target = head[0].split(' ').nth(1).unwrap_or_default();
    let response = if let Some(location) = target.strip_prefix("/to/") {
        format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n")
    } else {
        let body = head
            .iter()
            .filter_map(|header| header.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("authorization"))
            .map_or("alpha", |(_, value)| value.trim());
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    };
    let mut tls = reader.into_inner();
    let _unused = tls.write_all(response.as_bytes()).and_then(|()| {
        tls.conn.send_close_notify();
        tls.flush()
    });
}

fn netrc_client(netrc: &str) -> Client {
    let dir = dx_test_scratch::tempdir("dx-http-");
    let bundle = dir.path().join("ca.pem");
    fs::write(&bundle, SERVER_CA).expect("write");
    let path = dir.path().join("netrc");
    fs::write(&path, netrc).expect("write");
    let settings = Settings {
        https_only: false,
        ..once()
    };
    Client::with_env(settings, bundle_env(&bundle))
        .expect("client")
        .with_netrc(|name| (name == "NETRC").then(|| path.display().to_string()))
        .expect("netrc")
}

const MADE_UP: &str = "machine 127.0.0.1 login robot password made-up\n";
const MADE_UP_BASIC: &str = "Basic cm9ib3Q6bWFkZS11cA==";

#[test]
fn a_netrc_credential_is_sent_to_its_own_host_only() {
    let url = start_tls();
    let sent = [
        (MADE_UP, MADE_UP_BASIC),
        (
            "# a comment\nmacdef init\nmachine 127.0.0.1 password macro\n\nmachine 127.0.0.1\n  password made-up\n",
            "Bearer made-up",
        ),
        ("machine other.test login robot password made-up\n", "alpha"),
        ("default login robot password made-up\n", "alpha"),
        ("machine 127.0.0.1 login robot\n", "alpha"),
    ];
    for (netrc, expected) in sent {
        assert_eq!(
            netrc_client(netrc).text(&url, &[], 1024),
            Ok(expected.to_owned()),
            "{netrc}"
        );
    }
    assert_eq!(
        netrc_client(MADE_UP).text(&url, &[("authorization", "given")], 1024),
        Ok("given".to_owned())
    );
}

#[test]
fn a_netrc_credential_is_dropped_on_a_redirect() {
    let server = Server::start(&[Reply::Full(200, b"other")]);
    let url = start_tls();
    let base = url.strip_suffix("/a").expect("base");
    let other = format!("{}/a", server.url);
    let client = netrc_client(MADE_UP);
    assert_eq!(
        client.text(&format!("{base}/to/{other}"), &[], 1024),
        Ok("other".to_owned())
    );
    assert_eq!(server.seen()[0].header("authorization"), None);
}

#[test]
fn a_netrc_credential_is_not_sent_over_plain_http() {
    let server = Server::start(&[Reply::Full(401, b"no")]);
    let url = format!("{}/a", server.url);
    let client = netrc_client(MADE_UP);
    let error = client.text(&url, &[], 1024).expect_err("refused");
    assert_eq!(server.seen()[0].header("authorization"), None);
    assert!(!error.to_string().contains("made-up"), "{error}");
    assert!(!format!("{client:?}").contains("made-up"));
}

#[test]
fn a_refusal_names_the_host_and_the_netrc_file() {
    let client = netrc_client("machine private.test login robot password made-up\n");
    let hints = [
        (
            "https://open.test/a",
            401,
            Some("if it needs credentials, add `machine open.test "),
        ),
        (
            "https://open.test/a",
            403,
            Some("if it needs credentials, add `machine open.test "),
        ),
        ("https://open.test/a", 404, None),
        ("https://open.test/a", 500, None),
        (
            "https://github.com/o/r",
            404,
            Some("if the repository is private, add `machine github.com "),
        ),
        (
            "https://private.test/a",
            401,
            Some("the credential for private.test in "),
        ),
        (
            "http://private.test/a",
            401,
            Some("which is sent over HTTPS only"),
        ),
    ];
    for (url, code, expected) in hints {
        let hint = client.credential_hint(url, code);
        assert_eq!(hint.is_some(), expected.is_some(), "{url} {code} {hint:?}");
        if let (Some(hint), Some(expected)) = (hint, expected) {
            assert!(hint.contains(expected), "{hint}");
            assert!(!hint.contains("made-up"), "{hint}");
        }
    }
}

#[test]
fn a_named_netrc_file_must_be_readable_and_the_home_one_is_optional() {
    let dir = dx_test_scratch::tempdir("dx-http-");
    let missing = dir.path().display().to_string();
    let with = |variable: &'static str, value: String| {
        Client::with_env(once(), no_env)
            .expect("client")
            .with_netrc(move |name| (name == variable).then(|| value.clone()))
    };
    let error = with("NETRC", format!("{missing}/absent")).expect_err("named");
    assert!(error.to_string().starts_with("cannot read "), "{error}");
    let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let _missing = with(home, missing).expect("a missing netrc file in the home is fine");
}

fn get_trusting(url: &str, ca: &str) -> Result<Vec<u8>, Error> {
    let dir = dx_test_scratch::tempdir("dx-http-");
    let path = dir.path().join("ca.pem");
    fs::write(&path, ca).expect("write");
    Client::with_env(once(), bundle_env(&path))
        .expect("client")
        .bytes(url, &[], 1024)
}

#[test]
fn a_server_with_a_certificate_from_the_ca_bundle_is_trusted() {
    assert_eq!(get_trusting(&start_tls(), SERVER_CA), Ok(b"alpha".to_vec()));
}

#[test]
fn a_server_with_a_certificate_from_another_ca_is_rejected() {
    let error = get_trusting(&start_tls(), CA).expect_err("an untrusted CA");
    assert!(
        matches!(&error, Error::Transport { message, .. } if message.contains("UnknownIssuer")),
        "{error}"
    );
}

#[test]
fn an_unusable_ca_bundle_fails_the_client() {
    let dir = dx_test_scratch::tempdir("dx-http-");
    let missing = dir.path().join("missing.pem");
    let error = Client::with_env(Settings::default(), bundle_env(&missing)).expect_err("missing");
    assert!(
        error
            .to_string()
            .starts_with(&format!("SSL_CERT_FILE={}: ", missing.display())),
        "{error}"
    );
    let empty = dir.path().join("empty.pem");
    fs::write(&empty, "no certificates here\n").expect("write");
    let empty_error = Client::with_env(Settings::default(), bundle_env(&empty))
        .map(|_| ())
        .expect_err("no certificates");
    assert!(
        matches!(&empty_error, Error::Config(message)
            if message.contains(&empty.display().to_string()) && message.contains("PEM")),
        "{empty_error}"
    );
}

#[test]
fn a_post_carries_its_body_and_headers() {
    let server = Server::start(&[Reply::Full(201, b"made")]);
    let url = format!("{}/a", server.url);
    let response = client(quick())
        .send(
            Method::Post,
            &url,
            &[("Content-Type", "application/json"), ("X-Token", "t")],
            Body::Bytes(b"{\"a\":1}"),
            1024,
        )
        .expect("post");
    assert_eq!(
        (response.status, response.body.as_slice()),
        (201, &b"made"[..])
    );
    let seen = server.seen();
    assert_eq!(server.requests(), ["POST /a HTTP/1.1"]);
    assert_eq!(seen[0].body, b"{\"a\":1}");
    assert_eq!(seen[0].header("content-type"), Some("application/json"));
    assert_eq!(seen[0].header("x-token"), Some("t"));
}

#[test]
fn a_patch_carries_its_body_and_a_delete_has_none() {
    let server = Server::start(&[Reply::Full(200, b"{}"), Reply::Full(204, b"")]);
    let url = format!("{}/pulls/1", server.url);
    let client = client(quick());
    let patched = client
        .send(
            Method::Patch,
            &url,
            &[],
            Body::Bytes(b"{\"title\":\"t\"}"),
            1024,
        )
        .expect("patch");
    let deleted = client
        .send(Method::Delete, &url, &[], Body::Empty, 1024)
        .expect("delete");
    assert_eq!((patched.status, deleted.status), (200, 204));
    assert_eq!(
        server.requests(),
        ["PATCH /pulls/1 HTTP/1.1", "DELETE /pulls/1 HTTP/1.1"]
    );
    assert_eq!(server.seen()[0].body, b"{\"title\":\"t\"}");
}

#[test]
fn a_put_streams_a_file_body() {
    let mut file = tempfile::tempfile().expect("file");
    file.write_all(b"layer bytes").expect("write");
    file.rewind().expect("rewind");
    let server = Server::start(&[Reply::Full(201, b"")]);
    let url = format!("{}/blob", server.url);
    let response = client(quick())
        .send(
            Method::Put,
            &url,
            &[("Content-Length", "11")],
            Body::File(Box::new(file)),
            0,
        )
        .expect("put");
    assert_eq!(response.status, 201);
    assert_eq!(server.seen()[0].body, b"layer bytes");
}

#[test]
fn a_post_is_not_retried_on_a_busy_answer() {
    let server = Server::start(&[Reply::Full(503, b"busy"), Reply::Full(201, b"")]);
    let url = format!("{}/a", server.url);
    let response = client(quick())
        .send(Method::Post, &url, &[], Body::Empty, 2)
        .expect("post");
    assert_eq!(
        (response.status, response.body.as_slice()),
        (503, &b"bu"[..])
    );
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn a_get_is_retried_until_it_answers_and_returns_the_last_answer() {
    let server = Server::start(&[Reply::Full(503, b""), Reply::Full(200, b"ok")]);
    let url = format!("{}/a", server.url);
    let response = client(quick())
        .send(Method::Get, &url, &[], Body::Empty, 1024)
        .expect("get");
    assert_eq!(
        (response.status, response.body.as_slice()),
        (200, &b"ok"[..])
    );
    assert_eq!(server.requests().len(), 2);

    let busy = Server::start(&[Reply::Full(503, b"")]);
    let busy_url = format!("{}/a", busy.url);
    let busy_response = client(quick())
        .send(Method::Get, &busy_url, &[], Body::Empty, 1024)
        .expect("get");
    assert_eq!(busy_response.status, 503);
    assert_eq!(busy.requests().len(), 3);
}

#[test]
fn without_redirects_the_3xx_answer_is_returned() {
    let target = Server::start(&[Reply::Full(200, b"moved")]);
    let server = Server::start(&[Reply::Redirect("/elsewhere")]);
    let url = format!("{}/a", server.url);
    let settings = Settings {
        follow_redirects: false,
        ..quick()
    };
    let response = client(settings)
        .send(Method::Get, &url, &[], Body::Empty, 1024)
        .expect("get");
    assert_eq!(response.status, 302);
    assert_eq!(response.header("location"), Some("/elsewhere"));
    assert_eq!(server.requests().len(), 1);

    let followed = Server::start(&[Reply::Redirect(Box::leak(
        format!("{}/b", target.url).into_boxed_str(),
    ))]);
    let followed_url = format!("{}/a", followed.url);
    assert_eq!(
        client(quick()).bytes(&followed_url, &[], 1024),
        Ok(b"moved".to_vec())
    );
}

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("list")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn download_to_lands_the_file() {
    let server = Server::start(&[Reply::Cut(5, b"al"), Reply::Full(200, b"alpha")]);
    let url = format!("{}/a", server.url);
    let dir = dx_test_scratch::tempdir("dx-http-");
    let dest = dir.path().join("sub").join("a.bin");
    assert_eq!(
        client(quick()).download_to(&url, &[], &dest, 1024),
        Ok(dx_digest::sha256_hex(b"alpha"))
    );
    assert_eq!(fs::read(&dest).expect("read"), b"alpha");
    assert_eq!(entries(&dir.path().join("sub")), ["a.bin"]);
}

#[test]
fn a_failed_download_to_leaves_neither_dest_nor_staging() {
    let dir = dx_test_scratch::tempdir("dx-http-");
    let dest = dir.path().join("a.bin");
    let missing = Server::start(&[Reply::Full(404, b"")]);
    let url = format!("{}/a", missing.url);
    assert_eq!(
        client(quick()).download_to(&url, &[], &dest, 1024),
        Err(Error::Status { url, code: 404 })
    );
    assert_eq!(entries(dir.path()), Vec::<String>::new());

    let cut = Server::start(&[Reply::Cut(5, b"al")]);
    let cut_url = format!("{}/a", cut.url);
    let error = client(once())
        .download_to(&cut_url, &[], &dest, 1024)
        .expect_err("cut");
    assert!(matches!(error, Error::Transport { .. }), "{error}");
    assert_eq!(entries(dir.path()), Vec::<String>::new());
}

#[test]
fn a_failed_download_to_keeps_the_file_that_was_there() {
    let dir = dx_test_scratch::tempdir("dx-http-");
    let dest = dir.path().join("a.bin");
    fs::write(&dest, b"old").expect("write");
    for (name, reply) in [
        ("missing", Reply::Full(404, b"")),
        ("cut", Reply::Cut(5, b"al")),
        ("too large", Reply::Full(200, b"0123456789")),
    ] {
        let server = Server::start(&[reply]);
        let _unused = client(once())
            .download_to(&format!("{}/a", server.url), &[], &dest, 5)
            .expect_err(name);
        assert_eq!(fs::read(&dest).expect("read"), b"old", "{name}");
        assert_eq!(entries(dir.path()), ["a.bin"], "{name}");
    }
}

#[test]
fn a_redirect_to_another_server_does_not_carry_the_authorization() {
    let target = Server::start(&[Reply::Full(200, b"moved")]);
    let server = Server::start(&[Reply::Redirect(Box::leak(
        format!("{}/b", target.url).into_boxed_str(),
    ))]);
    assert_eq!(
        client(quick()).bytes(
            &format!("{}/a", server.url),
            &[("Authorization", "Bearer t"), ("Accept", "x/y")],
            1024
        ),
        Ok(b"moved".to_vec())
    );
    assert_eq!(server.seen()[0].header("authorization"), Some("Bearer t"));
    assert_eq!(target.seen()[0].header("accept"), Some("x/y"));
    assert_eq!(target.seen()[0].header("authorization"), None);
}

fn mirrored(first: &Server, second: &Server) -> Client {
    let rewrites = Rewrites::parse(&format!(
        "rewrite up.example/(.*) {}/$1\nrewrite up.example/(.*) {}/$1\n",
        first.url, second.url
    ))
    .expect("rewrites");
    client(once()).with_rewrites(rewrites)
}

#[test]
fn the_next_mirror_is_asked_when_one_fails() {
    for (name, reply) in [
        ("missing", Reply::Full(404, b"")),
        ("busy", Reply::Full(503, b"")),
        ("cut", Reply::Cut(5, b"al")),
    ] {
        let first = Server::start(&[reply]);
        let second = Server::start(&[Reply::Full(200, b"alpha")]);
        assert_eq!(
            mirrored(&first, &second).text("https://up.example/a", &[], 1024),
            Ok("alpha".to_owned()),
            "{name}"
        );
        assert_eq!(first.requests(), ["GET /a HTTP/1.1"], "{name}");
        assert_eq!(second.requests(), ["GET /a HTTP/1.1"], "{name}");
    }

    let missing = Server::start(&[Reply::Full(404, b"")]);
    let found = Server::start(&[Reply::Full(200, b"")]);
    let _headers = mirrored(&missing, &found)
        .head("https://up.example/a", &[])
        .expect("head");
    assert_eq!(found.requests(), ["HEAD /a HTTP/1.1"]);
}

#[test]
fn a_file_is_missing_only_when_every_mirror_says_so() {
    let first = Server::start(&[Reply::Full(404, b"")]);
    let second = Server::start(&[Reply::Full(404, b"")]);
    assert_eq!(
        mirrored(&first, &second).bytes("https://up.example/a", &[], 1024),
        Err(Error::Status {
            url: format!("{}/a", second.url),
            code: 404
        })
    );

    for code in [403, 410] {
        let refusing = Server::start(&[Reply::Full(code, b"")]);
        let empty = Server::start(&[Reply::Full(404, b"")]);
        assert_eq!(
            mirrored(&refusing, &empty).bytes("https://up.example/a", &[], 1024),
            Err(Error::Tried(vec![
                Error::Status {
                    url: format!("{}/a", refusing.url),
                    code
                },
                Error::Status {
                    url: format!("{}/a", empty.url),
                    code: 404
                },
            ])),
            "{code}"
        );
    }
}

#[test]
fn a_github_token_never_reaches_a_rewritten_mirror() {
    let server = Server::start(&[Reply::Full(200, b"[]")]);
    let dir = dx_test_scratch::tempdir("dx-http-");
    let config = dir.path().join("downloader.cfg");
    fs::write(&config, format!("rewrite (.*) {}/$1\n", server.url)).expect("write");
    let client = Client::downloads_with(quick(), Some(&config), no_env)
        .expect("client")
        .with_github_token(|| Some("secret".to_owned()));
    let body = client
        .text("https://api.github.com/repos/o/r/releases", &[], 1024)
        .expect("mirror");
    assert_eq!(body, "[]");
    assert_eq!(
        server.requests(),
        ["GET /api.github.com/repos/o/r/releases HTTP/1.1"]
    );
    assert_eq!(server.seen()[0].header("authorization"), None);
}

#[test]
fn github_requests_carry_the_token_and_the_json_body() {
    let server = Server::start(&[Reply::Full(201, b"{}"), Reply::Full(200, b"report")]);
    let dir = dx_test_scratch::tempdir("dx-http-");
    let github = github::GitHub::new(
        &server.url,
        Some("t".to_owned()),
        dir.path(),
        Path::new("git"),
    )
    .with_repo("owner/repo");
    let created = github
        .send(
            Method::Post,
            &github.repo_url("/pulls").expect("url"),
            Some("{\"title\":\"t\"}"),
        )
        .expect("post");
    assert_eq!(created.status, 201);
    let dest = dir.path().join("report.zip");
    assert_eq!(
        github.download(&github.repo_url("/zip").expect("url"), &dest, 1024),
        Ok(dx_digest::sha256_hex(b"report"))
    );
    assert_eq!(fs::read(&dest).expect("read"), b"report");
    assert_eq!(
        server.requests(),
        [
            "POST /repos/owner/repo/pulls HTTP/1.1",
            "GET /repos/owner/repo/zip HTTP/1.1"
        ]
    );
    let seen = server.seen();
    assert_eq!(seen[0].body, b"{\"title\":\"t\"}");
    for request in &seen {
        assert_eq!(request.header("authorization"), Some("Bearer t"));
    }
}

#[test]
fn a_github_token_goes_to_api_github_only() {
    let with_token = client(quick()).with_github_token(|| Some("t".to_owned()));
    let api = "https://api.github.com/repos/o/r/releases/latest";
    assert_eq!(with_token.github_bearer(api), Some("Bearer t".to_owned()));
    assert_eq!(client(quick()).github_bearer(api), None);
    let unasked = client(quick()).with_github_token(|| panic!("asked for the token"));
    for other in [
        "https://bcr.bazel.build/x",
        "https://api.github.com.evil.io/x",
        "http://api.github.com/x",
    ] {
        assert_eq!(unasked.github_bearer(other), None, "{other}");
    }
}

#[test]
fn a_remote_file_fetches_only_the_parts_it_reads() {
    let server = Server::start(&[
        Reply::Part("bytes 6-9/10", b"6789"),
        Reply::Part("bytes 0-5/10", b"012345"),
    ]);
    let client = client(quick());
    let mut file = client
        .remote_file(&format!("{}/a", server.url), 1024)
        .expect("opens");
    let mut end = String::new();
    assert_eq!(file.seek(io::SeekFrom::End(-3)).expect("seeks"), 7);
    assert_eq!(file.read_to_string(&mut end).expect("reads"), 3);
    assert_eq!((end.as_str(), server.requests().len()), ("789", 1));
    let mut rest = String::new();
    file.rewind().expect("rewinds");
    let _unused = file.read_to_string(&mut rest).expect("reads");
    assert_eq!(rest, "0123456789");
    let ranges: Vec<_> = server
        .seen()
        .iter()
        .map(|seen| seen.header("range").map(str::to_owned))
        .collect();
    assert_eq!(
        ranges,
        [
            Some("bytes=-65536".to_owned()),
            Some("bytes=0-5".to_owned())
        ]
    );
}

#[test]
fn a_remote_file_from_a_server_without_ranges_is_read_whole() {
    let server = Server::start(&[Reply::Full(200, b"alpha")]);
    let client = client(quick());
    let mut text = String::new();
    let _unused = client
        .remote_file(&format!("{}/a", server.url), 1024)
        .expect("opens")
        .read_to_string(&mut text)
        .expect("reads");
    assert_eq!((text.as_str(), server.requests().len()), ("alpha", 1));
}

#[test]
fn a_remote_file_smaller_than_the_first_part_is_read_whole() {
    let server = Server::start(&[Reply::Full(416, b""), Reply::Full(200, b"alpha")]);
    let client = client(quick());
    let mut text = String::new();
    let _unused = client
        .remote_file(&format!("{}/a", server.url), 1024)
        .expect("opens")
        .read_to_string(&mut text)
        .expect("reads");
    let ranged: Vec<_> = server
        .seen()
        .iter()
        .map(|seen| seen.header("range").is_some())
        .collect();
    assert_eq!((text.as_str(), ranged), ("alpha", vec![true, false]));
}

#[test]
fn a_remote_file_with_a_wrong_part_or_too_much_data_is_an_error() {
    for (replies, limit, wanted) in [
        (
            vec![Reply::Part("bytes 6-9", b"6789")],
            1024,
            "Content-Range",
        ),
        (
            vec![Reply::Part("bytes 6-9/10", b"67")],
            1024,
            "Content-Range",
        ),
        (vec![Reply::Full(200, b"alpha")], 2, "larger than 2 bytes"),
        (
            vec![
                Reply::Part("bytes 6-9/10", b"6789"),
                Reply::Part("bytes 1-5/10", b"12345"),
            ],
            1024,
            "Content-Range",
        ),
        (
            vec![
                Reply::Part("bytes 6-9/10", b"6789"),
                Reply::Part("bytes 0-5/10", b"012345"),
            ],
            8,
            "larger than 8 bytes",
        ),
    ] {
        let server = Server::start(&replies);
        let client = client(quick());
        let error = client
            .remote_file(&format!("{}/a", server.url), limit)
            .map_err(|error| error.to_string())
            .and_then(|mut file| {
                file.read_to_end(&mut Vec::new())
                    .map_err(|error| error.to_string())
            })
            .expect_err(wanted);
        assert!(error.contains(wanted), "{error}");
    }
}

fn helpers(root: &Path, values: &[String]) -> CredentialHelpers {
    CredentialHelpers::new(root, values.to_vec(), None).expect("values")
}

fn answering(root: &Path, name: &str, token: &str) -> String {
    let tool = dx_testing::stub_tool(root, name);
    let reply = format!(r#"{{"headers":{{"x-token":["{token}"]}}}}"#);
    fs::write(root.join(format!("{name}.exit")), "0").expect("exit");
    fs::write(root.join(format!("{name}.get.stdout")), reply).expect("reply");
    tool.display().to_string()
}

#[test]
fn a_credential_helper_is_asked_again_for_each_redirect_host() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-http-helper-");
    let root = scratch.path();
    let target = Server::start(&[Reply::Full(200, b"alpha")]);
    let elsewhere = target.url.replace("127.0.0.1", "localhost");
    let origin = Server::start(&[Reply::Redirect(format!("{elsewhere}/b").leak())]);
    let values = [format!(
        "127.0.0.1={}",
        answering(root, "first", "for-the-origin")
    )];
    let client = client(quick()).with_credential_helpers(Some(helpers(root, &values)));
    assert_eq!(
        client.text(&format!("{}/a", origin.url), &[], 1024),
        Ok("alpha".to_owned())
    );
    assert_eq!(origin.seen()[0].header("x-token"), Some("for-the-origin"));
    assert_eq!(target.seen()[0].header("x-token"), None);
}

#[test]
fn a_matching_credential_helper_replaces_netrc_and_is_named_on_a_refusal() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-http-helper-");
    let root = scratch.path();
    let helper = answering(root, "only", "made-up");
    let url = start_tls();
    let with = netrc_client(MADE_UP)
        .with_credential_helpers(Some(helpers(root, core::slice::from_ref(&helper))));
    assert_eq!(with.text(&url, &[], 1024), Ok("alpha".to_owned()));
    let hint = with.credential_hint(&url, 403).expect("hint");
    assert!(hint.contains(&helper), "{hint}");
}

#[test]
fn a_failing_credential_helper_fails_the_download() {
    let server = Server::start(&[Reply::Full(200, b"alpha")]);
    let scratch = dx_test_scratch::tempdir("dx-http-helper-");
    let values = ["/no/such/helper".to_owned()];
    let error = client(quick())
        .with_credential_helpers(Some(helpers(scratch.path(), &values)))
        .text(&format!("{}/a", server.url), &[], 1024)
        .expect_err("no helper");
    assert!(error.to_string().contains("/no/such/helper"), "{error}");
    assert_eq!(server.requests(), Vec::<String>::new());
}

#[test]
fn credential_helpers_survive_the_trip_through_the_environment() {
    let values = vec!["a.test=one".to_owned(), "two".to_owned()];
    let sent = CredentialHelpers::new(Path::new("/ws"), values, Some("2m")).expect("values");
    assert_eq!(CredentialHelpers::decode(&sent.encode()), Some(sent));
}
