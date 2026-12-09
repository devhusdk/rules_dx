//! The lsp crate.

use core::cell::RefCell;
use core::fmt;
use core::fmt::Display;
use core::fmt::Formatter;
use core::str;
use std::fs;
use std::io::{BufRead, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::ChildStdin;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// The max header bytes.
pub const MAX_HEADER_BYTES: usize = 0x0001_0000;

/// The max body bytes.
pub const MAX_BODY_BYTES: usize = 1 << 30i32;

const STDERR_KEEP_BYTES: usize = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
/// The error.
pub enum Error {
    /// The io case.
    Io(String),
    /// The malformed case.
    Malformed(String),
    /// The missing context case.
    MissingContext(String),
    /// The server case.
    Server(i64, String),
    /// The timeout case.
    Timeout(String),
    /// The transport case.
    Transport(String),
    /// The unavailable case.
    Unavailable(String),
}
impl Display for Error {
    #[inline]
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(detail) => write!(f, "lsp: unavailable server: {detail}"),
            Self::Transport(detail) => write!(f, "lsp: transport failed: {detail}"),
            Self::Malformed(detail) => write!(f, "lsp: malformed message: {detail}"),
            Self::Server(code, message) => {
                write!(f, "lsp: server error {code}: {message}")
            }
            Self::Timeout(what) => write!(f, "lsp: timed out waiting for {what}"),
            Self::MissingContext(detail) => {
                write!(f, "lsp: missing generated context: {detail}")
            }
            Self::Io(detail) => write!(f, "lsp: io failed: {detail}"),
        }
    }
}

impl core::error::Error for Error {}

#[derive(Debug)]
/// The session.
pub struct Session {
    child: Child,
    events: Receiver<Result<serde_json::Value, Error>>,
    log: RefCell<Vec<serde_json::Value>>,
    next_id: i64,
    stderr: Arc<StderrLog>,
    stdin: ChildStdin,
}

#[derive(Debug, Default)]
struct StderrLog {
    bytes: Mutex<Vec<u8>>,
    grew: Condvar,
}

impl Session {
    /// Implements drain.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn drain(&self) -> Result<(), Error> {
        loop {
            match self.events.try_recv() {
                Ok(Ok(message)) => self.log.borrow_mut().push(message),
                Ok(Err(err)) => return Err(err),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return Ok(()),
            }
        }
    }

    /// Implements from command.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn from_command(mut command: Command) -> Result<Self, Error> {
        let _unused3 = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|err| {
            Error::Unavailable(format!(
                "cannot start {}: {err}",
                command.get_program().to_string_lossy()
            ))
        })?;
        let piped = |what: &str| Error::Transport(format!("lsp child has no {what} pipe"));
        let stdin = child.stdin.take().ok_or_else(|| piped("stdin"))?;
        let stdout = child.stdout.take().ok_or_else(|| piped("stdout"))?;
        let mut stderr = child.stderr.take().ok_or_else(|| piped("stderr"))?;
        let stderr_log = Arc::new(StderrLog::default());
        let stderr_sink = Arc::clone(&stderr_log);
        let _unused4 = thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(read) = stderr.read(&mut chunk) {
                if read == 0 {
                    break;
                }
                let mut kept = stderr_sink
                    .bytes
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                kept.extend(chunk.iter().take(read));
                if kept.len() > STDERR_KEEP_BYTES {
                    let excess = kept.len() - STDERR_KEEP_BYTES;
                    let _unused5 = kept.drain(..excess);
                }
                drop(kept);
                stderr_sink.grew.notify_all();
            }
        });
        let (sender, events) = mpsc::channel();
        let _unused6 = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_message(&mut reader) {
                    Ok(message) => {
                        if sender.send(Ok(message)).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        drop(sender.send(Err(err)));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            child,
            events,
            log: RefCell::new(Vec::new()),
            next_id: 0,
            stderr: stderr_log,
            stdin,
        })
    }

    /// Implements initialize.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn initialize(
        &mut self,
        root_uri: &str,
        what: &str,
        deadline: Instant,
    ) -> Result<(), Error> {
        let id = self.request(
            "initialize",
            serde_json::json!({
                "processId": null,
                "rootUri": root_uri,
                "capabilities": {"experimental": {"serverStatusNotification": true}},
                "initializationOptions": null,
            }),
        )?;
        let response = self.wait_response(id, what, deadline)?;
        let _unused9 = ok_result(&response)?;
        self.notify("initialized", serde_json::json!({}))
    }

    /// Implements next event.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn next_event(&self, what: &str, deadline: Instant) -> Result<serde_json::Value, Error> {
        match self
            .events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            Ok(Ok(message)) => {
                self.log.borrow_mut().push(message.clone());
                Ok(message)
            }
            Ok(Err(err)) => Err(err),
            Err(RecvTimeoutError::Timeout) => Err(Error::Timeout(format!(
                "{what}; stderr: {}",
                self.stderr_tail()
            ))),
            Err(RecvTimeoutError::Disconnected) => {
                Err(Error::Transport("lsp reader stopped".to_owned()))
            }
        }
    }

    /// Implements notify.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn notify(&mut self, method: &str, params: serde_json::Value) -> Result<(), Error> {
        let message = serde_json::Value::Object(serde_json::Map::from_iter([
            ("jsonrpc".to_owned(), "2.0".into()),
            ("method".to_owned(), method.into()),
            ("params".to_owned(), params),
        ]));
        self.send(&message)
    }

    /// Implements publications.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn publications(&self, uri: &str) -> Result<Vec<serde_json::Value>, Error> {
        self.drain()?;
        Ok(self
            .log
            .borrow()
            .iter()
            .filter(|message| {
                message.get("method").and_then(serde_json::Value::as_str)
                    == Some("textDocument/publishDiagnostics")
                    && message
                        .pointer("/params/uri")
                        .and_then(serde_json::Value::as_str)
                        == Some(uri)
            })
            .filter_map(|message| message.get("params").cloned())
            .collect())
    }

    /// Implements request.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn request(&mut self, method: &str, params: serde_json::Value) -> Result<i64, Error> {
        self.next_id += 1;
        let id = self.next_id;
        let message = serde_json::Value::Object(serde_json::Map::from_iter([
            ("jsonrpc".to_owned(), "2.0".into()),
            ("id".to_owned(), id.into()),
            ("method".to_owned(), method.into()),
            ("params".to_owned(), params),
        ]));
        self.send(&message)?;
        Ok(id)
    }

    /// Implements send.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn send(&mut self, message: &serde_json::Value) -> Result<(), Error> {
        let bytes = encode(message)?;
        self.stdin
            .write_all(&bytes)
            .map_err(|err| Error::Transport(format!("cannot write lsp message: {err}")))?;
        self.stdin
            .flush()
            .map_err(|err| Error::Transport(format!("cannot flush lsp message: {err}")))
    }

    /// Implements shutdown.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn shutdown(mut self) -> Result<(), Error> {
        let id = self.request("shutdown", serde_json::Value::Null)?;
        let response =
            self.wait_response(id, "shutdown", Instant::now() + Duration::from_secs(15))?;
        let _unused10 = ok_result(&response)?;
        self.notify("exit", serde_json::Value::Null)?;
        match dx_test_wait::child_exits(&mut self.child, Duration::from_secs(15)) {
            Ok(_) => Ok(()),
            Err(error) => {
                drop(self.child.kill());
                drop(self.child.wait());
                Err(Error::Timeout(format!("lsp server exit: {error}")))
            }
        }
    }

    /// Implements spawn.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn spawn(binary: &Path, args: &[&str], vars: &[(String, String)]) -> Result<Self, Error> {
        let mut command = Command::new(binary);
        let _unused1 = command.args(args).env_clear();
        for (key, value) in vars {
            let _unused2 = command.env(key, value);
        }
        Self::from_command(command)
    }

    fn stderr_tail(&self) -> String {
        let bytes = self
            .stderr
            .bytes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        lines
            .iter()
            .skip(lines.len().saturating_sub(5))
            .copied()
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Implements wait diagnostics.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn wait_diagnostics(
        &self,
        uri: &str,
        what: &str,
        deadline: Instant,
    ) -> Result<serde_json::Value, Error> {
        loop {
            let message = self.next_event(what, deadline)?;
            if let Some(diagnostics) = diagnostics_for(&message, uri) {
                return Ok(diagnostics);
            }
        }
    }

    /// Implements wait publication.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn wait_publication(
        &self,
        uri: &str,
        want_nonempty: bool,
        what: &str,
        deadline: Instant,
    ) -> Result<serde_json::Value, Error> {
        let mut seen = 0;
        loop {
            let publications = self.publications(uri)?;
            for params in publications.iter().skip(seen) {
                let empty = params
                    .get("diagnostics")
                    .and_then(serde_json::Value::as_array)
                    .is_none_or(Vec::is_empty);
                if !want_nonempty || !empty {
                    return Ok(params.clone());
                }
            }
            seen = publications.len();
            let _unused7 = self.next_event(what, deadline)?;
        }
    }

    /// Implements wait quiescent.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn wait_quiescent(&self, what: &str, deadline: Instant) -> Result<(), Error> {
        self.drain()?;
        let latest = self.log.borrow().iter().rev().find_map(server_quiescent);
        if latest == Some(true) {
            return Ok(());
        }
        loop {
            if server_quiescent(&self.next_event(what, deadline)?) == Some(true) {
                return Ok(());
            }
        }
    }

    /// Implements wait response.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn wait_response(
        &self,
        id: i64,
        what: &str,
        deadline: Instant,
    ) -> Result<serde_json::Value, Error> {
        if let Some(found) = self
            .log
            .borrow()
            .iter()
            .find(|message| is_response_for(message, id))
        {
            return Ok(found.clone());
        }
        loop {
            let message = self.next_event(what, deadline)?;
            if is_response_for(&message, id) {
                return Ok(message);
            }
        }
    }

    /// Implements wait show message.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn wait_show_message(
        &self,
        needle: &str,
        what: &str,
        deadline: Instant,
    ) -> Result<serde_json::Value, Error> {
        let mut seen = 0;
        loop {
            self.drain()?;
            {
                let log = self.log.borrow();
                for message in log.iter().skip(seen) {
                    let is_show = message.get("method").and_then(serde_json::Value::as_str)
                        == Some("window/showMessage");
                    let text = message
                        .pointer("/params/message")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    if is_show && text.contains(needle) {
                        return Ok(message.clone());
                    }
                }
                seen = log.len();
            }
            let _unused8 = self.next_event(what, deadline)?;
        }
    }

    /// Implements wait stderr.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn wait_stderr(
        &self,
        needle: &str,
        what: &str,
        deadline: Instant,
    ) -> Result<String, Error> {
        self.drain()?;
        let mut kept = self
            .stderr
            .bytes
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        loop {
            let text = String::from_utf8_lossy(&kept).into_owned();
            if text.contains(needle) {
                drop(kept);
                self.drain()?;
                return Ok(text);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                drop(kept);
                return Err(Error::Timeout(format!(
                    "{what}; stderr: {}",
                    self.stderr_tail()
                )));
            }
            kept = self
                .stderr
                .grew
                .wait_timeout(kept, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for Session {
    #[inline]
    fn drop(&mut self) {
        drop(self.child.kill());
    }
}

/// Implements encode.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn encode(message: &serde_json::Value) -> Result<Vec<u8>, Error> {
    let body = serde_json::to_vec(message)
        .map_err(|err| Error::Malformed(format!("lsp message does not serialize: {err}")))?;
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(&body);
    Ok(out)
}

/// Implements header length.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn header_length(head: &[u8]) -> Result<usize, Error> {
    let fields = head
        .strip_suffix(b"\r\n\r\n")
        .ok_or_else(|| Error::Malformed("lsp headers lack the blank line".to_owned()))?;
    let text = str::from_utf8(fields)
        .map_err(|err| Error::Malformed(format!("lsp headers are not UTF-8: {err}")))?;
    for line in text.split("\r\n") {
        let (name, value) = line.split_once(':').unwrap_or((line, ""));
        if name.trim().eq_ignore_ascii_case("content-length") {
            return value.trim().parse::<usize>().map_err(|error| {
                Error::Malformed(format!(
                    "lsp content length is not a number: {}: {error}",
                    value.trim()
                ))
            });
        }
    }
    Err(Error::Malformed(
        "lsp headers carry no Content-Length".to_owned(),
    ))
}

/// Implements read message.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn read_message(reader: &mut impl BufRead) -> Result<serde_json::Value, Error> {
    let mut head: Vec<u8> = Vec::new();
    loop {
        if head.len() > MAX_HEADER_BYTES {
            return Err(Error::Malformed("lsp headers exceed 64 KiB".to_owned()));
        }
        let mut byte = [0u8; 1];
        reader
            .read_exact(&mut byte)
            .map_err(|err| Error::Malformed(format!("lsp stream ended inside headers: {err}")))?;
        head.extend_from_slice(&byte);
        if head.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let length = header_length(&head)?;
    if length > MAX_BODY_BYTES {
        return Err(Error::Malformed(format!(
            "lsp content length {length} exceeds 1 GiB"
        )));
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).map_err(|error| {
        Error::Malformed(format!(
            "lsp body truncated: expected {length} bytes: {error}"
        ))
    })?;
    serde_json::from_slice(&body)
        .map_err(|err| Error::Malformed(format!("lsp body is not JSON: {err}")))
}

#[must_use]
/// Implements is response for.
#[inline]
pub fn is_response_for(message: &serde_json::Value, id: i64) -> bool {
    message.get("id") == Some(&serde_json::json!(id)) && message.get("method").is_none()
}

/// Implements ok result.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn ok_result(message: &serde_json::Value) -> Result<serde_json::Value, Error> {
    if let Some(error) = message.get("error") {
        let code = error
            .get("code")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(-1);
        let text = error
            .get("message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown error");
        return Err(Error::Server(code, text.to_owned()));
    }
    Ok(message
        .get("result")
        .cloned()
        .unwrap_or(serde_json::Value::Null))
}

#[must_use]
/// Implements diagnostics for.
#[inline]
pub fn diagnostics_for(message: &serde_json::Value, uri: &str) -> Option<serde_json::Value> {
    if message.get("method")?.as_str()? != "textDocument/publishDiagnostics" {
        return None;
    }
    if message.pointer("/params/uri")?.as_str()? != uri {
        return None;
    }
    let diagnostics = message.pointer("/params/diagnostics")?;
    if diagnostics.as_array().is_none_or(Vec::is_empty) {
        return None;
    }
    Some(diagnostics.clone())
}

/// Implements require context.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn require_context(directory: &Path, name: &str) -> Result<PathBuf, Error> {
    let path = directory.join(name);
    if path.is_file() {
        Ok(path)
    } else {
        Err(Error::MissingContext(format!(
            "{} has no {name}",
            directory.display()
        )))
    }
}

/// Implements write text.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn write_text(path: &Path, text: &str) -> Result<(), Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| Error::Io(format!("create {}: {err}", parent.display())))?;
    }
    fs::write(path, text).map_err(|err| Error::Io(format!("write {}: {err}", path.display())))
}

#[must_use]
/// Implements file uri.
#[inline]
pub fn file_uri(path: &Path) -> String {
    assert!(path.is_absolute(), "lsp uri needs an absolute path");
    format!("file://{}", path.display())
}

#[must_use]
/// Implements offset to position.
#[inline]
pub fn offset_to_position(text: &str, offset: usize) -> Option<(u32, u32)> {
    let before = text.get(..offset)?;
    let line = u32::try_from(before.matches('\n').count()).unwrap_or(u32::MAX);
    let start = before.rfind('\n').map_or(0, |index| index + 1);
    Some((line, u32::try_from(offset - start).unwrap_or(u32::MAX)))
}

#[must_use]
/// Implements error code.
#[inline]
pub fn error_code(message: &serde_json::Value) -> Option<i64> {
    message.get("error")?.get("code")?.as_i64()
}

/// Implements position of.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn position_of(text: &str, needle: &str, occurrence: usize) -> Result<(u32, u32), Error> {
    let (offset, _) = text
        .match_indices(needle)
        .nth(occurrence)
        .ok_or_else(|| Error::Malformed(format!("{needle:?} occurrence {occurrence} not found")))?;
    offset_to_position(text, offset).ok_or_else(|| {
        Error::Malformed(format!(
            "{needle:?} occurrence {occurrence} is not on a char boundary"
        ))
    })
}

/// Implements location uri.
#[inline]
pub fn location_uri(result: &serde_json::Value) -> Option<String> {
    let first = result.as_array()?.first()?;
    first
        .get("uri")
        .or_else(|| first.get("targetUri"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

/// Implements scoped env.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn scoped_env(root: &Path) -> Result<Vec<(String, String)>, Error> {
    let home = root.join("home");
    let tmp = root.join("tmp");
    let bin = root.join("bin");
    for dir in [&home, &tmp, &bin] {
        fs::create_dir_all(dir)
            .map_err(|err| Error::Io(format!("create {}: {err}", dir.display())))?;
    }
    Ok(vec![
        ("PATH".to_owned(), bin.to_string_lossy().into_owned()),
        ("HOME".to_owned(), home.to_string_lossy().into_owned()),
        ("TMPDIR".to_owned(), tmp.to_string_lossy().into_owned()),
    ])
}

/// Implements definition uri.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn definition_uri(
    session: &mut Session,
    file_uri: &str,
    text: &str,
    needle: &str,
    what: &str,
    deadline: Instant,
) -> Result<serde_json::Value, Error> {
    let offset = text
        .find(needle)
        .ok_or_else(|| Error::Malformed(format!("fixture does not hold {needle}")))?;
    let (line, character) = offset_to_position(text, offset + 2)
        .ok_or_else(|| Error::Malformed(format!("{needle} is too short to point into")))?;
    let id = session.request(
        "textDocument/definition",
        serde_json::json!({
            "textDocument": {"uri": file_uri},
            "position": {"line": line, "character": character},
        }),
    )?;
    let response = session.wait_response(id, what, deadline)?;
    ok_result(&response)
}

/// Implements quiescent definition.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn quiescent_definition(
    session: &mut Session,
    file_uri: &str,
    text: &str,
    needle: &str,
    what: &str,
    deadline: Instant,
) -> Result<serde_json::Value, Error> {
    session.wait_quiescent(&format!("{what}: the server settling"), deadline)?;
    definition_uri(session, file_uri, text, needle, what, deadline)
}

fn server_quiescent(message: &serde_json::Value) -> Option<bool> {
    if message.get("method").and_then(serde_json::Value::as_str)
        != Some("experimental/serverStatus")
    {
        return None;
    }
    message
        .pointer("/params/quiescent")
        .and_then(serde_json::Value::as_bool)
}

/// Implements first location.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn first_location(result: &serde_json::Value, what: &str) -> Result<serde_json::Value, Error> {
    result
        .as_array()
        .and_then(|items| items.first())
        .cloned()
        .ok_or_else(|| Error::Malformed(format!("{what} resolves to no location, saw {result}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::iter;

    #[test]
    fn lsp_frame_round_trip() {
        let message = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 7u64,
            "method": "initialize",
            "params": {"rootUri": "file:///x"},
        });
        let bytes = encode(&message).expect("encode");
        let back = read_message(&mut &*bytes).expect("round trip decodes");
        assert_eq!(back, message);
    }

    #[test]
    fn lsp_frame_rejects_missing_length() {
        let bytes = b"Content-Type: application/json\r\n\r\n{}";
        let err = read_message(&mut &bytes[..]).expect_err("missing length must fail");
        assert!(matches!(err, Error::Malformed(_)), "unexpected {err}");
    }

    #[test]
    fn lsp_frame_rejects_truncated_body() {
        let bytes = b"Content-Length: 42\r\n\r\n{\"jsonrpc\":";
        let err = read_message(&mut &bytes[..]).expect_err("truncated body must fail");
        assert!(matches!(err, Error::Malformed(_)), "unexpected {err}");
    }

    #[test]
    fn lsp_frame_rejects_invalid_json() {
        let bytes = b"Content-Length: 7\r\n\r\nno json";
        let err = read_message(&mut &bytes[..]).expect_err("invalid json must fail");
        assert!(matches!(err, Error::Malformed(_)), "unexpected {err}");
    }

    #[test]
    fn lsp_frames_read_back_to_back() {
        let first = serde_json::json!({"id": 1u64});
        let second = serde_json::json!({"id": 2u64});
        let mut bytes = encode(&first).expect("encode");
        bytes.extend(encode(&second).expect("encode"));
        let mut reader = &*bytes;
        assert_eq!(read_message(&mut reader).expect("first"), first);
        assert_eq!(read_message(&mut reader).expect("second"), second);
    }

    #[test]
    fn lsp_frame_accepts_lowercase_header() {
        let bytes = b"content-length: 2\r\n\r\n{}";
        let back = read_message(&mut &bytes[..]).expect("lowercase header decodes");
        assert_eq!(back, serde_json::json!({}));
    }

    #[test]
    fn lsp_frame_rejects_non_numeric_length() {
        let bytes = b"Content-Length: abc\r\n\r\n{}";
        let err = read_message(&mut &bytes[..]).expect_err("bad length must fail");
        assert!(matches!(err, Error::Malformed(_)), "unexpected {err}");
    }

    #[test]
    fn lsp_frame_rejects_oversized_header() {
        let mut bytes = b"X-Pad: ".to_vec();
        bytes.extend(iter::repeat_n(b'a', 70 * 1024));
        bytes.extend_from_slice(b"\r\n\r\n");
        let err = read_message(&mut &*bytes).expect_err("oversized header must fail");
        assert!(matches!(err, Error::Malformed(_)), "unexpected {err}");
    }

    #[test]
    fn lsp_unavailable_server_reports_unavailable() {
        let missing = PathBuf::from("/nonexistent/dx-lsp-probe-server");
        let Err(err) = Session::spawn(&missing, &[], &[]) else {
            panic!("missing server must not start");
        };
        assert!(matches!(err, Error::Unavailable(_)), "unexpected {err}");
    }

    #[test]
    fn lsp_error_code_reads_error_responses() {
        let failed = serde_json::json!({"id": 7u64, "error": {"code": -32601i64, "message": "no"}});
        assert_eq!(error_code(&failed), Some(-32601));
        assert_eq!(
            error_code(&serde_json::json!({"id": 7u64, "result": []})),
            None
        );
    }

    #[test]
    fn lsp_position_of_counts_occurrences_across_lines() {
        let text = "ab\nxab\n";
        assert_eq!(position_of(text, "ab", 0), Ok((0, 0)));
        assert_eq!(position_of(text, "ab", 1), Ok((1, 1)));
    }

    #[test]
    fn lsp_location_uri_reads_both_shapes() {
        let plain = serde_json::json!([{"uri": "file:///a"}]);
        let linked = serde_json::json!([{"targetUri": "file:///b"}]);
        assert_eq!(location_uri(&plain).as_deref(), Some("file:///a"));
        assert_eq!(location_uri(&linked).as_deref(), Some("file:///b"));
        assert_eq!(location_uri(&serde_json::json!([])), None);
        assert_eq!(location_uri(&serde_json::Value::Null), None);
    }

    #[cfg(unix)]
    #[test]
    fn lsp_log_keeps_publications_and_stderr() {
        let publish = |diagnostics: serde_json::Value| {
            String::from_utf8(
                encode(&serde_json::json!({
                    "jsonrpc": "2.0",
                    "method": "textDocument/publishDiagnostics",
                    "params": {"uri": "file:///a", "diagnostics": diagnostics},
                }))
                .expect("encode"),
            )
            .expect("frame is utf8")
        };
        let script = format!(
            "printf '%s' '{}{}'; echo boom >&2; read -r _",
            publish(serde_json::json!([])),
            publish(serde_json::json!([{"message": "bad"}])),
        );
        let mut command = Command::new("/bin/sh");
        let _unused11 = command.args(["-c", &script]);
        let session = Session::from_command(command).expect("fake server starts");
        let soon = || Instant::now() + Duration::from_secs(10);
        let first = session
            .wait_publication("file:///a", false, "first", soon())
            .expect("first publication");
        assert_eq!(first["diagnostics"], serde_json::json!([]));
        let loaded = session
            .wait_publication("file:///a", true, "non-empty", soon())
            .expect("non-empty publication");
        assert_eq!(loaded["diagnostics"][0]["message"], "bad");
        let again = session
            .wait_publication("file:///a", false, "again", soon())
            .expect("log is searched first");
        assert_eq!(again, first);
        assert_eq!(session.publications("file:///a").expect("log").len(), 2);
        let _unused12 = session
            .wait_stderr("boom", "stderr", soon())
            .expect("stderr is kept");
        let err = session
            .wait_show_message("never", "show message", Instant::now())
            .expect_err("no message arrives");
        assert!(err.to_string().contains("boom"), "unexpected {err}");
    }
}
