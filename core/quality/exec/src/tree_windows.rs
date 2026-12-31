use core::time::Duration;
use dx_tool_sys::job_object::{JobObject, Limit};
use dx_tool_sys::win32::{CREATE_SUSPENDED, resume_child};
use std::io;
use std::os::windows::io::AsHandle as _;
use std::os::windows::process::CommandExt as _;
use std::process::{Child, Command};
use std::time::Instant;

const END_LIMIT: Duration = Duration::from_secs(30);

pub(crate) const fn shell_signal(_exit: i32) -> Option<String> {
    None
}

#[derive(Debug)]
pub(crate) struct Tree {
    job: JobObject,
}

impl Tree {
    pub(crate) fn cpu_time(&self) -> io::Result<Duration> {
        self.job.cpu_time()
    }

    pub(crate) fn end(&self) -> io::Result<()> {
        let now = Instant::now();
        self.job.end(1, now.checked_add(END_LIMIT).unwrap_or(now))
    }

    pub(crate) fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        let tree = Self {
            job: JobObject::with_completion_port(Limit::KillOnClose)?,
        };
        let mut child = command.creation_flags(CREATE_SUSPENDED).spawn()?;
        let started = tree
            .job
            .assign(child.as_handle())
            .and_then(|()| resume_child(&child));
        if let Err(err) = started {
            drop(tree.job.terminate(1));
            drop(child.kill());
            drop(child.wait());
            return Err(err);
        }
        Ok((child, tree))
    }
}
