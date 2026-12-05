//! Drives a stdio language server over a set of files and collects the diagnostics it publishes.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

pub mod entry;

extern crate alloc;

use alloc::collections::BTreeMap;
use core::time::Duration;
use serde_json::{Value, json};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Instant;

#[cfg(test)]
mod tests;

/// One diagnostic a server published, with 1-based positions.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Diagnostic {
    /// The server's diagnostic code, empty when it gave none.
    pub code: String,
    /// The 1-based column.
    pub col: u64,
    /// The file the diagnostic belongs to.
    pub file: PathBuf,
    /// The 1-based line.
    pub line: u64,
    /// The diagnostic text.
    pub message: String,
    /// The LSP severity, 1 for an error.
    pub severity: u64,
}

struct Link {
    receiver: Receiver<Result<Value, String>>,
    started: Instant,
    timeout: Duration,
}

/// How long to wait for a server.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    /// The `languageId` sent with each opened document.
    pub language_id: String,
    /// How long the server stays quiet after its last publish before the run ends.
    pub quiet: Duration,
    /// The longest the whole run may take.
    pub timeout: Duration,
}

impl Diagnostic {
    /// The diagnostic as one JSON object.
    #[inline]
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "file": self.file.to_string_lossy(),
            "line": self.line,
            "col": self.col,
            "severity": self.severity,
            "code": self.code,
            "message": self.message,
        })
    }
}

impl Link {
    fn recv(&self, wait: Duration) -> Result<Option<Value>, String> {
        let left = self.timeout.saturating_sub(self.started.elapsed());
        match self.receiver.recv_timeout(wait.min(left)) {
            Ok(Ok(message)) => Ok(Some(message)),
            Ok(Err(error)) => Err(format!("read from server: {error}")),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err("server closed its output".to_owned()),
        }
    }

    fn timed_out(&self) -> bool {
        self.started.elapsed() >= self.timeout
    }
}

fn answer_request<W>(out: &mut W, message: &Value) -> Result<(), String>
where
    W: Write,
{
    if message.get("method").is_some() && message.get("id").is_some() {
        write_message(
            out,
            &json!({"jsonrpc": "2.0", "id": message["id"], "result": Value::Null}),
        )
        .map_err(|error| format!("write to server: {error}"))?;
    }
    Ok(())
}

/// Opens `files` in the server, waits for its diagnostics to settle and shuts it down.
///
/// # Errors
/// Fails when the server cannot be written to, closes its output, stays silent past the
/// timeout, rejects `initialize`, or a file cannot be read.
#[inline]
pub fn check<R, W>(
    server_out: R,
    mut server_in: W,
    files: &[PathBuf],
    options: &Options,
) -> Result<Vec<Diagnostic>, String>
where
    R: Read + Send + 'static,
    W: Write,
{
    let link = Link {
        receiver: spawn_reader(server_out),
        started: Instant::now(),
        timeout: options.timeout,
    };
    handshake(&link, &mut server_in)?;
    let by_uri = open_files(&mut server_in, files, &options.language_id)?;
    let latest = collect(&link, &mut server_in, &by_uri, options.quiet)?;
    drop(send(
        &mut server_in,
        &json!({"jsonrpc": "2.0", "id": 2i32, "method": "shutdown"}),
    ));
    drop(send(
        &mut server_in,
        &json!({"jsonrpc": "2.0", "method": "exit"}),
    ));
    Ok(latest.into_values().flatten().collect())
}

fn collect<W>(
    link: &Link,
    server_in: &mut W,
    by_uri: &BTreeMap<String, PathBuf>,
    quiet: Duration,
) -> Result<BTreeMap<String, Vec<Diagnostic>>, String>
where
    W: Write,
{
    let mut latest: BTreeMap<String, Vec<Diagnostic>> = BTreeMap::new();
    let mut last_publish = Instant::now();
    loop {
        let all_published = latest.len() == by_uri.len();
        if all_published && last_publish.elapsed() >= quiet {
            break;
        }
        if link.timed_out() {
            return Err(format!(
                "timed out: diagnostics published for {} of {} files",
                latest.len(),
                by_uri.len()
            ));
        }
        let Some(message) = link.recv(Duration::from_millis(50u64))? else {
            continue;
        };
        if message.get("method") == Some(&json!("textDocument/publishDiagnostics")) {
            let params = message.get("params").unwrap_or(&Value::Null);
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            if let Some(file) = by_uri.get(uri) {
                drop(latest.insert(uri.to_owned(), diagnostics_from(file, params)));
                last_publish = Instant::now();
            }
        } else {
            answer_request(server_in, &message)?;
        }
    }
    Ok(latest)
}

fn diagnostics_from(file: &Path, params: &Value) -> Vec<Diagnostic> {
    let items = params
        .get("diagnostics")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    items
        .iter()
        .map(|item| Diagnostic {
            code: item["code"].as_str().map_or_else(
                || {
                    if item["code"].is_null() {
                        String::new()
                    } else {
                        item["code"].to_string()
                    }
                },
                str::to_owned,
            ),
            col: item
                .pointer("/range/start/character")
                .and_then(Value::as_u64)
                .unwrap_or(0u64)
                .saturating_add(1u64),
            file: file.to_path_buf(),
            line: item
                .pointer("/range/start/line")
                .and_then(Value::as_u64)
                .unwrap_or(0u64)
                .saturating_add(1u64),
            message: item["message"].as_str().unwrap_or("").to_owned(),
            severity: item["severity"].as_u64().unwrap_or(1u64),
        })
        .collect()
}

/// The header lines of the exceptions in a server's stderr, without stack frames or repeats.
#[inline]
#[must_use]
pub fn exception_headers(stderr: &str, limit: usize) -> Vec<String> {
    let mut headers: Vec<String> = Vec::new();
    for raw in stderr.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        let header = trimmed.starts_with("Caused by:")
            || (!line.starts_with(char::is_whitespace)
                && (trimmed.contains("Exception") || trimmed.contains("Error")));
        if header && !trimmed.starts_with("at ") && !headers.iter().any(|seen| seen == trimmed) {
            headers.push(trimmed.to_owned());
            if headers.len() == limit {
                break;
            }
        }
    }
    headers
}

/// The `file:` URI of a path, with the Windows drive and UNC forms the servers expect.
#[inline]
#[must_use]
pub fn file_uri(path: &Path) -> String {
    let text = dx_path::without_verbatim(path)
        .to_string_lossy()
        .replace('\\', "/");
    let mut uri = String::from("file:");
    if !text.starts_with("//") {
        uri.push_str("//");
    }
    if !text.starts_with('/') {
        uri.push('/');
    }
    let drive = text.as_bytes().get(1usize) == Some(&b':');
    for (index, byte) in text.bytes().enumerate() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                uri.push(char::from(byte));
            }
            b':' if drive && index == 1usize => uri.push(':'),
            _ => {
                uri.push('%');
                uri.extend(
                    [byte >> 4u8, byte & 0x0F]
                        .into_iter()
                        .filter_map(|nibble| char::from_digit(u32::from(nibble), 16))
                        .map(|digit| digit.to_ascii_uppercase()),
                );
            }
        }
    }
    uri
}

fn handshake<W>(link: &Link, server_in: &mut W) -> Result<(), String>
where
    W: Write,
{
    send(
        server_in,
        &json!({"jsonrpc": "2.0", "id": 1i32, "method": "initialize", "params": {
            "processId": process::id(),
            "rootUri": Value::Null,
            "capabilities": {
                "textDocument": {"publishDiagnostics": {}},
                "workspace": {"workspaceFolders": true},
            },
        }}),
    )?;
    loop {
        match link.recv(Duration::from_millis(100u64))? {
            Some(message)
                if message.get("id") == Some(&json!(1i32)) && message.get("method").is_none() =>
            {
                if message.get("error").is_some() {
                    return Err(format!(
                        "initialize failed: {}",
                        message.get("error").unwrap_or(&Value::Null)
                    ));
                }
                break;
            }
            Some(message) => answer_request(server_in, &message)?,
            None if link.timed_out() => {
                return Err("timed out waiting for initialize".to_owned());
            }
            None => {}
        }
    }
    send(
        server_in,
        &json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
    )
}

fn open_files<W>(
    server_in: &mut W,
    files: &[PathBuf],
    language_id: &str,
) -> Result<BTreeMap<String, PathBuf>, String>
where
    W: Write,
{
    let mut by_uri = BTreeMap::new();
    for file in files {
        let text = fs::read_to_string(file)
            .map_err(|error| format!("read {}: {error}", file.display()))?;
        let uri = file_uri(file);
        drop(by_uri.insert(uri.clone(), file.clone()));
        send(
            server_in,
            &json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
                "textDocument": {
                    "uri": uri,
                    "languageId": language_id,
                    "version": 1i32,
                    "text": text,
                },
            }}),
        )?;
    }
    Ok(by_uri)
}

/// Reads one `Content-Length` framed message, or `None` at the end of the input.
///
/// # Errors
/// Fails on a read error, on a message without `Content-Length`, on non-LSP output from the
/// server, and on a body that is not JSON.
#[inline]
pub fn read_message<R>(input: &mut R) -> io::Result<Option<Value>>
where
    R: BufRead,
{
    let mut content_length = None;
    loop {
        let mut raw = String::new();
        if input.read_line(&mut raw)? == 0 {
            return Ok(None);
        }
        let line = raw.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("Content-Length:") {
            content_length = value.trim().parse::<usize>().ok();
            continue;
        }
        if line.to_ascii_lowercase().starts_with("content-type:") {
            continue;
        }
        let mut text = line.to_owned();
        for _ in 0i32..3i32 {
            let mut more = String::new();
            if input.read_line(&mut more).unwrap_or(0usize) == 0 {
                break;
            }
            text.push_str(" | ");
            text.push_str(more.trim_end());
        }
        let mut end = text.len().min(400usize);
        while !text.is_char_boundary(end) {
            end = end.saturating_sub(1);
        }
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "server wrote non-LSP output: {}",
                text.get(..end).unwrap_or_default()
            ),
        ));
    }
    let Some(size) = content_length else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message without Content-Length",
        ));
    };
    let mut body = vec![0u8; size];
    input.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn send<W>(out: &mut W, message: &Value) -> Result<(), String>
where
    W: Write,
{
    write_message(out, message).map_err(|error| format!("write to server: {error}"))
}

fn spawn_reader<R>(server_out: R) -> Receiver<Result<Value, String>>
where
    R: Read + Send + 'static,
{
    let (sender, receiver) = mpsc::channel();
    drop(thread::spawn(move || {
        let mut reader = BufReader::new(server_out);
        loop {
            match read_message(&mut reader) {
                Ok(Some(message)) => {
                    if sender.send(Ok(message)).is_err() {
                        return;
                    }
                }
                Ok(None) => return,
                Err(error) => {
                    drop(sender.send(Err(error.to_string())));
                    return;
                }
            }
        }
    }));
    receiver
}

/// Writes one `Content-Length` framed message and flushes.
///
/// # Errors
/// Fails when the write or the flush fails.
#[inline]
pub fn write_message<W>(out: &mut W, message: &Value) -> io::Result<()>
where
    W: Write,
{
    let body = message.to_string();
    write!(out, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    out.flush()
}
