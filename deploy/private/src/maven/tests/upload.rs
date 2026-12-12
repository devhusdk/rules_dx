use crate::http;
use crate::maven::error::MavenError;
use crate::maven::live::maven_upload_bundle;
use std::net::TcpListener;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::thread;

struct Stub {
    request: Receiver<Vec<u8>>,
    url: String,
}

fn stub_server(status: &str, body: String) -> Stub {
    use std::io::{Read as _, Write as _};
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!(
        "http://{}/api/v1/publisher/",
        listener.local_addr().expect("addr")
    );
    let (send, request) = mpsc::channel();
    let status_owned = status.to_owned();
    drop(thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut seen = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let n = stream.read(&mut buf).expect("read");
            if n == 0 {
                break;
            }
            seen.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&seen).into_owned();
            if let Some(end) = text.find("\r\n\r\n") {
                let length = text
                    .get(..end)
                    .expect("string slice within bounds")
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|value| value.trim().parse::<usize>().expect("length"))
                    })
                    .unwrap_or(0);
                if seen.len() >= end + 4 + length {
                    break;
                }
            }
        }
        let reply = format!(
            "HTTP/1.1 {status_owned}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(reply.as_bytes()).expect("reply");
        send.send(seen).expect("send");
    }));
    Stub { request, url }
}

fn test_client() -> dx_http::Client {
    http::test_client()
}

#[test]
fn maven_upload_posts_bundle_multipart() {
    let stub = stub_server("201 Created", "deployment-1234\n".to_owned());
    let zip = b"PK\x03\x04 bundle bytes".to_vec();
    let id = maven_upload_bundle(
        &test_client(),
        &stub.url,
        &http::bearer_basic("user", "pass"),
        "com.example:demo:1.0.0",
        &zip,
    )
    .expect("upload");
    assert_eq!(id, "deployment-1234");
    let seen = stub.request.recv().expect("request");
    let text = String::from_utf8_lossy(&seen).into_owned();
    assert!(
        text.starts_with("POST /api/v1/publisher/upload?publishingType=USER_MANAGED&name=com.example%3Ademo%3A1.0.0 HTTP/1.1\r\n"),
        "{text}"
    );
    assert!(
        text.lines()
            .any(|line| line.eq_ignore_ascii_case("authorization: Bearer dXNlcjpwYXNz"))
    );
    let boundary = text
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .strip_prefix("content-type: multipart/form-data; boundary=")
                .map(str::to_owned)
        })
        .expect("multipart content type");
    assert!(text.contains(&format!("--{boundary}\r\nContent-Disposition: form-data; name=\"bundle\"; filename=\"bundle.zip\"\r\nContent-Type: application/octet-stream\r\n\r\n")));
    assert!(seen.windows(zip.len()).any(|window| window == &*zip));
    assert!(text.ends_with(&format!("\r\n--{boundary}--\r\n")));
}

#[test]
fn maven_upload_maps_401_and_403_to_bad_credentials() {
    for status in ["401 Unauthorized", "403 Forbidden"] {
        let stub = stub_server(status, "denied".to_owned());
        let bearer = http::bearer_basic("user", "s3cret-pass");
        let error = maven_upload_bundle(&test_client(), &stub.url, &bearer, "g:a:1", b"zip")
            .expect_err("refused");
        assert!(matches!(error, MavenError::BadCredentials), "{error}");
        let error_owned = error.to_string();
        assert!(
            !error_owned.contains("s3cret-pass")
                && !error_owned.contains(bearer.get(7..).expect("string slice within bounds"))
        );
    }
}

#[test]
fn maven_upload_reports_unexpected_status_with_body_excerpt() {
    let body = "x".repeat(5000);
    let stub = stub_server("400 Bad Request", body);
    let error = maven_upload_bundle(&test_client(), &stub.url, "Bearer t", "g:a:1", b"zip")
        .expect_err("rejected")
        .to_string();
    let prefix = format!(
        "upload to {}upload?publishingType=USER_MANAGED&name=g%3Aa%3A1 failed with HTTP 400: ",
        stub.url
    );
    assert_eq!(error, format!("{prefix}{}", "x".repeat(2048)));
}

#[test]
fn maven_upload_reports_unreachable_host() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    drop(listener);
    let url = format!("http://{addr}/api/v1/publisher/");
    let error = maven_upload_bundle(&test_client(), &url, "Bearer t", "g:a:1", b"zip")
        .expect_err("unreachable")
        .to_string();
    assert!(
        error.starts_with(&format!("upload to {url}upload?")),
        "{error}"
    );
    assert!(!error.contains("Bearer"));
}
