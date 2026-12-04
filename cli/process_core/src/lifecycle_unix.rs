use super::backend::Group;
use super::{Command, Descendants, ExitStatus};
use dx_os_sys::process::{Presence, SIGKILL, SIGTERM};
use std::io;
use std::process::{Child, ChildStderr, ChildStdout};

pub(super) struct OwnedChild {
    child: Child,
    descendants: Descendants,
}

impl OwnedChild {
    pub(super) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    pub(super) fn take_stdin(&mut self) -> Option<std::process::ChildStdin> {
        self.child.stdin.take()
    }

    pub(super) fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }

    pub(super) fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }
}

pub(super) fn spawn_owned(
    command: &mut Command,
    descendants: Descendants,
) -> io::Result<OwnedChild> {
    use std::os::unix::process::CommandExt as _;
    if descendants != Descendants::Foreground {
        command.process_group(0);
    }
    dx_os_sys::host::watch_parent(command);
    Ok(OwnedChild {
        child: command.spawn()?,
        descendants,
    })
}

pub(super) fn end_owned_descendants(owned: &mut OwnedChild) {
    if owned.descendants == Descendants::Owned {
        signal_group(owned, SIGKILL);
    }
}

fn signal_group(owned: &mut OwnedChild, signo: i32) {
    let id = owned.child.id().cast_signed();
    let target = if owned.descendants == Descendants::Foreground {
        id
    } else {
        -id
    };
    drop(dx_os_sys::process::signal(target, signo));
}

pub(super) fn terminate_graceful(owned: &mut OwnedChild) {
    signal_group(owned, SIGTERM);
}

pub(super) fn terminate_forced(owned: &mut OwnedChild) {
    signal_group(owned, SIGKILL);
}

pub(super) fn termination_signal(status: &ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt as _;
    status.signal()
}

pub(super) struct StreamTree;

fn inherit_held(command: &mut Command, held: &[std::fs::File]) -> io::Result<()> {
    use std::os::fd::AsFd as _;
    let fds = held
        .iter()
        .map(|file| file.as_fd().try_clone_to_owned())
        .collect::<io::Result<Vec<_>>>()?;
    dx_os_sys::spawn::inherit(command, fds);
    Ok(())
}

pub(super) fn spawn_streamed(
    command: &mut Command,
    group: Group,
    held: &[std::fs::File],
) -> io::Result<(Child, StreamTree)> {
    use std::os::unix::process::CommandExt as _;
    match group {
        Group::Owned => {
            command.process_group(0);
            dx_os_sys::host::watch_parent(command);
        }
        // LCOV_EXCL_START - reason: needs a controlling terminal, issue: 8104
        Group::Join(pgid) => {
            command.process_group(pgid);
        }
        // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
        Group::Own => {
            command.process_group(0);
        }
    }
    inherit_held(command, held)?;
    Ok((command.spawn()?, StreamTree))
}

pub(super) fn stream_target(child: &Child, group: Group) -> i32 {
    match group {
        Group::Join(pgid) => -pgid, // LCOV_EXCL_LINE - reason: needs a controlling terminal, issue: 8104
        Group::Owned | Group::Own => -child.id().cast_signed(),
    }
}

pub(super) fn send(target: i32, signo: i32) {
    if target != 0 {
        let _errno = dx_os_sys::errno::ErrnoGuard::save();
        drop(dx_os_sys::process::signal(target, signo));
    }
}

pub(super) fn send_kill(target: i32) {
    send(target, SIGKILL);
}

pub(super) fn force_stream(_child: &mut Child, target: i32) {
    send_kill(target);
}

pub(super) fn tree_alive(target: i32) -> bool {
    target != 0 && dx_os_sys::process::probe(target) == Presence::Reachable
}

pub(super) fn terminal_foreground() -> bool {
    let Ok(tty) = std::fs::File::open("/dev/tty") else {
        return false;
    };
    dx_os_sys::tty::foreground_group(&tty) // LCOV_EXCL_LINE - reason: needs a controlling terminal, issue: 8104
        .is_ok_and(|foreground| foreground == dx_os_sys::process::own_group()) // LCOV_EXCL_LINE - reason: needs a controlling terminal, issue: 8104
}
