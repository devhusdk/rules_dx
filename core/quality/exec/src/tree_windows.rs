use dx_tool_sys::job_object::{JobObject, Limit};
use dx_tool_sys::win32::{CREATE_SUSPENDED, resume_child};
use std::io;
use std::os::windows::io::AsHandle as _;
use std::os::windows::process::CommandExt as _;
use std::process::{Child, Command};

pub(crate) const fn shell_signal(_exit: i32) -> Option<String> {
    None
}

pub(crate) struct Tree {
    job: JobObject,
}

impl Tree {
    pub(crate) fn sample(&self) -> Option<[u64; 8]> {
        self.job.accounting().ok()
    }

    pub(crate) fn kill(&self) {
        let _gone = self.job.terminate(1);
    }

    pub(crate) fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        let tree = Self {
            job: JobObject::new(Limit::KillOnClose)?,
        };
        let mut child = command.creation_flags(CREATE_SUSPENDED).spawn()?;
        let started = tree
            .job
            .assign(child.as_handle())
            .and_then(|()| resume_child(&child));
        if let Err(err) = started {
            tree.kill();
            drop(child.kill());
            drop(child.wait());
            return Err(err);
        }
        Ok((child, tree))
    }
}
