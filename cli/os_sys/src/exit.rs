use core::time::Duration;
use std::io;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::os::fd::OwnedFd;
#[cfg(windows)]
use std::os::windows::io::OwnedHandle;
use std::time::Instant;

#[derive(Debug)]
pub struct Running(Exit);

impl Running {
    #[inline]
    pub fn open(pid: u32) -> io::Result<Option<Self>> {
        Ok(open_exit(pid)?.map(Self))
    }

    #[inline]
    pub fn wait(self, limit: Duration) -> io::Result<Option<Self>> {
        let deadline = Instant::now().checked_add(limit).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "wait limit overflows the clock",
            )
        })?;
        let gone = exited_by(&self.0, deadline)?;
        Ok((!gone).then_some(self))
    }
}

#[inline]
pub fn wait_gone(pid: u32, limit: Duration) -> io::Result<bool> {
    match Running::open(pid)? {
        Some(running) => Ok(running.wait(limit)?.is_none()),
        None => Ok(true),
    }
}

#[cfg(target_os = "linux")]
type Exit = OwnedFd;

#[cfg(target_os = "linux")]
fn open_exit(pid: u32) -> io::Result<Option<Exit>> {
    use rustix::io::Errno;
    use rustix::process::{Pid, PidfdFlags, pidfd_open};
    let raw = i32::try_from(pid).map_err(io::Error::other)?;
    let target = Pid::from_raw(raw).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    match pidfd_open(target, PidfdFlags::empty()) {
        Err(Errno::SRCH) => Ok(None),
        opened => Ok(Some(opened?)),
    }
}

#[cfg(target_os = "linux")]
fn exited_by(exit: &Exit, deadline: Instant) -> io::Result<bool> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use rustix::io::Errno;
    loop {
        let left = Timespec::try_from(deadline.saturating_duration_since(Instant::now()))
            .map_err(io::Error::other)?;
        let mut fds = [PollFd::new(exit, PollFlags::IN)];
        match poll(&mut fds, Some(&left)) {
            Err(Errno::INTR) => {}
            Ok(ready) => return Ok(ready > 0),
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(target_os = "macos")]
type Exit = OwnedFd;

#[cfg(target_os = "macos")]
fn open_exit(pid: u32) -> io::Result<Option<Exit>> {
    use core::ptr;
    use rustix::event::kqueue::{Event, EventFilter, EventFlags, ProcessEvents, kevent, kqueue};
    use rustix::io::Errno;
    use rustix::process::Pid;
    let raw = i32::try_from(pid).map_err(io::Error::other)?;
    let target = Pid::from_raw(raw).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let queue = kqueue()?;
    let exit = Event::new(
        EventFilter::Proc {
            pid: target,
            flags: ProcessEvents::EXIT,
        },
        EventFlags::ADD | EventFlags::ONESHOT,
        ptr::null_mut(),
    );
    let mut none: Vec<Event> = Vec::new();
    // SAFETY: the change list holds one process filter whose udata is null and never read.
    match unsafe { kevent(&queue, &[exit], &mut none, Some(Duration::ZERO)) } {
        Err(Errno::SRCH) => Ok(None),
        Err(error) => Err(error.into()),
        Ok(_) => Ok(Some(queue)),
    }
}

#[cfg(target_os = "macos")]
fn exited_by(exit: &Exit, deadline: Instant) -> io::Result<bool> {
    use rustix::buffer::spare_capacity;
    use rustix::event::kqueue::{Event, kevent};
    use rustix::io::Errno;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let mut fired: Vec<Event> = Vec::with_capacity(1);
        // SAFETY: the event list has room for one event and the queue holds only the exit filter.
        match unsafe { kevent(exit, &[], spare_capacity(&mut fired), Some(left)) } {
            Err(Errno::INTR) => {}
            Ok(count) => return Ok(count > 0),
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(windows)]
type Exit = OwnedHandle;

#[cfg(windows)]
fn open_exit(pid: u32) -> io::Result<Option<Exit>> {
    use crate::win32::{Access, open};
    const ERROR_INVALID_PARAMETER: i32 = 87;
    match open(pid, Access::Wait) {
        Err(error) if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER) => Ok(None),
        opened => opened.map(Some),
    }
}

#[cfg(windows)]
fn exited_by(exit: &Exit, deadline: Instant) -> io::Result<bool> {
    use crate::win32::wait;
    use std::os::windows::io::AsHandle as _;
    wait(
        exit.as_handle(),
        Some(deadline.saturating_duration_since(Instant::now())),
    )
}
