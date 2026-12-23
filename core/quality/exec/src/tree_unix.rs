use rustix::process::{Pid, Signal, kill_process_group};
use std::io;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::process::{Child, Command, ExitStatus};

pub(crate) fn shell_signal(exit: i32) -> Option<String> {
    (129i32..=159i32)
        .contains(&exit)
        .then(|| super::signal(ExitStatus::from_raw(exit.saturating_sub(128))))
}

pub(crate) struct Tree {
    group: Pid,
}

impl Tree {
    pub(crate) const fn sample(&self) -> Option<[u64; 8]> {
        let _group = self.group;
        None
    }

    pub(crate) fn kill(&self) {
        let _gone = kill_process_group(self.group, Signal::KILL);
    }

    pub(crate) fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        let child = command.process_group(0).spawn()?;
        let group = Pid::from_child(&child);
        Ok((child, Self { group }))
    }
}
