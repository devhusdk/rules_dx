//! Crate root.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

/// Entry.
pub mod entry;

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::BufReader;
use std::io::Error;
use std::io::ErrorKind;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// Options.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Quiet.
    pub quiet: Duration,
    /// Timeout.
    pub timeout: Duration,
    /// Language id.
    pub language_id: String,
}

/// Diagnostic.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    /// File.
    pub file: PathBuf,
    /// Line.
    pub line: u64,
    /// Col.
    pub col: u64,
    /// Severity.
    pub severity: u64,
    /// Code.
    pub code: String,
    /// Message.
    pub message: String,
}

impl Diagnostic {
    /// To json.
    #[must_use]
    #[inline]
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

/// File uri.
#[must_use]
#[inline]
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
    let drive = text.as_bytes().get(1) == Some(&b':');
    for (i, byte) in text.bytes().enumerate() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                uri.push(byte as char);
            }
            b':' if drive && i == 1 => uri.push(':'),
            _ => {
                uri.push('%');
                uri.extend(
                    [byte >> 4_i32, byte & 0x0F]
                        .into_iter()
                        .filter_map(|nibble| char::from_digit(u32::from(nibble), 16))
                        .map(|digit| digit.to_ascii_uppercase()),
                );
            }
        }
    }
    uri
}

/// Exception headers.
#[must_use]
#[inline]
pub fn exception_headers(stderr: &str, limit: usize) -> Vec<String> {
    let mut headers: Vec<String> = Vec::new();
    for line in stderr.lines() {
        let line = line.trim_end();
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

/// Write message.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn write_message(out: &mut impl Write, message: &Value) -> std::io::Result<()> {
    let body = message.to_string();
    write!(out, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    out.flush()
}

/// Read message.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn read_message(input: &mut impl BufRead) -> std::io::Result<Option<Value>> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("Content-Length:") {
            length = value.trim().parse::<usize>().ok();
        } else if !line.to_ascii_lowercase().starts_with("content-type:") {
            let mut text = line.to_owned();
            for _ in 0_i32..3_i32 {
                let mut more = String::new();
                if input.read_line(&mut more).unwrap_or(0) == 0 {
                    break;
                }
                text.push_str(" | ");
                text.push_str(more.trim_end());
            }
            let mut end = text.len().min(400);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!(
                    "server wrote non-LSP output: {}",
                    text.get(..end).unwrap_or_default()
                ),
            ));
        }
    }
    let Some(length) = length else {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "message without Content-Length",
        ));
    };
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|error| Error::new(ErrorKind::InvalidData, error))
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
            file: file.to_path_buf(),
            line: item
                .pointer("/range/start/line")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                + 1,
            col: item
                .pointer("/range/start/character")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                + 1,
            severity: item["severity"].as_u64().unwrap_or(1),
            code: match &item["code"] {
                Value::String(code) => code.clone(),
                Value::Null => String::new(),
                other
                @ (Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => {
                    other.to_string()
                }
            },
            message: item["message"].as_str().unwrap_or("").to_owned(),
        })
        .collect()
}

/// Check.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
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
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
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
    });

    let started = Instant::now();
    let send = |out: &mut W, message: Value| {
        write_message(out, &message).map_err(|error| format!("write to server: {error}"))
    };
    let recv = |wait: Duration| -> Result<Option<Value>, String> {
        let left = options.timeout.saturating_sub(started.elapsed());
        match receiver.recv_timeout(wait.min(left)) {
            Ok(Ok(message)) => Ok(Some(message)),
            Ok(Err(error)) => Err(format!("read from server: {error}")),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err("server closed its output".to_owned()),
        }
    };
    let timed_out = || started.elapsed() >= options.timeout;

    send(
        &mut server_in,
        json!({"jsonrpc": "2.0", "id": 1_i32, "method": "initialize", "params": {
            "processId": process::id(),
            "rootUri": Value::Null,
            "capabilities": {
                "textDocument": {"publishDiagnostics": {}},
                "workspace": {"workspaceFolders": true},
            },
        }}),
    )?;
    loop {
        match recv(Duration::from_millis(100))? {
            Some(message)
                if message.get("id") == Some(&json!(1_i32)) && message.get("method").is_none() =>
            {
                if message.get("error").is_some() {
                    return Err(format!(
                        "initialize failed: {}",
                        message.get("error").unwrap_or(&Value::Null)
                    ));
                }
                break;
            }
            Some(message) => answer_request(&mut server_in, &message)?,
            None if timed_out() => return Err("timed out waiting for initialize".to_owned()),
            None => {}
        }
    }
    send(
        &mut server_in,
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
    )?;

    let mut by_uri = BTreeMap::new();
    for file in files {
        let text = fs::read_to_string(file)
            .map_err(|error| format!("read {}: {error}", file.display()))?;
        let uri = file_uri(file);
        by_uri.insert(uri.clone(), file.clone());
        send(
            &mut server_in,
            json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
                "textDocument": {
                    "uri": uri,
                    "languageId": options.language_id,
                    "version": 1_i32,
                    "text": text,
                },
            }}),
        )?;
    }

    let mut latest: BTreeMap<String, Vec<Diagnostic>> = BTreeMap::new();
    let mut last_publish = Instant::now();
    loop {
        let all_published = latest.len() == by_uri.len();
        if all_published && last_publish.elapsed() >= options.quiet {
            break;
        }
        if timed_out() {
            return Err(format!(
                "timed out: diagnostics published for {} of {} files",
                latest.len(),
                by_uri.len()
            ));
        }
        let Some(message) = recv(Duration::from_millis(50))? else {
            continue;
        };
        if message.get("method") == Some(&json!("textDocument/publishDiagnostics")) {
            let params = message.get("params").unwrap_or(&Value::Null);
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            if let Some(file) = by_uri.get(uri) {
                latest.insert(uri.to_owned(), diagnostics_from(file, params));
                last_publish = Instant::now();
            }
        } else {
            answer_request(&mut server_in, &message)?;
        }
    }

    drop(send(
        &mut server_in,
        json!({"jsonrpc": "2.0", "id": 2_i32, "method": "shutdown"}),
    ));
    drop(send(
        &mut server_in,
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ));
    Ok(latest.into_values().flatten().collect())
}

fn answer_request(out: &mut impl Write, message: &Value) -> Result<(), String> {
    if message.get("method").is_some() && message.get("id").is_some() {
        write_message(
            out,
            &json!({"jsonrpc": "2.0", "id": message["id"], "result": Value::Null}),
        )
        .map_err(|error| format!("write to server: {error}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
