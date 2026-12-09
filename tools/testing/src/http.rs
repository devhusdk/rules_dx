use alloc::sync::Arc;
use std::io::Result as IoResult;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::thread;

/// Request log.
pub type RequestLog = Arc<Mutex<Vec<String>>>;

/// Reply.
#[derive(Debug)]
pub struct Reply {
    /// Body.
    pub body: Vec<u8>,
    /// Str.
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

/// Requests.
#[inline]
pub fn requests(log: &RequestLog) -> Vec<String> {
    log.lock()
        .map(|entries| entries.clone())
        .unwrap_or_default()
}

/// Serve.
///
/// # Errors
///
/// Returns an error when the operation fails.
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
