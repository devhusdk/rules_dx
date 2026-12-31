use core::time::Duration;
use rustix::io::Errno;
use rustix::process::{Pid, Signal, kill_process_group};
use std::io;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::process::{Child, Command, ExitStatus};

pub(crate) fn shell_signal(exit: i32) -> Option<String> {
    (129i32..=159i32)
        .contains(&exit)
        .then(|| super::signal(ExitStatus::from_raw(exit.saturating_sub(128))))
}

#[derive(Debug)]
pub(crate) struct Tree {
    group: Pid,
}

impl Tree {
    pub(crate) fn cpu_time(&self) -> io::Result<Duration> {
        dx_os_sys_core::process::group_cpu_time(self.group.as_raw_pid())
    }

    // Why: macOS answers PERM for a group that holds only processes that already ended.
    pub(crate) fn end(&self) -> io::Result<()> {
        match kill_process_group(self.group, Signal::KILL) {
            Ok(()) | Err(Errno::SRCH | Errno::PERM) => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    pub(crate) fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        let child = command.process_group(0).spawn()?;
        let group = Pid::from_child(&child);
        Ok((child, Self { group }))
    }
}
