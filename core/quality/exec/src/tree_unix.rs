#![expect(unsafe_code, reason = "std cannot signal a process group")]

use std::io;
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Command};

const SIGKILL: i32 = 9;

unsafe extern "C" {
    safe fn kill(pid: i32, sig: i32) -> i32;
}

pub(crate) struct Tree {
    group: i32,
}

impl Tree {
    pub(crate) fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        let child = command.process_group(0).spawn()?;
        let group = i32::try_from(child.id()).map_err(io::Error::other)?;
        Ok((child, Self { group }))
    }

    pub(crate) fn kill(&self) {
        let _ignored = kill(self.group.saturating_neg(), SIGKILL);
    }
}
