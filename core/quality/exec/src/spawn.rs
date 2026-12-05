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
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

pub(crate) const TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug)]
pub(crate) struct Output {
    pub code: Option<i32>,
    pub stderr: Vec<u8>,
    pub stdout: Vec<u8>,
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
    let (mut child, tree) = tree::Tree::spawn(&mut command)?;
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
