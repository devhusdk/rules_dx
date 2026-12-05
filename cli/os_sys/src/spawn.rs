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
pub fn die_with_parent(command: &mut Command, signo: i32) {
    let parent = rustix::process::getpid().as_raw_pid();
    // SAFETY: the hook and the processes it forks call only getpid, fork, waitpid, setsid,
    unsafe {
        command.pre_exec(move || {
            let child = libc::getpid();
            let spawner = libc::fork();
            if spawner < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if spawner == 0 {
                let watcher = libc::fork();
                if watcher == 0 {
                    watch_parent(parent, child, signo);
                }
                libc::_exit(i32::from(watcher < 0));
            }
            let mut status = 0;
            while libc::waitpid(spawner, &raw mut status, 0) < 0 {
                if crate::errno::get() != libc::EINTR {
                    return Err(std::io::Error::last_os_error());
                }
            }
            if libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0 {
                Ok(())
            } else {
                Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
            }
        })
    };
}

#[cfg(target_os = "macos")]
fn exit_event(pid: libc::pid_t) -> Option<libc::kevent> {
    Some(libc::kevent {
        ident: libc::uintptr_t::try_from(pid).ok()?,
        filter: libc::EVFILT_PROC,
        flags: libc::EV_ADD | libc::EV_RECEIPT,
        fflags: libc::NOTE_EXIT,
        data: 0,
        udata: core::ptr::null_mut(),
    })
}

#[cfg(target_os = "macos")]
fn watch_parent(parent: libc::pid_t, child: libc::pid_t, signo: i32) -> ! {
    // SAFETY: every call is async-signal-safe and the kevent buffers are live, writable
    unsafe {
        libc::setsid();
        for fd in 0..libc::getdtablesize() {
            libc::close(fd);
        }
        let (Some(on_parent), Some(on_child)) = (exit_event(parent), exit_event(child)) else {
            libc::_exit(1)
        };
        let queue = libc::kqueue();
        let changes = [on_parent, on_child];
        let mut receipts = changes;
        if queue < 0
            || libc::kevent(
                queue,
                changes.as_ptr(),
                2,
                receipts.as_mut_ptr(),
                2,
                core::ptr::null(),
            ) != 2
        {
            libc::_exit(1);
        }
        let mut parent_gone = false;
        for receipt in &receipts {
            match i32::try_from(receipt.data) {
                Ok(0) => {}
                Ok(libc::ESRCH) if receipt.ident == on_child.ident => libc::_exit(0),
                Ok(libc::ESRCH) => parent_gone = true,
                _ => libc::_exit(1),
            }
        }
        if parent_gone {
            libc::kill(child, signo);
            libc::_exit(0);
        }
        let mut fired = on_parent;
        loop {
            match libc::kevent(
                queue,
                core::ptr::null(),
                0,
                &raw mut fired,
                1,
                core::ptr::null(),
            ) {
                1 => {
                    if fired.ident == on_parent.ident {
                        libc::kill(child, signo);
                    }
                    libc::_exit(0);
                }
                0 => {}
                _ if crate::errno::get() == libc::EINTR => {}
                _ => libc::_exit(1),
            }
        }
    }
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
fn write_start_line(file: &std::fs::File, namespace: &str, boot: &str) {
    let Ok(pid) = i32::try_from(std::process::id()) else {
        return;
    };
    let Some((secs, micros)) = crate::macos::start_timeval(pid) else {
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
