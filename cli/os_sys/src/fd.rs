use core::time::Duration;
use rustix::event;
use rustix::event::{PollFd, PollFlags, Timespec};
use rustix::io::FdFlags;
use rustix::pipe;
use std::io;
use std::os::fd::{AsFd, OwnedFd};

/// The `pipe_nonblocking` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn pipe_nonblocking() -> io::Result<(OwnedFd, OwnedFd)> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        use rustix::pipe::PipeFlags;
        Ok(pipe::pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
        use rustix::io::fcntl_setfd;
        let (read, write) = pipe::pipe()?;
        for end in [&read, &write] {
            fcntl_setfd(end, FdFlags::CLOEXEC)?;
            let flags = fcntl_getfl(end)?;
            fcntl_setfl(end, flags | OFlags::NONBLOCK)?;
        }
        Ok((read, write))
    }
}

/// The `set_inheritable` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn set_inheritable<Fd>(fd: Fd) -> io::Result<()>
where
    Fd: AsFd,
{
    use rustix::io::{fcntl_getfd, fcntl_setfd};
    let flags = fcntl_getfd(&fd)?;
    fcntl_setfd(&fd, flags.difference(FdFlags::CLOEXEC))?;
    Ok(())
}

/// The `wait_readable` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn wait_readable<Fd>(fd: Fd, wait: Duration) -> io::Result<bool>
where
    Fd: AsFd,
{
    let timeout = Timespec::try_from(wait).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("poll timeout {wait:?} does not fit a timespec: {error}"),
        )
    })?;
    let mut fds = [PollFd::new(&fd, PollFlags::IN)];
    Ok(event::poll(&mut fds, Some(&timeout))? > 0)
}
