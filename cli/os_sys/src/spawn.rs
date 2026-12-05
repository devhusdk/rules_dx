#![expect(unsafe_code, reason = "Command::pre_exec is unsafe")]

use crate::fd;
use crate::signals;
use alloc::ffi::CString;
use core::fmt::Arguments;
use core::str;
use rustix::fs;
use rustix::fs::Mode;
use rustix::fs::OFlags;
use std::fs::File;
use std::io;
use std::io::Cursor;
use std::io::ErrorKind;
use std::os::fd::{IntoRawFd as _, OwnedFd};
use std::os::unix::process::CommandExt as _;
use std::process;
use std::process::Command;

/// The `die_with_parent` function.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[inline]
pub fn die_with_parent(command: &mut Command, signo: i32) {
    use crate::process::die_with_parent as die_with_parent_death;
    use std::os::unix::process::parent_id;
    let parent = process::id();
    // SAFETY: the hook calls only prctl and getppid, which are async-signal-safe.
    let _unused1 = unsafe {
        command.pre_exec(move || {
            die_with_parent_death(signo)?;
            if parent_id() != parent {
                return Err(io::Error::from(ErrorKind::BrokenPipe));
            }
            Ok(())
        })
    };
}

/// The `die_with_parent` function.
#[cfg(target_os = "macos")]
#[inline]
pub fn die_with_parent(command: &mut Command, signo: i32) {
    use rustix::process::getpid;
    let parent = getpid().as_raw_pid();
    // SAFETY: the hook and the processes it forks call only getpid, fork, waitpid, setsid, close, kqueue, kevent, kill and _exit, which are async-signal-safe.
    let _unused1 = unsafe { command.pre_exec(move || fork_watcher(parent, signo)) };
}

#[cfg(target_os = "macos")]
fn fork_watcher(parent: libc::pid_t, signo: i32) -> io::Result<()> {
    use crate::errno;
    use rustix::process::getpid;
    let child = getpid().as_raw_pid();
    // SAFETY: the forked spawner runs only async-signal-safe calls before it exits.
    let spawner = unsafe { libc::fork() };
    if spawner < 0i32 {
        return Err(io::Error::last_os_error());
    }
    if spawner == 0i32 {
        // SAFETY: the forked watcher runs only async-signal-safe calls before it exits.
        let watcher = unsafe { libc::fork() };
        if watcher == 0i32 {
            watch_parent(parent, child, signo);
        }
        exit_now(i32::from(watcher < 0i32));
    }
    let mut status = 0i32;
    // SAFETY: status is a live, writable int.
    while unsafe { libc::waitpid(spawner, &raw mut status, 0i32) } < 0i32 {
        if errno::get() != libc::EINTR {
            return Err(io::Error::last_os_error());
        }
    }
    if libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0i32 {
        Ok(())
    } else {
        Err(io::Error::from(ErrorKind::WouldBlock))
    }
}

#[cfg(target_os = "macos")]
fn exit_now(code: i32) -> ! {
    // SAFETY: _exit ends the forked process without running Rust destructors or atexit hooks.
    unsafe { libc::_exit(code) }
}

#[cfg(target_os = "macos")]
fn exit_event(pid: libc::pid_t) -> Option<libc::kevent> {
    use core::ptr;
    Some(libc::kevent {
        ident: libc::uintptr_t::try_from(pid).ok()?,
        filter: libc::EVFILT_PROC,
        flags: libc::EV_ADD | libc::EV_RECEIPT,
        fflags: libc::NOTE_EXIT,
        data: 0,
        udata: ptr::null_mut(),
    })
}

#[cfg(target_os = "macos")]
fn kevent(
    queue: libc::c_int,
    changes: &[libc::kevent],
    events: &mut [libc::kevent],
) -> libc::c_int {
    use core::ptr;
    let (Ok(change_count), Ok(event_count)) = (
        libc::c_int::try_from(changes.len()),
        libc::c_int::try_from(events.len()),
    ) else {
        return -1i32;
    };
    // SAFETY: both lists are live for their counts and a null timeout waits until an event fires.
    unsafe {
        libc::kevent(
            queue,
            changes.as_ptr(),
            change_count,
            events.as_mut_ptr(),
            event_count,
            ptr::null(),
        )
    }
}

#[cfg(target_os = "macos")]
fn watch_parent(parent: libc::pid_t, child: libc::pid_t, signo: i32) -> ! {
    use crate::errno;
    use core::slice;
    // SAFETY: setsid takes no arguments.
    let _unused2 = unsafe { libc::setsid() };
    // SAFETY: getdtablesize takes no arguments.
    let open_limit = unsafe { libc::getdtablesize() };
    for fd in 0i32..open_limit {
        // SAFETY: the forked watcher owns no Rust handles, so closing any descriptor is sound.
        let _unused3 = unsafe { libc::close(fd) };
    }
    let (Some(on_parent), Some(on_child)) = (exit_event(parent), exit_event(child)) else {
        exit_now(1i32)
    };
    // SAFETY: kqueue takes no arguments.
    let queue = unsafe { libc::kqueue() };
    let changes = [on_parent, on_child];
    let mut receipts = changes;
    if queue < 0i32 || kevent(queue, &changes, &mut receipts) != 2i32 {
        exit_now(1i32);
    }
    let mut parent_gone = false;
    for receipt in &receipts {
        match i32::try_from(receipt.data) {
            Ok(0i32) => {}
            Ok(libc::ESRCH) if receipt.ident == on_child.ident => exit_now(0i32),
            Ok(libc::ESRCH) => parent_gone = true,
            _ => exit_now(1i32),
        }
    }
    if parent_gone {
        signal_and_exit(child, signo);
    }
    let mut fired = on_parent;
    loop {
        match kevent(queue, &[], slice::from_mut(&mut fired)) {
            1i32 => {
                if fired.ident == on_parent.ident {
                    signal_and_exit(child, signo);
                }
                exit_now(0i32);
            }
            0i32 => {}
            _ if errno::get() == libc::EINTR => {}
            _ => exit_now(1i32),
        }
    }
}

#[cfg(target_os = "macos")]
fn signal_and_exit(child: libc::pid_t, signo: i32) -> ! {
    // SAFETY: kill takes plain integers.
    let _unused4 = unsafe { libc::kill(child, signo) };
    exit_now(0i32)
}

/// The `inherit` function.
#[inline]
pub fn inherit(command: &mut Command, fds: Vec<OwnedFd>) {
    if fds.is_empty() {
        return;
    }
    // SAFETY: the hook only calls fcntl on descriptors it owns.
    let _unused2 = unsafe {
        command.pre_exec(move || {
            for fd in &fds {
                fd::set_inheritable(fd)?;
            }
            Ok(())
        })
    };
}

/// The `in_terminal` function.
#[inline]
pub fn in_terminal(command: &mut Command, tty: CString) {
    use rustix::process::{ioctl_tiocsctty, setsid};
    // SAFETY: the hook calls only setsid, open and ioctl, which are async-signal-safe,
    let _unused3 = unsafe {
        command.pre_exec(move || {
            let _unused4 = setsid()?;
            let fd = fs::open(tty.as_c_str(), OFlags::RDWR, Mode::empty())?;
            ioctl_tiocsctty(&fd)?;
            let _kept_across_exec = fd.into_raw_fd();
            Ok(())
        })
    };
}

/// The `ignore_signal` function.
#[inline]
pub fn ignore_signal(command: &mut Command, signo: i32) {
    // SAFETY: the hook calls only signal, which is async-signal-safe.
    let _unused5 = unsafe { command.pre_exec(move || signals::ignore(signo)) };
}

/// The `record_start` function.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[inline]
pub fn record_start(command: &mut Command, file: File, namespace: String, boot: String) {
    // SAFETY: the hook reads and writes only through stack buffers and raw descriptor calls,
    let _unused6 = unsafe {
        command.pre_exec(move || {
            write_start_line(&file, &namespace, &boot);
            Ok(())
        })
    };
}

#[cfg(target_os = "linux")]
fn write_start_line(file: &File, namespace: &str, boot: &str) {
    use crate::process::stat_start;
    use std::io::Read as _;
    let mut buffer = [0u8; 4096];
    let Ok(mut source) = File::open("/proc/self/stat") else {
        return;
    };
    let Ok(read) = source.read(&mut buffer) else {
        return;
    };
    let Some(start) = buffer
        .get(..read)
        .and_then(stat_start)
        .and_then(|start| str::from_utf8(start).ok())
    else {
        return;
    };
    write_line(file, format_args!("{start}"), namespace, boot);
}

#[cfg(target_os = "macos")]
fn write_start_line(file: &File, namespace: &str, boot: &str) {
    use crate::macos::start_timeval;
    let Ok(pid) = i32::try_from(process::id()) else {
        return;
    };
    let Some((secs, micros)) = start_timeval(pid) else {
        return;
    };
    write_line(file, format_args!("{secs}.{micros:06}"), namespace, boot);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn write_line(file: &File, start: Arguments<'_>, namespace: &str, boot: &str) {
    use std::io::Write as _;
    use std::os::unix::fs::FileExt as _;
    let pid = process::id();
    let mut line = [0u8; 1024];
    let mut cursor = Cursor::new(&mut line[..]);
    if writeln!(cursor, "{pid} {namespace} {start} {boot}").is_err() {
        return;
    }
    let Some(text) = usize::try_from(cursor.position())
        .ok()
        .and_then(|len| line.get(..len))
    else {
        return;
    };
    if file.set_len(0).is_ok() {
        drop(file.write_all_at(text, 0));
    }
}

#[cfg(test)]
#[path = "spawn_tests.rs"]
mod spawn_tests;
