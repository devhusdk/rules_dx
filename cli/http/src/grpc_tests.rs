use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::mpsc;

use bytes::Bytes;
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream as AsyncTcpStream;
use tokio::runtime;
use tokio_rustls::TlsAcceptor;
use ureq::http::HeaderValue;

use super::*;

const CA: &str = include_str!("../testdata/ca.pem");
const SERVER_CA: &str = include_str!("../testdata/server_ca.pem");
const SERVER_CERT: &[u8] = include_bytes!("../testdata/server.der");
const SERVER_KEY: &[u8] = include_bytes!("../testdata/server_key.der");

struct Seen {
    key: Option<String>,
    message: Vec<u8>,
    path: String,
}

fn acceptor() -> TlsAcceptor {
    let mut config = ServerConfig::builder_with_provider(Arc::new(ring_provider::provider()))
        .with_safe_default_protocol_versions()
        .expect("protocol versions")
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(SERVER_CERT)],
            PrivatePkcs8KeyDer::from(SERVER_KEY).into(),
        )
        .expect("server configuration");
    config.alpn_protocols = vec![b"h2".to_vec()];
    TlsAcceptor::from(Arc::new(config))
}

async fn serve_call<T>(stream: T, log: mpsc::Sender<Seen>)
where
    T: AsyncRead + AsyncWrite + Unpin,
{
    let mut connection = h2::server::handshake(stream).await.expect("handshake");
    while let Some(Ok((request, mut respond))) = connection.accept().await {
        let log = log.clone();
        let _served = tokio::spawn(async move {
            let (parts, mut body) = request.into_parts();
            let mut message = Vec::new();
            while let Some(Ok(chunk)) = body.data().await {
                message.extend_from_slice(&chunk);
            }
            let key = parts
                .headers
                .get("x-key")
                .and_then(|value| value.to_str().ok());
            let _sent = log.send(Seen {
                key: key.map(str::to_owned),
                message,
                path: parts.uri.path().to_owned(),
            });
            let head = ureq::http::Response::builder()
                .header("content-type", "application/grpc")
                .body(())
                .expect("response head");
            let mut reply = respond.send_response(head, false).expect("head");
            reply
                .send_data(Bytes::from_static(b"reply"), false)
                .expect("data");
            let mut trailers = HeaderMap::new();
            let _old = trailers.insert("grpc-status", HeaderValue::from_static("7"));
            reply.send_trailers(trailers).expect("trailers");
        });
    }
}

fn server(secure: bool) -> (u16, mpsc::Receiver<Seen>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("address").port();
    let (log, seen) = mpsc::channel();
    let _unused = thread::spawn(move || {
        for accepted in listener.incoming() {
            let Ok(accepted) = accepted else { return };
            let log = log.clone();
            let _unused = thread::spawn(move || {
                accepted.set_nonblocking(true).expect("nonblocking");
                runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("runtime")
                    .block_on(async move {
                        let tcp = AsyncTcpStream::from_std(accepted).expect("stream");
                        if !secure {
                            serve_call(tcp, log).await;
                        } else if let Ok(tls) = acceptor().accept(tcp).await {
                            serve_call(tls, log).await;
                        }
                    });
            });
        }
    });
    (port, seen)
}

fn proxy(status: &'static str) -> (u16, mpsc::Receiver<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("address").port();
    let (log, seen) = mpsc::channel();
    let _unused = thread::spawn(move || {
        for accepted in listener.incoming() {
            let Ok(mut client) = accepted else { return };
            let mut reader = BufReader::new(client.try_clone().expect("clone"));
            let mut head = Vec::new();
            let mut line = String::new();
            while line != "\r\n" {
                line.clear();
                if !matches!(reader.read_line(&mut line), Ok(1..)) {
                    break;
                }
                head.push(line.trim_end().to_owned());
            }
            let target = head
                .first()
                .and_then(|first| first.split(' ').nth(1))
                .expect("target")
                .to_owned();
            log.send(head).expect("log");
            write!(client, "HTTP/1.1 {status}\r\n\r\n").expect("answer");
            if status.starts_with("200") {
                let upstream = TcpStream::connect(&target).expect("upstream");
                relay(
                    client.try_clone().expect("clone"),
                    upstream.try_clone().expect("clone"),
                );
                relay(upstream, client);
            }
        }
    });
    (port, seen)
}

fn relay(mut from: TcpStream, mut to: TcpStream) {
    let _unused = thread::spawn(move || {
        drop(io::copy(&mut from, &mut to));
        drop(to.shutdown(Shutdown::Write));
    });
}

fn call(url: &str, vars: &[(&str, &str)], ca: &str) -> Result<Response, Error> {
    let dir = dx_test_scratch::tempdir("dx-http-");
    let bundle = dir.path().join("ca.pem");
    fs::write(&bundle, ca).expect("write");
    let settings = Settings {
        attempts: 1,
        https_only: false,
        connect_timeout: dx_test_wait::time_left(),
        idle_timeout: dx_test_wait::time_left(),
        ..Settings::default()
    };
    let client = Client::with_env(settings, |name| {
        if name == CA_BUNDLE_ENV {
            return Some(bundle.display().to_string());
        }
        let found = vars.iter().find(|(given, _)| *given == name);
        found.map(|&(_, value)| value.to_owned())
    })
    .expect("client");
    client.grpc_unary(url, &[("x-key", "k3y")], b"question", 1024)
}

fn assert_answered(answer: Result<Response, Error>, seen: &mpsc::Receiver<Seen>) {
    let answer = answer.expect("an answer");
    assert_eq!(answer.status, 200);
    assert_eq!(answer.body, b"reply");
    assert_eq!(answer.header("content-type"), Some("application/grpc"));
    assert_eq!(answer.header("grpc-status"), Some("7"));
    let call = seen
        .recv_timeout(dx_test_wait::time_left())
        .expect("a call");
    assert_eq!(call.key.as_deref(), Some("k3y"));
    assert_eq!(call.message, b"question");
    assert_eq!(call.path, "/s/Method");
}

#[test]
fn a_call_goes_over_cleartext_http2_and_reads_the_trailers() {
    let (port, seen) = server(false);
    let url = format!("http://127.0.0.1:{port}/s/Method");
    assert_answered(call(&url, &[], SERVER_CA), &seen);
}

#[test]
fn a_call_goes_over_tls_and_checks_the_ca_bundle() {
    let (port, seen) = server(true);
    let url = format!("https://127.0.0.1:{port}/s/Method");
    assert_answered(call(&url, &[], SERVER_CA), &seen);
    let error = call(&url, &[], CA).expect_err("an untrusted CA");
    assert!(error.to_string().contains("UnknownIssuer"), "{error}");
}

#[test]
fn a_tls_call_tunnels_through_the_proxy_with_its_credentials() {
    let (port, seen) = server(true);
    let (proxy_port, asked) = proxy("200 Connection established");
    let url = format!("https://127.0.0.1:{port}/s/Method");
    let through = format!("http://robot:made-up@127.0.0.1:{proxy_port}");
    assert_answered(call(&url, &[("HTTPS_PROXY", &through)], SERVER_CA), &seen);
    let head = asked
        .recv_timeout(dx_test_wait::time_left())
        .expect("a tunnel");
    assert_eq!(head[0], format!("CONNECT 127.0.0.1:{port} HTTP/1.1"));
    assert!(
        head.contains(&"Proxy-Authorization: Basic cm9ib3Q6bWFkZS11cA==".to_owned()),
        "{head:?}"
    );
}

#[test]
fn a_proxy_that_cannot_carry_the_call_is_reported() {
    let (refusing, _asked) = proxy("502 Bad Gateway");
    for (proxy, want) in [
        (
            format!("http://127.0.0.1:{refusing}"),
            "the proxy refused the tunnel: 502",
        ),
        (
            "socks5://127.0.0.1:9".to_owned(),
            "gRPC needs an http:// proxy",
        ),
    ] {
        let url = "https://cache.example/s/Method";
        let error = call(url, &[("HTTPS_PROXY", &proxy)], SERVER_CA).expect_err("no tunnel");
        assert!(error.to_string().contains(want), "{error}");
    }
}
