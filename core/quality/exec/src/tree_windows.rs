#![expect(unsafe_code, reason = "job objects have no safe std API")]

use core::ptr::null;
use std::io;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, HandleOrInvalid, HandleOrNull, OwnedHandle};
use std::os::windows::process::CommandExt as _;
use std::process::{Child, Command};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
};

pub(crate) struct Tree {
    job: OwnedHandle,
}

fn struct_size<T>() -> io::Result<u32> {
    u32::try_from(size_of::<T>()).map_err(io::Error::other)
}

fn owned(handle: impl TryInto<OwnedHandle>) -> io::Result<OwnedHandle> {
    handle.try_into().map_err(|_invalid| io::Error::last_os_error())
}

fn job() -> io::Result<OwnedHandle> {
    // SAFETY: CreateJobObjectW accepts null attributes and a null name.
    let raw = unsafe { CreateJobObjectW(null(), null()) };
    // SAFETY: CreateJobObjectW returns a new handle owned by the caller, or null.
    let handle = owned(unsafe { HandleOrNull::from_raw_handle(raw) })?;
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let size = struct_size::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()?;
    // SAFETY: the job handle is live and info is the extended limit structure of the size passed.
    let applied = unsafe {
        SetInformationJobObject(
            handle.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size,
        )
    };
    if applied == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(handle)
}

fn resume_threads(pid: u32) -> io::Result<()> {
    // SAFETY: CreateToolhelp32Snapshot takes plain integers.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    // SAFETY: the snapshot is a new handle owned by the caller, or INVALID_HANDLE_VALUE.
    let snapshot = owned(unsafe { HandleOrInvalid::from_raw_handle(raw) })?;
    let mut entry = THREADENTRY32 {
        dwSize: struct_size::<THREADENTRY32>()?,
        ..Default::default()
    };
    let mut resumed = 0usize;
    // SAFETY: the snapshot is live and entry has its size set.
    let mut more = unsafe { Thread32First(snapshot.as_raw_handle(), &raw mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: OpenThread takes plain integers.
            let raw_thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            // SAFETY: OpenThread returns a new handle owned by the caller, or null.
            let thread = owned(unsafe { HandleOrNull::from_raw_handle(raw_thread) })?;
            // SAFETY: the thread handle is live.
            if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            resumed += 1;
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot.as_raw_handle(), &raw mut entry) } != 0;
    }
    if resumed == 0 {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("process {pid} has no thread"),
        ));
    }
    Ok(())
}

impl Tree {
    pub(crate) fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        let tree = Self { job: job()? };
        let mut child = command.creation_flags(CREATE_SUSPENDED).spawn()?;
        // SAFETY: the job and child handles are live for the call.
        let assigned =
            unsafe { AssignProcessToJobObject(tree.job.as_raw_handle(), child.as_raw_handle()) };
        let started = if assigned == 0 {
            Err(io::Error::last_os_error())
        } else {
            resume_threads(child.id())
        };
        if let Err(err) = started {
            tree.kill();
            drop(child.kill());
            drop(child.wait());
            return Err(err);
        }
        Ok((child, tree))
    }

    pub(crate) fn kill(&self) {
        // SAFETY: the job handle is live.
        let _ignored = unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) };
    }
}
