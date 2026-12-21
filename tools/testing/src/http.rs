use alloc::sync::Arc;
use core::time::Duration;
use std::io::Result as IoResult;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::thread;

pub type RequestLog = Arc<Mutex<Vec<String>>>;

#[derive(Debug)]
pub struct Reply {
    pub body: Vec<u8>,
    pub content_type: &'static str,
}

fn answer(mut stream: TcpStream, seen: &RequestLog, respond: &dyn Fn(&str) -> Option<Reply>) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.extend(byte),
            _ => break,
        }
    }
    let text = String::from_utf8_lossy(&head).into_owned();
    let mut words = text.split_whitespace();
    let method = words.next().unwrap_or_default().to_owned();
    let target = words.next().unwrap_or_default().to_owned();
    if let Ok(mut log) = seen.lock() {
        log.push(target.clone());
    }
    let (status, kind, body) = match respond(&target) {
        Some(reply) => ("200 OK", reply.content_type, reply.body),
        None => ("404 Not Found", "text/plain", Vec::new()),
    };
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: {kind}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    drop(stream.write_all(header.as_bytes()));
    if method != "HEAD" {
        drop(stream.write_all(&body));
    }
}

#[derive(Debug)]
pub struct Response {
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
    pub status: u16,
}

impl Response {
    #[must_use]
    #[inline]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|pair| pair.0.eq_ignore_ascii_case(name))
            .map(|pair| pair.1.as_str())
    }
}

#[inline]
#[must_use]
pub fn request(port: u16, method: &str, path: &str) -> Response {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("read timeout");
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: local\r\nConnection: close\r\n\r\n"
    )
    .expect("send request");
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    let _status_bytes = reader.read_line(&mut status_line).expect("status line");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse()
        .expect("numeric status");
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        let _header_bytes = reader.read_line(&mut line).expect("header line");
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        let (name, value) = trimmed.split_once(':').expect("header pair");
        headers.push((name.trim().to_owned(), value.trim().to_owned()));
    }
    let mut body = Vec::new();
    let _body_bytes = reader.read_to_end(&mut body).expect("response body");
    Response {
        body,
        headers,
        status,
    }
}

#[inline]
pub fn requests(log: &RequestLog) -> Vec<String> {
    log.lock()
        .map(|entries| entries.clone())
        .unwrap_or_default()
}

#[inline]
pub fn serve<F>(respond: F) -> IoResult<(String, RequestLog)>
where
    F: Fn(&str) -> Option<Reply> + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let log: RequestLog = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&log);
    let respond_all = Arc::new(respond);
    let _unused = thread::spawn(move || {
        for accepted in listener.incoming() {
            let Ok(stream) = accepted else { continue };
            let seen_here = Arc::clone(&seen);
            let respond_here = Arc::clone(&respond_all);
            let _unused = thread::spawn(move || answer(stream, &seen_here, &*respond_here));
        }
    });
    Ok((format!("http://127.0.0.1:{port}"), log))
}
