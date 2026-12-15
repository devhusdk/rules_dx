use core::cell::RefCell;
use core::fmt;
use core::fmt::Display;
use core::fmt::Formatter;
use core::str;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::ChildStdin;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

pub const MAX_HEADER_BYTES: usize = 0x0001_0000;

pub const MAX_BODY_BYTES: usize = 1 << 30i32;

const STDERR_KEEP_BYTES: usize = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Io(String),
    Malformed(String),
    MissingContext(String),
    Server(i64, String),
    Timeout(String),
    Transport(String),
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

    #[inline]
    pub fn notify(&mut self, method: &str, params: serde_json::Value) -> Result<(), Error> {
        let message = serde_json::Value::Object(serde_json::Map::from_iter([
            ("jsonrpc".to_owned(), "2.0".into()),
            ("method".to_owned(), method.into()),
            ("params".to_owned(), params),
        ]));
        self.send(&message)
    }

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
                        .is_some_and(|published| same_file_uri(published, uri))
            })
            .filter_map(|message| message.get("params").cloned())
            .collect())
    }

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

    #[inline]
    pub fn wait_diagnostics(
        &self,
        uri: &str,
        what: &str,
        deadline: Instant,
    ) -> Result<serde_json::Value, Error> {
        let mut seen = 0;
        loop {
            self.drain()?;
            {
                let log = self.log.borrow();
                if let Some(diagnostics) = log
                    .iter()
                    .skip(seen)
                    .find_map(|message| diagnostics_for(message, uri))
                {
                    return Ok(diagnostics);
                }
                seen = log.len();
            }
            let _unused13 = self.next_event(what, deadline)?;
        }
    }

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

#[inline]
pub fn encode(message: &serde_json::Value) -> Result<Vec<u8>, Error> {
    let body = serde_json::to_vec(message)
        .map_err(|err| Error::Malformed(format!("lsp message does not serialize: {err}")))?;
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(&body);
    Ok(out)
}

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
#[inline]
pub fn is_response_for(message: &serde_json::Value, id: i64) -> bool {
    message.get("id") == Some(&serde_json::json!(id)) && message.get("method").is_none()
}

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
#[inline]
pub fn diagnostics_for(message: &serde_json::Value, uri: &str) -> Option<serde_json::Value> {
    if message.get("method")?.as_str()? != "textDocument/publishDiagnostics" {
        return None;
    }
    if !same_file_uri(message.pointer("/params/uri")?.as_str()?, uri) {
        return None;
    }
    let diagnostics = message.pointer("/params/diagnostics")?;
    if diagnostics.as_array().is_none_or(Vec::is_empty) {
        return None;
    }
    Some(diagnostics.clone())
}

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

#[inline]
pub fn write_text(path: &Path, text: &str) -> Result<(), Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| Error::Io(format!("create {}: {err}", parent.display())))?;
    }
    fs::write(path, text).map_err(|err| Error::Io(format!("write {}: {err}", path.display())))
}

#[must_use]
#[inline]
pub fn file_uri(path: &Path) -> String {
    dx_path_core::uri(path).unwrap_or_else(|err| panic!("lsp uri: {err}"))
}

#[must_use]
#[inline]
pub fn same_file_uri(left: &str, right: &str) -> bool {
    match (
        dx_path_core::uri_to_path(left),
        dx_path_core::uri_to_path(right),
    ) {
        (Ok(left_path), Ok(right_path)) => left_path == right_path,
        _ => left == right,
    }
}

#[inline]
pub fn real_path(path: &Path) -> Result<PathBuf, Error> {
    let real = fs::canonicalize(path)
        .map_err(|err| Error::Io(format!("resolve {}: {err}", path.display())))?;
    Ok(dx_path_core::without_verbatim(&real))
}

#[must_use]
#[inline]
pub fn offset_to_position(text: &str, offset: usize) -> Option<(u32, u32)> {
    let before = text.get(..offset)?;
    let line = u32::try_from(before.matches('\n').count()).unwrap_or(u32::MAX);
    let start = before.rfind('\n').map_or(0, |index| index + 1);
    Some((line, u32::try_from(offset - start).unwrap_or(u32::MAX)))
}

#[must_use]
#[inline]
pub fn error_code(message: &serde_json::Value) -> Option<i64> {
    message.get("error")?.get("code")?.as_i64()
}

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

#[inline]
pub fn location_uri(result: &serde_json::Value) -> Option<String> {
    let first = result.as_array()?.first()?;
    first
        .get("uri")
        .or_else(|| first.get("targetUri"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

const HOST_ENV_KEPT: [&str; 3] = ["SYSTEMDRIVE", "SYSTEMROOT", "WINDIR"];

#[inline]
pub fn scoped_env(root: &Path) -> Result<Vec<(String, String)>, Error> {
    let home = root.join("home");
    let roaming = home.join("AppData").join("Roaming");
    let local = home.join("AppData").join("Local");
    let tmp = root.join("tmp");
    let bin = root.join("bin");
    for dir in [&roaming, &local, &tmp, &bin] {
        fs::create_dir_all(dir)
            .map_err(|err| Error::Io(format!("create {}: {err}", dir.display())))?;
    }
    let mut vars: Vec<(String, String)> = [
        ("PATH", &bin),
        ("HOME", &home),
        ("USERPROFILE", &home),
        ("APPDATA", &roaming),
        ("LOCALAPPDATA", &local),
        ("TMPDIR", &tmp),
        ("TEMP", &tmp),
        ("TMP", &tmp),
    ]
    .into_iter()
    .map(|(name, dir)| (name.to_owned(), dir.to_string_lossy().into_owned()))
    .collect();
    vars.extend(HOST_ENV_KEPT.into_iter().filter_map(|name| {
        env::var_os(name).map(|value| (name.to_owned(), value.to_string_lossy().into_owned()))
    }));
    Ok(vars)
}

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

    #[test]
    fn lsp_file_uri_spells_host_paths_the_way_servers_read_them() {
        let cases: &[(&str, &str)] = if cfg!(windows) {
            &[
                (r"C:\a b\c.rs", "file:///C:/a%20b/c.rs"),
                ("C:/tmp/sub\\x#y.rs", "file:///C:/tmp/sub/x%23y.rs"),
                (r"\\?\C:\a\c.rs", "file:///C:/a/c.rs"),
                (r"\\srv\share\c.rs", "file://srv/share/c.rs"),
            ]
        } else {
            &[
                ("/a b/c.rs", "file:///a%20b/c.rs"),
                ("/tmp/x#y.rs", "file:///tmp/x%23y.rs"),
            ]
        };
        for &(path, want) in cases {
            assert_eq!(file_uri(Path::new(path)), want, "{path}");
        }
    }

    #[test]
    fn lsp_same_file_uri_reads_past_escapes_and_drive_case() {
        let path = env::temp_dir().join("a+b c.rs");
        let uri = file_uri(&path);
        let escaped = uri.replace('+', "%2B");
        assert_ne!(uri, escaped);
        assert!(same_file_uri(&uri, &escaped), "{uri} vs {escaped}");
        assert!(!same_file_uri(
            &uri,
            &file_uri(&env::temp_dir().join("a.rs"))
        ));
        assert_eq!(
            same_file_uri("file:///c:/x.rs", "file:///C:/x.rs"),
            cfg!(windows)
        );
        assert!(same_file_uri("untitled:a", "untitled:a"));
        assert!(!same_file_uri("untitled:a", "untitled:b"));
    }

    #[test]
    fn lsp_scoped_env_keeps_every_home_and_temp_inside_the_root() {
        let scratch = dx_test_scratch::tempdir("lsp-scoped-env");
        let root = scratch.path();
        let vars = scoped_env(root).expect("scoped env");
        for name in [
            "PATH",
            "HOME",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "TMPDIR",
            "TEMP",
            "TMP",
        ] {
            let (_, value) = vars
                .iter()
                .find(|(key, _)| key == name)
                .unwrap_or_else(|| panic!("{name} is unset: {vars:?}"));
            let dir = Path::new(value);
            assert!(dir.starts_with(root), "{name}={value}");
            assert!(dir.is_dir(), "{name}={value}");
        }
        assert_eq!(
            vars.iter().any(|(key, _)| key == "SYSTEMROOT"),
            env::var_os("SYSTEMROOT").is_some()
        );
    }

    #[test]
    fn lsp_real_path_resolves_to_a_plain_absolute_path() {
        let scratch = dx_test_scratch::tempdir("lsp-real-path");
        let real = real_path(&scratch.path().join(".")).expect("real path");
        assert!(real.is_absolute() && real.is_dir(), "{}", real.display());
        assert!(
            !real.to_string_lossy().starts_with(r"\\?\"),
            "{}",
            real.display()
        );
        assert_eq!(real_path(&real).expect("real path again"), real);
        let missing = real_path(&scratch.path().join("missing")).expect_err("missing path");
        assert!(matches!(missing, Error::Io(_)), "unexpected {missing}");
    }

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
        let frames = format!(
            "{}{}",
            publish(serde_json::json!([])),
            publish(serde_json::json!([{"message": "bad"}])),
        );
        let mut command = Command::new(dx_testing::process_probe());
        let _unused11 = command.args([
            format!("--stdout-text={frames}"),
            "--stderr-text=boom\n".to_owned(),
            "--sleep-ms=600000".to_owned(),
        ]);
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
        let logged = session
            .wait_diagnostics("file:///a", "logged diagnostics", Instant::now())
            .expect("diagnostics already in the log are found");
        assert_eq!(logged, loaded["diagnostics"]);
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
