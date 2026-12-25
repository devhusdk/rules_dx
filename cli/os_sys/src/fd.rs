use core::time::Duration;
use rustix::event;
use rustix::event::{
    FdSetElement, PollFd, PollFlags, Timespec, fd_set_insert, fd_set_num_elements,
};
use rustix::io::FdFlags;
use rustix::pipe;
use std::io;
use std::os::fd::{AsFd, AsRawFd as _, OwnedFd};

#[inline]
pub fn pipe_nonblocking() -> io::Result<(OwnedFd, OwnedFd)> {
    #[cfg(target_os = "linux")]
    {
        use rustix::pipe::PipeFlags;
        Ok(pipe::pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?)
    }
    #[cfg(not(target_os = "linux"))]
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

#[inline]
pub fn write_byte<Fd>(fd: Fd) -> io::Result<()>
where
    Fd: AsFd,
{
    let _count = rustix::io::write(fd, &[0u8])?;
    Ok(())
}

// Why: macOS cannot poll a terminal, only select on it.
#[inline]
pub fn wait_either<First, Second>(first: First, second: Second) -> io::Result<()>
where
    First: AsFd,
    Second: AsFd,
{
    let watched = [first.as_fd().as_raw_fd(), second.as_fd().as_raw_fd()];
    let bound = watched[0].max(watched[1]).saturating_add(1);
    let mut set = vec![FdSetElement::default(); fd_set_num_elements(watched.len(), bound)];
    for fd in watched {
        fd_set_insert(&mut set, fd);
    }
    // SAFETY: both descriptors are borrowed open for the call and set holds elements for bound descriptors.
    let _ready = unsafe { event::select(bound, Some(&mut set), None, None, None) }?;
    Ok(())
}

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
