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
use std::process::{Command, Stdio};
use std::sync::{RwLock, mpsc};
use std::thread::{self, JoinHandle};

pub(crate) const TIMEOUT: Duration = Duration::from_secs(120);

/// Held for writing while a file that will be executed is open for writing, and for reading across every fork.
///
/// A fork in another thread would copy the writable descriptor into its child until that child execs, and an exec of the file in that window fails with ETXTBSY. `O_CLOEXEC` does not close that window.
static FORK_GATE: RwLock<()> = RwLock::new(());

#[derive(Debug)]
pub(crate) struct Output {
    pub code: Option<i32>,
    pub stderr: Vec<u8>,
    pub stdout: Vec<u8>,
}

/// Writes `bytes` to `path` as an executable, with no other thread forking while the file is open for writing.
pub(crate) fn write_executable(path: &Path, bytes: &[u8]) -> io::Result<()> {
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

/// Copies the executable `from` to `to`, with no other thread forking while `to` is open for writing.
#[cfg(test)]
pub(crate) fn copy_executable(from: &Path, to: &Path) -> io::Result<()> {
    write_executable(to, &std::fs::read(from)?)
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

fn joined<T>(handle: JoinHandle<io::Result<T>>) -> io::Result<T> {
    handle
        .join()
        .map_err(|_panicked| io::Error::other("a spawn helper thread panicked"))?
}

pub(crate) fn run(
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
    let timed_out = finished.recv_timeout(timeout).is_err();
    tree.kill();
    let status = joined(waiter)?;
    let stdout = joined(stdout_reader)?;
    let stderr = joined(stderr_reader)?;
    if timed_out {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("tool timed out after {}s", timeout.as_secs()),
        ));
    }
    Ok(Output {
        code: status.code(),
        stderr,
        stdout,
    })
}
