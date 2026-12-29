use alloc::sync::Arc;
use core::fmt::Debug;
use core::time::Duration;
use dx_process_core::lifecycle::Descendants;
use dx_process_core::lifecycle::ProcessTree;
use std::env;
use std::io::Error;
use std::io::ErrorKind;
use std::io::Read;
use std::io::Result as IoResult;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::process::ExitStatus;
use std::process::Output;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::thread;
use std::thread::JoinHandle;

type Captured = Arc<Mutex<Vec<u8>>>;

type Finish = (ExitStatus, Vec<u8>, Vec<u8>);

#[derive(Debug)]
pub struct Run {
    pub status: ExitStatus,
    pub stderr: String,
    pub stdout: String,
}

impl Run {
    #[must_use]
    #[inline]
    pub fn combined(&self) -> String {
        let mut out = self.stdout.clone();
        out.push_str(&self.stderr);
        out
    }
}

fn captured_bytes(buffer: &Captured) -> Vec<u8> {
    buffer
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn captured_text(buffer: &Captured) -> String {
    let bytes = buffer.lock().unwrap_or_else(PoisonError::into_inner);
    String::from_utf8_lossy(&bytes).into_owned()
}

#[inline]
pub fn command_for(bin: &Path, envs: &[(&str, &str)]) -> IoResult<Command> {
    let mut command = Command::new(bin);
    let _unused1 = command.envs(envs.iter().copied());
    match dx_path_resolve::Resolver::for_binary(bin) {
        Ok(own) => {
            let source = own.source().to_path_buf();
            if source.is_dir() {
                let _unused2 = command.env_remove("RUNFILES_MANIFEST_FILE");
                let _unused3 = command.env("RUNFILES_DIR", source);
            } else {
                let _unused4 = command.env("RUNFILES_MANIFEST_FILE", source);
                let _unused5 = command.env_remove("RUNFILES_DIR");
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(command)
}

fn drain<R>(mut pipe: R, into: Captured) -> JoinHandle<()>
where
    R: Read + Send + 'static,
{
    thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        while let Ok(count) = pipe.read(&mut chunk) {
            if count == 0 {
                break;
            }
            into.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend(chunk.iter().take(count));
        }
    })
}

// Why: a child blocks once a pipe nobody reads fills, so a test that waits on one stream or on exit drains the others.
#[derive(Debug)]
pub struct Drain {
    captured: Captured,
    reader: JoinHandle<()>,
}

impl Drain {
    #[must_use]
    #[inline]
    pub fn start<R>(pipe: R) -> Self
    where
        R: Read + Send + 'static,
    {
        let captured = Captured::default();
        let reader = drain(pipe, Arc::clone(&captured));
        Self { captured, reader }
    }

    #[must_use]
    #[inline]
    pub fn text(self) -> String {
        drop(self.reader.join());
        captured_text(&self.captured)
    }
}

#[inline]
pub fn run(bin: &Path, args: &[&str], envs: &[(&str, &str)]) -> IoResult<Run> {
    run_command(command_for(bin, envs)?.args(args))
}

#[inline]
pub fn run_command(command: &mut Command) -> IoResult<Run> {
    let (status, stdout, stderr) = run_bytes(command)?;
    Ok(Run {
        status,
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
    })
}

pub trait Finished {
    fn status(&self) -> ExitStatus;
    fn stdout(&self) -> &[u8];
    fn stderr(&self) -> &[u8];
}

impl Finished for Output {
    #[inline]
    fn status(&self) -> ExitStatus {
        self.status
    }

    #[inline]
    fn stdout(&self) -> &[u8] {
        &self.stdout
    }

    #[inline]
    fn stderr(&self) -> &[u8] {
        &self.stderr
    }
}

impl Finished for Run {
    #[inline]
    fn status(&self) -> ExitStatus {
        self.status
    }

    #[inline]
    fn stdout(&self) -> &[u8] {
        self.stdout.as_bytes()
    }

    #[inline]
    fn stderr(&self) -> &[u8] {
        self.stderr.as_bytes()
    }
}

#[track_caller]
pub fn assert_success<T: Finished + ?Sized>(output: &T) {
    assert!(output.status().success(), "{}", describe(output));
}

#[track_caller]
pub fn assert_exit_code<T: Finished + ?Sized>(output: &T, code: i32) {
    assert_eq!(output.status().code(), Some(code), "{}", describe(output));
}

#[track_caller]
pub fn outside_git(test: &str, body: impl FnOnce()) {
    const CHILD: &str = "DX_TESTING_OUTSIDE_GIT";
    if env::var_os(CHILD).is_some() {
        return body();
    }
    let scratch = dx_test_scratch::tempdir("dx-outside-git-");
    let child = Command::new(env::current_exe().expect("test binary"))
        .args([test, "--exact"])
        .env(CHILD, "1")
        .env("GIT_CEILING_DIRECTORIES", scratch.path())
        .env("TEST_TMPDIR", scratch.path())
        .run_output()
        .expect("spawn child");
    assert_success(&child);
    let out = String::from_utf8_lossy(&child.stdout);
    assert!(out.contains("1 passed"), "{test} did not run: {out}");
}

fn describe<T: Finished + ?Sized>(output: &T) -> String {
    format!(
        "{}\nstdout:\n{}\nstderr:\n{}",
        output.status(),
        String::from_utf8_lossy(output.stdout()),
        String::from_utf8_lossy(output.stderr())
    )
}

pub trait CommandExt {
    fn run_output(&mut self) -> IoResult<Output>;

    fn run_status(&mut self) -> IoResult<ExitStatus>;
}

impl CommandExt for Command {
    #[inline]
    fn run_output(&mut self) -> IoResult<Output> {
        let (status, stdout, stderr) = run_bytes(self)?;
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    }

    #[inline]
    fn run_status(&mut self) -> IoResult<ExitStatus> {
        run_bytes(self).map(|(status, _, _)| status)
    }
}

fn run_bytes(command: &mut Command) -> IoResult<Finish> {
    run_until(command, dx_test_wait::time_left)
}

pub(crate) fn run_until(
    command: &mut Command,
    limit: impl FnOnce() -> Duration,
) -> IoResult<Finish> {
    use std::process::Stdio;
    let program = PathBuf::from(command.get_program());
    let mut tree = ProcessTree::spawn(
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
        Descendants::Detachable,
    )?;
    let out = Captured::default();
    let err = Captured::default();
    let readers = [
        tree.take_stdout().map(|pipe| drain(pipe, Arc::clone(&out))),
        tree.take_stderr().map(|pipe| drain(pipe, Arc::clone(&err))),
    ];
    let allowed = limit();
    let waited = tree.wait_within(allowed);
    if waited.is_none() {
        tree.kill();
    }
    // Why: a detached descendant can keep the pipes open for good, and once the test's own limit has passed only the time to report is left.
    let grace = dx_test_wait::time_left().clamp(Duration::from_secs(2), Duration::from_secs(30));
    for reader in readers.into_iter().flatten() {
        wait_for(reader, grace);
    }
    let Some(status) = waited else {
        return Err(Error::new(
            ErrorKind::TimedOut,
            format!(
                "{} outlived {allowed:?} and was killed\nstdout:\n{}\nstderr:\n{}",
                program.display(),
                captured_text(&out),
                captured_text(&err),
            ),
        ));
    };
    Ok((status, captured_bytes(&out), captured_bytes(&err)))
}

fn wait_for(handle: JoinHandle<()>, limit: Duration) {
    drop(dx_test_wait::within(
        "the output reader",
        limit,
        move || {
            drop(handle.join());
        },
    ));
}
