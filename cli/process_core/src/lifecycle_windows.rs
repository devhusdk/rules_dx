use super::{Command, Descendants, ExitStatus};
use core::convert::Infallible;
use dx_os_sys::console::{self, CtrlEvent, CtrlHandler};
use dx_os_sys::job_object::{JobObject, Limit};
use dx_os_sys::win32::{self, CREATE_BREAKAWAY_FROM_JOB, CREATE_SUSPENDED, resume_child};
use std::io;
use std::os::windows::io::AsHandle as _;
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

pub fn install_console_stop() -> io::Result<()> {
    console::restore_ctrl_c()?;
    console::add_handler::<RecordStop>()
}

struct Job {
    descendants: Descendants,
    job: JobObject,
}

impl Job {
    fn create(descendants: Descendants) -> io::Result<Self> {
        let limit = match descendants {
            Descendants::Owned | Descendants::Foreground => Limit::KillOnClose,
            Descendants::Detachable => Limit::BreakawayOk,
        };
        Ok(Self {
            descendants,
            job: JobObject::new(limit)?,
        })
    }

    fn start(&self, child: &Child) -> io::Result<()> {
        self.job.assign(child.as_handle())?;
        resume_child(child)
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

pub(crate) struct OwnedChild {
    child: Child,
    job: Job,
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if self.job.descendants == Descendants::Detachable {
            let _stopped = self.job.stop_attached();
        }
    }
}

impl OwnedChild {
    pub(crate) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    pub(crate) const fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    pub(crate) const fn take_stdin(&mut self) -> Option<std::process::ChildStdin> {
        self.child.stdin.take()
    }

    pub(crate) const fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }
}

pub(crate) fn spawn_owned(
    command: &mut Command,
    descendants: Descendants,
) -> io::Result<OwnedChild> {
    use std::os::windows::process::CommandExt as _;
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

pub(crate) struct StreamTree {
    job: Job,
}

pub(crate) fn spawn_streamed(
    command: &mut Command,
    group: super::Group,
    held: &[std::fs::File],
) -> io::Result<(Child, StreamTree)> {
    use std::os::windows::process::CommandExt as _;
    let descendants = if held.is_empty() && !matches!(group, super::Group::Owned) {
        Descendants::Detachable
    } else {
        Descendants::Owned
    };
    let job = Job::create(descendants)?;
    let mut child = command.creation_flags(CREATE_SUSPENDED).spawn()?;
    if let Err(err) = job.start(&child) {
        // LCOV_EXCL_START - reason: Win32 call fails only when the OS is out of resources, issue: 8104
        job.terminate();
        drop(child.kill());
        drop(child.wait());
        return Err(err);
        // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
    }
    Ok((child, StreamTree { job }))
}

pub(crate) fn terminate_graceful(owned: &OwnedChild) {
    terminate_forced(owned);
}

pub(crate) fn terminate_forced(owned: &OwnedChild) {
    owned.job.stop();
    drop(win32::terminate(owned.child.id(), 1));
}

pub(crate) fn termination_signal(_status: ExitStatus) -> Option<i32> {
    None
}

pub(crate) fn stream_target(_child: &Child, _group: super::Group) -> i32 {
    0
}

pub(crate) fn send(_target: i32, _signo: i32) {}

pub(crate) fn send_kill(_target: i32) {}

pub(crate) fn force_stream(child: &mut Child, tree: &StreamTree, _target: i32) {
    tree.job.stop();
    drop(child.kill());
}

pub(crate) fn tree_alive(_target: i32) -> bool {
    false
}

pub(crate) fn terminal_foreground() -> bool {
    true
}

pub(crate) fn allow_background_tty_writes() {}

pub(crate) struct TerminalJob(Infallible);

impl TerminalJob {
    pub(crate) fn pgid(&self) -> i32 {
        match self.0 {}
    }

    pub(crate) fn settle(&self) -> Vec<i32> {
        match self.0 {}
    }

    pub(crate) fn start() -> Option<Self> {
        None
    }

    pub(crate) fn take_reported(&self) -> Option<i32> {
        match self.0 {}
    }

    pub(crate) fn tend(&self, _child: i32) {
        match self.0 {}
    }
}

pub(crate) fn end_owned_descendants(owned: &OwnedChild) {
    if owned.job.descendants == Descendants::Owned {
        owned.job.terminate();
    }
}
