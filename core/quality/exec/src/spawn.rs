#[cfg(unix)]
#[path = "tree_unix.rs"]
mod tree;
#[cfg(windows)]
#[path = "tree_windows.rs"]
mod tree;

use core::time::Duration;
use std::ffi::OsString;
use std::io::{self, Read, Write as _};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::{RwLock, mpsc};
use std::thread::{self, JoinHandle};

pub(crate) use tree::shell_signal;

pub const TIMEOUT: Duration = Duration::from_secs(120);

const IDLE_SHARE: u32 = 1000;

const LAST_LINES: usize = 20;

const MOST_LIMITS: u32 = 5;

static FORK_GATE: RwLock<()> = RwLock::new(());

#[derive(Debug)]
pub struct Output {
    pub exit: Result<i32, String>,
    pub stderr: Vec<u8>,
    pub stdout: Vec<u8>,
}

#[inline]
pub fn write_executable(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let _gate = FORK_GATE
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut options = std::fs::OpenOptions::new();
    let _mode = options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        let _unix = options.mode(0o755);
    }
    let mut file = options.open(path)?;
    io::Write::write_all(&mut file, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        file.set_permissions(std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> JoinHandle<io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut source) = pipe {
            let _read = source.read_to_end(&mut bytes)?;
        }
        Ok(bytes)
    })
}

#[inline]
pub fn within<T>(
    finished: &mpsc::Receiver<T>,
    limit: Duration,
    cpu_time: &dyn Fn() -> io::Result<Duration>,
) -> io::Result<T> {
    let started = cpu_time()?;
    let mut seen = started;
    let mut waited = Duration::ZERO;
    for _ in 0..MOST_LIMITS {
        match finished.recv_timeout(limit) {
            Ok(result) => return Ok(result),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "tool ended without a result",
                ));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => waited = waited.saturating_add(limit),
        }
        let now = cpu_time()
            .map_err(|err| timed_out(waited, &format!("; its CPU time is unknown: {err}")))?;
        let idle = now.saturating_sub(seen) < limit / IDLE_SHARE;
        if idle || now.saturating_sub(started) >= limit {
            break;
        }
        seen = now;
    }
    Err(timed_out(waited, ""))
}

fn timed_out(waited: Duration, detail: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        format!("tool timed out after {}s{detail}", waited.as_secs()),
    )
}

#[inline]
#[must_use]
pub fn unended(tool: io::Result<()>, err: &io::Error) -> io::Error {
    let left = format!("the tool's processes did not end: {err}");
    match tool {
        Ok(()) => io::Error::new(err.kind(), left),
        Err(first) => io::Error::new(first.kind(), format!("{first}; {left}")),
    }
}

fn last_output(err: io::Error, streams: [&[u8]; 2]) -> io::Error {
    let text: Vec<_> = streams
        .iter()
        .map(|bytes| String::from_utf8_lossy(bytes))
        .collect();
    let lines: Vec<&str> = text
        .iter()
        .flat_map(|stream| stream.lines())
        .filter(|line| !line.trim().is_empty())
        .collect();
    let kept = lines.split_at(lines.len().saturating_sub(LAST_LINES)).1;
    if kept.is_empty() {
        return err;
    }
    io::Error::new(
        err.kind(),
        format!("{err}; last output:\n{}", kept.join("\n")),
    )
}

fn joined<T>(handle: JoinHandle<io::Result<T>>) -> io::Result<T> {
    handle
        .join()
        .map_err(|_panicked| io::Error::other("a spawn helper thread panicked"))?
}

fn signal(status: ExitStatus) -> String {
    status.to_string().replacen("signal: ", "signal ", 1)
}

#[derive(Debug)]
pub struct Service {
    child: Child,
    tree: tree::Tree,
}

impl Service {
    #[inline]
    pub fn cpu_time(&self) -> io::Result<Duration> {
        self.tree.cpu_time()
    }
}

impl Drop for Service {
    #[inline]
    fn drop(&mut self) {
        let ended = self.tree.end().and_then(|()| self.child.wait().map(drop));
        if let Err(err) = ended {
            drop(writeln!(io::stderr(), "a tool server did not end: {err}"));
        }
    }
}

#[inline]
pub fn start(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<(Service, ChildStdin, ChildStdout)> {
    let mut command = configured(argv, cwd, env)?;
    let _piped = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    let (mut child, tree) = launched(&mut command)?;
    let pipes = child.stdin.take().zip(child.stdout.take());
    let service = Service { child, tree };
    let (stdin, stdout) = pipes.ok_or_else(|| io::Error::other("the tool server has no pipes"))?;
    Ok((service, stdin, stdout))
}

fn configured(argv: &[OsString], cwd: &Path, env: &[(OsString, OsString)]) -> io::Result<Command> {
    let Some((program, rest)) = argv.split_first() else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty argv"));
    };
    let mut command = Command::new(program);
    let _configured = command
        .args(rest)
        .current_dir(cwd)
        .env_clear()
        .envs(env.iter().map(|pair| (&pair.0, &pair.1)));
    Ok(command)
}

fn launched(command: &mut Command) -> io::Result<(Child, tree::Tree)> {
    let _gate = FORK_GATE
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    tree::Tree::spawn(command)
}

#[inline]
pub fn run(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
    timeout: Duration,
) -> io::Result<Output> {
    run_until(argv, cwd, env, |finished, cpu_time| {
        within(finished, timeout, cpu_time)
    })
}

#[inline]
pub fn run_until(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
    wait: impl FnOnce(&mpsc::Receiver<()>, &dyn Fn() -> io::Result<Duration>) -> io::Result<()>,
) -> io::Result<Output> {
    let mut command = configured(argv, cwd, env)?;
    let _piped = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (mut child, tree) = launched(&mut command)?;
    let stdout_reader = drain(child.stdout.take());
    let stderr_reader = drain(child.stderr.take());
    let (done, finished) = mpsc::channel();
    let waiter = thread::spawn(move || {
        let status = child.wait();
        let _sent = done.send(());
        status
    });
    let ended = wait(&finished, &|| tree.cpu_time());
    if let Err(err) = tree.end() {
        return Err(unended(ended, &err));
    }
    let status = joined(waiter)?;
    let stdout = joined(stdout_reader)?;
    let stderr = joined(stderr_reader)?;
    ended.map_err(|err| last_output(err, [&stdout, &stderr]))?;
    Ok(Output {
        exit: status.code().ok_or_else(|| signal(status)),
        stderr,
        stdout,
    })
}
