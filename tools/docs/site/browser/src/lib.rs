use core::error::Error;
use core::fmt::{self, Write as _};
use core::num::ParseIntError;
use core::time::Duration;
use std::fs::{self, File};
use std::io::{self, BufReader, Read as _, Write as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use dx_atomic_fs::path_io::{self, PathIoError};
use serde_json::{Value, json};

const ACTIVE_PORT_FILE: &str = "MarionetteActivePort";
const LAUNCH_ATTEMPTS: u32 = 3;
const LOG_TAIL_LINES: usize = 40;
const MISSING_LIBRARY_MARK: &str = ": cannot open shared object file";
const RECHECK_EVERY: Duration = Duration::from_millis(50);
// Why: an expired wait still asks the page why it failed, and that answer needs a moment to arrive.
const REPLY_GRACE: Duration = Duration::from_secs(2);
const STDERR_CLOSED: &str = "stderr.closed";
const WAIT_SLICE: Duration = Duration::from_secs(20);

#[derive(Debug)]
#[non_exhaustive]
pub enum BrowserError {
    ArmSocket(io::Error),
    Exited {
        report: String,
        status: ExitStatus,
    },
    Failed {
        command: String,
        error: Value,
    },
    FrameByte {
        byte: u8,
    },
    FrameLength {
        digits: String,
        source: ParseIntError,
    },
    NeverLoaded {
        url: String,
    },
    NeverResized {
        height: u64,
        width: u64,
    },
    NoControlPort {
        last: io::Error,
        tail: String,
    },
    NoReply {
        command: String,
    },
    OpenLog(io::Error),
    ParseReply {
        command: String,
        source: serde_json::Error,
    },
    Profile(PathIoError),
    ReadReply(io::Error),
    Send {
        command: String,
        source: io::Error,
    },
    Spawn {
        firefox: PathBuf,
        source: io::Error,
    },
}

enum Launch {
    Fatal(BrowserError),
    Retry(BrowserError),
}

#[derive(Debug)]
pub struct Browser {
    child: Child,
    deadline: Instant,
    next_id: u64,
    port: u16,
    profile: PathBuf,
    stream: BufReader<TcpStream>,
}

#[derive(Default)]
struct Frame {
    body: Vec<u8>,
    digits: String,
    length: Option<usize>,
}

impl fmt::Display for BrowserError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Profile(ref error) => write!(f, "browser: {error}"),
            Self::OpenLog(ref error) => {
                write!(f, "browser: cannot open the browser log: {error}")
            }
            Self::Spawn {
                ref firefox,
                ref source,
            } => {
                write!(f, "browser: cannot run '{}': {source}", firefox.display())
            }
            Self::Exited {
                ref report,
                ref status,
            } => write!(
                f,
                "browser: Firefox exited with {status} before opening its control port\n{report}"
            ),
            Self::NoControlPort { ref last, ref tail } => write!(
                f,
                "browser: Firefox opened no control port ({last})\n{tail}"
            ),
            Self::ArmSocket(ref error) => {
                write!(f, "browser: cannot arm the control socket: {error}")
            }
            Self::Send {
                ref command,
                ref source,
            } => write!(f, "browser: cannot send {command}: {source}"),
            Self::NoReply { ref command } => write!(f, "browser: {command} got no reply"),
            Self::ParseReply {
                ref command,
                ref source,
            } => {
                write!(f, "browser: cannot parse a reply to {command}: {source}")
            }
            Self::Failed {
                ref command,
                ref error,
            } => write!(f, "browser: {command} failed: {error}"),
            Self::ReadReply(ref error) => write!(f, "browser: cannot read a reply: {error}"),
            Self::FrameLength {
                ref digits,
                ref source,
            } => {
                write!(
                    f,
                    "browser: cannot read a frame length '{digits}': {source}"
                )
            }
            Self::FrameByte { byte } => write!(
                f,
                "browser: frame length holds the byte '{}'",
                char::from(byte).escape_default()
            ),
            Self::NeverLoaded { ref url } => {
                write!(f, "browser: '{url}' never finished loading")
            }
            Self::NeverResized { height, width } => {
                write!(f, "browser: the window never reached {width}x{height}")
            }
        }
    }
}

impl Error for BrowserError {
    #[inline]
    fn description(&self) -> &'static str {
        "browser error"
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::ArmSocket(ref source)
            | Self::OpenLog(ref source)
            | Self::ReadReply(ref source)
            | Self::Spawn { ref source, .. }
            | Self::Send { ref source, .. } => Some(source),
            Self::Profile(ref error) => Some(error),
            Self::ParseReply { ref source, .. } => Some(source),
            Self::FrameLength { ref source, .. } => Some(source),
            Self::NoControlPort { ref last, .. } => Some(last),
            Self::Exited { .. }
            | Self::Failed { .. }
            | Self::FrameByte { .. }
            | Self::NeverLoaded { .. }
            | Self::NeverResized { .. }
            | Self::NoReply { .. } => None,
        }
    }
}

impl Browser {
    fn attempt(
        firefox: &Path,
        profile: &Path,
        attempt: u32,
        deadline: Instant,
    ) -> Result<Self, Launch> {
        let home = profile.join(format!("attempt-{attempt}"));
        dx_atomic_fs::discard_dir(&home);
        let profile_error = |error| Launch::Fatal(BrowserError::Profile(error));
        path_io::create_dir_all(&home).map_err(profile_error)?;
        path_io::write_scratch(
            &home.join("user.js"),
            b"user_pref(\"marionette.port\", 0);\n",
        )
        .map_err(profile_error)?;
        let user_home = profile.join(format!("user-home-{attempt}"));
        path_io::create_dir_all(&user_home).map_err(profile_error)?;
        let log = home.join("browser.log");
        let mut log_file =
            File::create(&log).map_err(|error| Launch::Fatal(BrowserError::OpenLog(error)))?;
        let mut child = Command::new(firefox)
            .arg("--headless")
            .arg("--marionette")
            .arg("--no-remote")
            .arg("--profile")
            .arg(&home)
            .arg("about:blank")
            .env("CFFIXED_USER_HOME", &user_home)
            .env("HOME", &user_home)
            .env("MOZ_HEADLESS", "1")
            .env("MOZ_DISABLE_CONTENT_SANDBOX", "1")
            .env_remove("DISPLAY")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| {
                Launch::Fatal(BrowserError::Spawn {
                    firefox: firefox.to_path_buf(),
                    source,
                })
            })?;
        let stderr_pipe = child.stderr.take();
        let closed = home.join(STDERR_CLOSED);
        drop(thread::spawn(move || {
            if let Some(mut pipe) = stderr_pipe {
                drop(io::copy(&mut pipe, &mut log_file));
            }
            dx_atomic_fs::write_hint(&closed, b"");
        }));
        let control = match wait_for_control(&mut child, &home, &log, deadline) {
            Ok(control) => control,
            Err(error) => {
                drop(child.kill());
                drop(child.wait());
                return Err(error);
            }
        };
        let (stream, port) = control;
        let mut browser = Self {
            child,
            deadline,
            next_id: 0,
            port,
            profile: profile.to_path_buf(),
            stream: BufReader::new(stream),
        };
        if let Err(error) = browser.call("WebDriver:NewSession", json!({ "capabilities": {} })) {
            drop(browser);
            return Err(Launch::Retry(error));
        }
        Ok(browser)
    }

    fn call(&mut self, name: &str, params: Value) -> Result<Value, BrowserError> {
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        let message = Value::Array(vec![
            Value::from(0u64),
            Value::from(id),
            Value::from(name),
            params,
        ])
        .to_string();
        let framed = format!("{}:{message}", message.len());
        let limit = self.time_left().saturating_add(REPLY_GRACE);
        let stream = self.stream.get_mut();
        stream
            .set_read_timeout(Some(limit))
            .map_err(BrowserError::ArmSocket)?;
        stream
            .write_all(framed.as_bytes())
            .and_then(|()| stream.flush())
            .map_err(|source| BrowserError::Send {
                command: name.to_owned(),
                source,
            })?;
        loop {
            let Some(text) = self.read_frame()? else {
                return Err(BrowserError::NoReply {
                    command: name.to_owned(),
                });
            };
            let reply: Value =
                serde_json::from_str(&text).map_err(|source| BrowserError::ParseReply {
                    command: name.to_owned(),
                    source,
                })?;
            let Some(parts) = reply.as_array() else {
                continue;
            };
            let (Some(kind), Some(reply_id), Some(failure), Some(result)) =
                (parts.first(), parts.get(1), parts.get(2), parts.get(3))
            else {
                continue;
            };
            if kind.as_u64() != Some(1) || reply_id.as_u64() != Some(id) {
                continue;
            }
            if !failure.is_null() {
                return Err(BrowserError::Failed {
                    command: name.to_owned(),
                    error: failure.clone(),
                });
            }
            return Ok(result.clone());
        }
    }

    #[inline]
    pub fn count(&mut self, source: &str) -> Result<u64, BrowserError> {
        Ok(self.script(source)?.as_u64().unwrap_or_default())
    }

    #[inline]
    pub fn navigate(&mut self, url: &str) -> Result<(), BrowserError> {
        drop(self.call("WebDriver:Navigate", json!({ "url": url }))?);
        let loaded = format!(
            "return document.readyState === 'complete' && window.location.href === {};",
            serde_json::to_string(url).unwrap_or_else(|_| "\"\"".to_owned())
        );
        if !wait_for(self, &loaded)? {
            return Err(BrowserError::NeverLoaded {
                url: url.to_owned(),
            });
        }
        Ok(())
    }

    #[inline]
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port
    }

    #[inline]
    pub fn press(&mut self, key: &str) -> Result<(), BrowserError> {
        let actions = json!({
            "actions": [{
                "type": "key",
                "id": "kb",
                "actions": [
                    { "type": "keyDown", "value": key },
                    { "type": "keyUp", "value": key },
                ],
            }],
        });
        drop(self.call("WebDriver:PerformActions", actions)?);
        Ok(())
    }

    fn read_frame(&mut self) -> Result<Option<String>, BrowserError> {
        let mut reader = Frame::default();
        loop {
            let mut byte = 0u8;
            let read = self
                .stream
                .read(core::slice::from_mut(&mut byte))
                .map_err(BrowserError::ReadReply)?;
            if read == 0 {
                return Ok(None);
            }
            if let Some(frame) = reader.push(byte)? {
                return Ok(Some(frame));
            }
        }
    }

    #[inline]
    pub fn script(&mut self, source: &str) -> Result<Value, BrowserError> {
        let value = self.call(
            "WebDriver:ExecuteScript",
            json!({ "script": source, "args": [] }),
        )?;
        Ok(value.get("value").cloned().unwrap_or(Value::Null))
    }

    #[inline]
    pub fn set_viewport(&mut self, width: u64, height: u64) -> Result<(), BrowserError> {
        let rect = self.call(
            "WebDriver:SetWindowRect",
            json!({ "x": 0u64, "y": 0u64, "width": width, "height": height }),
        )?;
        let actual_width = rect.get("width").and_then(Value::as_u64).unwrap_or(width);
        let actual_height = rect.get("height").and_then(Value::as_u64).unwrap_or(height);
        let resized = format!(
            "return window.outerWidth === {actual_width} && window.outerHeight === {actual_height};"
        );
        if !wait_for(self, &resized)? {
            return Err(BrowserError::NeverResized {
                height: actual_height,
                width: actual_width,
            });
        }
        Ok(())
    }

    #[inline]
    pub fn start(firefox: &Path, profile: &Path, limit: Duration) -> Result<Self, BrowserError> {
        let deadline = Instant::now()
            .checked_add(limit)
            .unwrap_or_else(Instant::now);
        let mut attempt = 0;
        loop {
            match Self::attempt(firefox, profile, attempt, deadline) {
                Ok(browser) => return Ok(browser),
                Err(Launch::Fatal(error)) => return Err(error),
                Err(Launch::Retry(error)) => {
                    attempt = attempt.saturating_add(1);
                    if attempt == LAUNCH_ATTEMPTS || Instant::now() >= deadline {
                        return Err(error);
                    }
                }
            }
        }
    }

    #[inline]
    pub fn text(&mut self, source: &str) -> Result<String, BrowserError> {
        Ok(self.script(source)?.as_str().unwrap_or_default().to_owned())
    }

    fn time_left(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    #[inline]
    pub fn truthy(&mut self, source: &str) -> Result<bool, BrowserError> {
        Ok(match self.script(source)? {
            Value::Null => false,
            Value::Bool(yes) => yes,
            Value::Number(number) => number.as_f64().is_some_and(|value| value != 0.0f64),
            Value::String(text) => !text.is_empty() && text != "false",
            Value::Array(items) => !items.is_empty(),
            Value::Object(fields) => !fields.is_empty(),
        })
    }

    fn until_frame(&mut self, source: &str, slice: Duration) -> Result<Value, BrowserError> {
        self.call(
            "WebDriver:ExecuteAsyncScript",
            json!({ "script": frame_wait_script(source, slice), "args": [] }),
        )
    }
}

impl Drop for Browser {
    #[inline]
    fn drop(&mut self) {
        drop(self.child.kill());
        drop(self.child.wait());
        dx_atomic_fs::discard_dir(&self.profile);
    }
}

impl Frame {
    fn push(&mut self, byte: u8) -> Result<Option<String>, BrowserError> {
        if self.length.is_none() {
            if byte == b':' {
                self.length = Some(self.digits.parse::<usize>().map_err(|source| {
                    BrowserError::FrameLength {
                        digits: self.digits.clone(),
                        source,
                    }
                })?);
                self.digits.clear();
                if self.length == Some(0) {
                    self.length = None;
                    return Ok(Some(String::new()));
                }
            } else if byte.is_ascii_digit() {
                self.digits.push(char::from(byte));
            } else {
                return Err(BrowserError::FrameByte { byte });
            }
        } else {
            self.body.push(byte);
            if self.body.len() == self.length.unwrap_or_default() {
                let body = String::from_utf8_lossy(&self.body).into_owned();
                self.length = None;
                self.body.clear();
                return Ok(Some(body));
            }
        }
        Ok(None)
    }
}

#[inline]
#[must_use]
pub fn firefox_executable(root: &Path) -> String {
    let browser = root.join("extracted/firefox/firefox");
    if browser.is_file() {
        return browser.to_string_lossy().into_owned();
    }
    String::new()
}

fn wait_for_control(
    child: &mut Child,
    home: &Path,
    log: &Path,
    deadline: Instant,
) -> Result<(TcpStream, u16), Launch> {
    use notify::Watcher as _;
    let closed = home.join(STDERR_CLOSED);
    let (wake, woken) = mpsc::channel::<notify::Result<notify::Event>>();
    // Why: events only make the wait end sooner. A busy host can be out of watches, and that may not fail a launch.
    let _watcher = notify::recommended_watcher(wake).and_then(|mut watcher| {
        watcher
            .watch(home, notify::RecursiveMode::NonRecursive)
            .map(|()| watcher)
    });
    loop {
        let mut exited = child.try_wait().ok().flatten();
        if exited.is_none() && closed.exists() {
            exited = child.wait().ok();
        }
        if let Some(status) = exited {
            await_stderr_closed(&closed, &woken, deadline);
            return Err(Launch::Fatal(BrowserError::Exited {
                report: format!("{}{}", missing_libraries(log), log_tail(log)),
                status,
            }));
        }
        let connected = active_port(home)
            .and_then(|port| TcpStream::connect(("127.0.0.1", port)).map(|stream| (stream, port)));
        let failure = match connected {
            Ok((stream, port)) => {
                drop(stream.set_nodelay(true));
                return Ok((stream, port));
            }
            Err(error) => error,
        };
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Launch::Retry(BrowserError::NoControlPort {
                last: failure,
                tail: log_tail(log),
            }));
        }
        pause(&woken, left);
    }
}

fn await_stderr_closed(
    closed: &Path,
    woken: &mpsc::Receiver<notify::Result<notify::Event>>,
    deadline: Instant,
) {
    while !closed.exists() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        pause(woken, left);
    }
}

fn pause(woken: &mpsc::Receiver<notify::Result<notify::Event>>, left: Duration) {
    let pause = left.min(RECHECK_EVERY);
    if matches!(
        woken.recv_timeout(pause),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ) {
        thread::sleep(pause);
    }
}

fn active_port(home: &Path) -> io::Result<u16> {
    let text = fs::read_to_string(home.join(ACTIVE_PORT_FILE))?;
    text.trim()
        .parse()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn missing_libraries(log: &Path) -> String {
    let text = fs::read_to_string(log).unwrap_or_default();
    let mut libraries: Vec<&str> = Vec::new();
    for line in text.lines() {
        let Some((end, _)) = line.split_once(MISSING_LIBRARY_MARK) else {
            continue;
        };
        let name = end.rsplit(": ").next().unwrap_or("").trim();
        if !name.is_empty() && !name.contains(char::is_whitespace) && !libraries.contains(&name) {
            libraries.push(name);
        }
    }
    let mut report = String::new();
    for name in libraries {
        writeln!(
            report,
            "browser: missing shared library {name} (install the system package that provides it)"
        )
        .unwrap_or_default();
    }
    report
}

fn log_tail(log: &Path) -> String {
    let text = fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines
        .iter()
        .skip(lines.len().saturating_sub(LOG_TAIL_LINES))
        .copied()
        .collect::<Vec<_>>()
        .join("\n")
}

#[inline]
pub fn wait_for(browser: &mut Browser, source: &str) -> Result<bool, BrowserError> {
    loop {
        if browser.truthy(source)? {
            return Ok(true);
        }
        let slice = browser.time_left().min(WAIT_SLICE);
        if slice.is_zero() {
            return Ok(false);
        }
        match browser.until_frame(source, slice) {
            Ok(_) | Err(BrowserError::Failed { .. }) => {}
            Err(error) => return Err(error),
        }
    }
}

fn frame_wait_script(source: &str, slice: Duration) -> String {
    format!(
        "const done = arguments[arguments.length - 1];\n\
         const met = () => {{ {source}\n}};\n\
         let over = false;\n\
         const stop = setTimeout(() => {{ over = true; done(false); }}, {});\n\
         const tick = () => {{\n\
         if (over) {{ return; }}\n\
         let yes = true;\n\
         try {{ yes = Boolean(met()); }} catch (error) {{}}\n\
         if (yes) {{ over = true; clearTimeout(stop); done(true); }} else {{ requestAnimationFrame(tick); }}\n\
         }};\n\
         requestAnimationFrame(tick);",
        slice.as_millis()
    )
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
