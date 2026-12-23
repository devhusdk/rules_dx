#[cfg(unix)]
#[path = "tree_unix.rs"]
mod tree;
#[cfg(windows)]
#[path = "tree_windows.rs"]
mod tree;

use core::time::Duration;
use std::ffi::OsString;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{RwLock, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Instant, SystemTime};

pub(crate) use tree::shell_signal;

pub const TIMEOUT: Duration = Duration::from_secs(1500);

const SAMPLE_EVERY: Duration = Duration::from_secs(1);

const MEASURED: &str = "D:/dxm-small";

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
pub fn within<T>(finished: &mpsc::Receiver<T>, limit: Duration) -> io::Result<T> {
    finished.recv_timeout(limit).map_err(|err| match err {
        mpsc::RecvTimeoutError::Timeout => io::Error::new(
            io::ErrorKind::TimedOut,
            format!("tool timed out after {}s", limit.as_secs()),
        ),
        mpsc::RecvTimeoutError::Disconnected => {
            io::Error::new(io::ErrorKind::UnexpectedEof, "tool ended without a result")
        }
    })
}

fn joined<T>(handle: JoinHandle<io::Result<T>>) -> io::Result<T> {
    handle
        .join()
        .map_err(|_panicked| io::Error::other("a spawn helper thread panicked"))?
}

fn signal(status: ExitStatus) -> String {
    status.to_string().replacen("signal: ", "signal ", 1)
}

fn record(argv: &[OsString], began: SystemTime, wall: Duration, samples: &[(u128, [u64; 8])]) {
    let directory = Path::new(MEASURED);
    if samples.is_empty() || !directory.is_dir() {
        return;
    }
    let stem = |arg: Option<&OsString>| {
        arg.and_then(|path| Path::new(path).file_name())
            .map(|name| name.to_string_lossy().replace(['"', '\\'], "_"))
            .unwrap_or_default()
    };
    let start = began
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let line = format!(
        "{{\"start_ms\":{start},\"wall_ms\":{},\"tool\":\"{}\",\"first\":\"{}\",\"last\":\"{}\",\"samples\":{}}}\n",
        wall.as_millis(),
        stem(argv.first()),
        stem(argv.get(1)),
        stem(argv.last()),
        format!("{samples:?}").replace('(', "[").replace(')', "]"),
    );
    let file = directory.join(format!("tools-{}.jsonl", std::process::id()));
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .and_then(|mut out| io::Write::write_all(&mut out, line.as_bytes()));
    drop(written);
}

#[inline]
pub fn run(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
    timeout: Duration,
) -> io::Result<Output> {
    let Some((program, rest)) = argv.split_first() else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty argv"));
    };
    let mut command = Command::new(program);
    let _configured = command
        .args(rest)
        .current_dir(cwd)
        .env_clear()
        .envs(env.iter().map(|pair| (&pair.0, &pair.1)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (mut child, tree) = {
        let _gate = FORK_GATE
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        tree::Tree::spawn(&mut command)?
    };
    let stdout_reader = drain(child.stdout.take());
    let stderr_reader = drain(child.stderr.take());
    let (done, finished) = mpsc::channel();
    let waiter = thread::spawn(move || {
        let status = child.wait();
        let _sent = done.send(());
        status
    });
    let began = SystemTime::now();
    let clock = Instant::now();
    let mut samples = Vec::new();
    let ended = loop {
        let left = timeout.saturating_sub(clock.elapsed());
        let ended = within(&finished, left.min(SAMPLE_EVERY));
        if let Some(sample) = tree.sample() {
            samples.push((clock.elapsed().as_millis(), sample));
        }
        if ended.is_ok() || left <= SAMPLE_EVERY {
            break ended;
        }
    };
    record(argv, began, clock.elapsed(), &samples);
    tree.kill();
    let status = joined(waiter)?;
    let stdout = joined(stdout_reader)?;
    let stderr = joined(stderr_reader)?;
    ended?;
    Ok(Output {
        exit: status.code().ok_or_else(|| signal(status)),
        stderr,
        stdout,
    })
}
