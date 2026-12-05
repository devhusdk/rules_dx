use super::{Command, Descendants, ExitStatus};
use dx_os_sys::console::{self, CtrlEvent, CtrlHandler};
use dx_os_sys::job_object::{JobObject, Limit};
use dx_os_sys::win32::{CREATE_BREAKAWAY_FROM_JOB, CREATE_SUSPENDED, resume_threads};
use std::io;
use std::os::windows::io::AsHandle;
use std::process::{Child, ChildStderr, ChildStdout};

const ERROR_ACCESS_DENIED: i32 = 5;

pub(crate) struct RecordStop;

impl CtrlHandler for RecordStop {
    fn handle(event: CtrlEvent) -> bool {
        match super::console_stop_signal(event) {
            Some(signo) => {
                crate::record_interrupt(signo);
                true
            }
            None => false,
        }
    }
}

/// Installs the console stop handler.
///
/// # Errors
///
/// Returns an error when the handler cannot be installed.
pub fn install_console_stop() -> io::Result<()> {
    console::restore_ctrl_c()?;
    console::add_handler::<RecordStop>()
}

struct Job {
    descendants: Descendants,
    job: JobObject,
}

impl Job {
    fn create(descendants: Descendants) -> io::Result<Job> {
        let limit = match descendants {
            Descendants::Owned | Descendants::Foreground => Limit::KillOnClose,
            Descendants::Detachable => Limit::BreakawayOk,
        };
        Ok(Job {
            descendants,
            job: JobObject::new(limit)?,
        })
    }

    fn start(&self, child: &Child) -> io::Result<()> {
        self.job.assign(child.as_handle())?;
        resume_threads(child.id())
    }

    fn stop(&self) {
        if self.descendants != Descendants::Detachable || !self.stop_attached() {
            self.terminate();
        }
    }

    fn stop_attached(&self) -> bool {
        let members = self.job.process_ids().ok();
        let console = console::process_ids();
        let targets = super::attached_targets(std::process::id(), members.as_deref(), &console);
        for pid in targets.iter().flatten() {
            drop(self.job.terminate_member(*pid));
        }
        targets.is_some()
    }

    fn terminate(&self) {
        drop(self.job.terminate(1));
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if self.descendants == Descendants::Detachable {
            self.stop_attached();
        }
    }
}

/// A child process with its job object.
pub struct OwnedChild {
    child: std::process::Child,
    job: Job,
}

impl OwnedChild {
    /// Polls the child without blocking.
    ///
    /// # Errors
    ///
    /// Returns an error when the status cannot be read.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    /// Takes the child stderr pipe.
    pub const fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    /// Takes the child stdin pipe.
    pub const fn take_stdin(&mut self) -> Option<std::process::ChildStdin> {
        self.child.stdin.take()
    }

    /// Takes the child stdout pipe.
    pub const fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }
}

/// Spawns a child inside a job object.
///
/// # Errors
///
/// Returns an error when the process or its job cannot be created.
pub fn spawn_owned(command: &mut Command, descendants: Descendants) -> io::Result<OwnedChild> {
    use std::os::windows::process::CommandExt;
    let job = Job::create(descendants)?;
    let mut child = match descendants {
        Descendants::Owned | Descendants::Foreground => {
            command.creation_flags(CREATE_SUSPENDED).spawn()?
        }
        Descendants::Detachable => match command
            .creation_flags(CREATE_SUSPENDED | CREATE_BREAKAWAY_FROM_JOB)
            .spawn()
        {
            Err(err) if err.raw_os_error() == Some(ERROR_ACCESS_DENIED) => {
                command.creation_flags(CREATE_SUSPENDED).spawn()?
            }
            other => other?, // LCOV_EXCL_LINE - reason: bazel test runs inside a job that forbids breakaway, issue: 8104
        },
    };
    if let Err(err) = job.start(&child) {
        // LCOV_EXCL_START - reason: Win32 call fails only when the OS is out of resources, issue: 8104
        job.terminate();
        drop(child.kill());
        drop(child.wait());
        return Err(err);
        // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
    }
    Ok(OwnedChild { child, job })
}

/// Keeps the job object of a streamed child alive.
pub struct StreamTree {
    _job: Option<Job>,
}

/// Spawns a streamed child, in a job when it needs one.
///
/// # Errors
///
/// Returns an error when the process cannot be spawned.
pub fn spawn_streamed(
    command: &mut Command,
    group: super::backend::Group,
    held: &[std::fs::File],
) -> io::Result<(std::process::Child, StreamTree)> {
    use std::os::windows::process::CommandExt;
    if held.is_empty() && !matches!(group, super::backend::Group::Owned) {
        return Ok((command.spawn()?, StreamTree { _job: None }));
    }
    let job = Job::create(Descendants::Owned)?;
    let mut child = command.creation_flags(CREATE_SUSPENDED).spawn()?;
    if let Err(err) = job.start(&child) {
        // LCOV_EXCL_START - reason: Win32 call fails only when the OS is out of resources, issue: 8104
        job.terminate();
        drop(child.kill());
        drop(child.wait());
        return Err(err);
        // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
    }
    Ok((child, StreamTree { _job: Some(job) }))
}

/// Stops a child and its descendants gracefully.
pub fn terminate_graceful(owned: &mut OwnedChild) {
    terminate_forced(owned);
}

/// Stops a child and its descendants at once.
pub fn terminate_forced(owned: &mut OwnedChild) {
    owned.job.stop();
    drop(owned.child.kill());
}

/// The signal that ended a child, when known.
pub fn termination_signal(_status: ExitStatus) -> Option<i32> {
    None
}

/// The process group a streamed child runs in.
pub fn stream_target(_child: &Child, _group: super::backend::Group) -> i32 {
    0
}

/// Sends a signal to a process group.
pub fn send(_target: i32, _signo: i32) {}

/// Sends a kill signal to a process group.
pub fn send_kill(_target: i32) {}

/// Kills a streamed child.
pub fn force_stream(child: &mut Child, _target: i32) {
    drop(child.kill());
}

/// True when the process tree of `_target` still runs.
pub fn tree_alive(_target: i32) -> bool {
    false
}

/// True when this process owns the terminal foreground.
pub fn terminal_foreground() -> bool {
    true
}

/// Lets background jobs write to the terminal.
pub fn allow_background_tty_writes() {}

/// Foreground job handle.
pub struct TerminalJob;

impl TerminalJob {
    /// The process group id.
    pub fn pgid(&self) -> i32 {
        0
    }

    /// Waits for the group to settle and returns the reported signals.
    pub fn settle(&self) -> Vec<i32> {
        Vec::new()
    }

    /// Starts a foreground job group.
    pub fn start() -> Option<TerminalJob> {
        None
    }

    /// The reported stop signal, once.
    pub fn take_reported(&self) -> Option<i32> {
        None
    }

    /// Hands the terminal back when a child stops.
    pub fn tend(&self, _child: i32) {}
}

/// Ends the descendants of an owned child.
pub fn end_owned_descendants(owned: &mut OwnedChild) {
    if owned.job.descendants == Descendants::Owned {
        owned.job.terminate();
    }
}
