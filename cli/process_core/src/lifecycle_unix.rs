use super::backend::Group;
use super::{Command, Descendants, ExitStatus};
use dx_os_sys::process::{Presence, SIGKILL, SIGTERM};
use dx_os_sys::{errno, host, process, spawn, tty};
use std::fs::File;
use std::io;
use std::os::fd::AsFd as _;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout};

pub(in crate) struct OwnedChild {
    child: Child,
    descendants: Descendants,
}

impl OwnedChild {
    pub(in crate) const fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    pub(in crate) const fn take_stdin(&mut self) -> Option<ChildStdin> {
        self.child.stdin.take()
    }

    pub(in crate) const fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }

    pub(in crate) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }
}

pub(in crate) struct StreamTree;

pub(in crate) fn spawn_owned(
    command: &mut Command,
    descendants: Descendants,
) -> io::Result<OwnedChild> {
    if descendants != Descendants::Foreground {
        let _: &mut Command = command.process_group(0);
    }
    host::watch_parent(command);
    Ok(OwnedChild {
        child: command.spawn()?,
        descendants,
    })
}

pub(in crate) fn end_owned_descendants(owned: &OwnedChild) {
    if owned.descendants == Descendants::Owned {
        signal_group(owned, SIGKILL);
    }
}

fn signal_group(owned: &OwnedChild, signo: i32) {
    let id = owned.child.id().cast_signed();
    let target = if owned.descendants == Descendants::Foreground {
        id
    } else {
        id.saturating_neg()
    };
    drop(process::signal(target, signo));
}

pub(in crate) fn terminate_graceful(owned: &OwnedChild) {
    signal_group(owned, SIGTERM);
}

pub(in crate) fn terminate_forced(owned: &OwnedChild) {
    signal_group(owned, SIGKILL);
}

pub(in crate) fn termination_signal(status: ExitStatus) -> Option<i32> {
    status.signal()
}

fn inherit_held(command: &mut Command, held: &[File]) -> io::Result<()> {
    let fds = held
        .iter()
        .map(|file| file.as_fd().try_clone_to_owned())
        .collect::<io::Result<Vec<_>>>()?;
    spawn::inherit(command, fds);
    Ok(())
}

pub(in crate) fn spawn_streamed(
    command: &mut Command,
    group: Group,
    held: &[File],
) -> io::Result<(Child, StreamTree)> {
    match group {
        Group::Owned => {
            let _: &mut Command = command.process_group(0);
            host::watch_parent(command);
        }
        // LCOV_EXCL_START - reason: needs a controlling terminal, issue: 8104
        Group::Join(pgid) => {
            let _: &mut Command = command.process_group(pgid);
        }
        // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
        Group::Own => {
            let _: &mut Command = command.process_group(0);
        }
    }
    inherit_held(command, held)?;
    Ok((command.spawn()?, StreamTree))
}

pub(in crate) fn stream_target(child: &Child, group: Group) -> i32 {
    match group {
        Group::Join(pgid) => pgid.saturating_neg(), // LCOV_EXCL_LINE - reason: needs a controlling terminal, issue: 8104
        Group::Owned | Group::Own => child.id().cast_signed().saturating_neg(),
    }
}

pub(in crate) fn send(target: i32, signo: i32) {
    if target != 0_i32 {
        let _errno = errno::ErrnoGuard::save();
        drop(process::signal(target, signo));
    }
}

pub(in crate) fn send_kill(target: i32) {
    send(target, SIGKILL);
}

pub(in crate) fn force_stream(_child: &mut Child, target: i32) {
    send_kill(target);
}

pub(in crate) fn tree_alive(target: i32) -> bool {
    target != 0_i32 && process::probe(target) == Presence::Reachable
}

pub(in crate) fn terminal_foreground() -> bool {
    let Ok(file) = File::open("/dev/tty") else {
        return false;
    };
    tty::foreground_group(&file) // LCOV_EXCL_LINE - reason: needs a controlling terminal, issue: 8104
        .is_ok_and(|foreground| foreground == process::own_group()) // LCOV_EXCL_LINE - reason: needs a controlling terminal, issue: 8104
}
