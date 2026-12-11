use dx_os_sys_core::process::{SIGKILL, signal};
use std::io;
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Command};

pub(crate) struct Tree {
    group: i32,
}

impl Tree {
    pub(crate) fn kill(&self) {
        let _gone = signal(self.group.saturating_neg(), SIGKILL);
    }

    pub(crate) fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        let child = command.process_group(0).spawn()?;
        let group = i32::try_from(child.id()).map_err(io::Error::other)?;
        Ok((child, Self { group }))
    }
}
