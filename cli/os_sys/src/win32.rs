#![expect(unsafe_code, reason = "these Win32 process calls have no safe std API")]

use core::time::Duration;
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt as _;
use std::os::windows::io::{
    AsHandle as _, AsRawHandle as _, BorrowedHandle, HandleOrInvalid, HandleOrNull, OwnedHandle,
};
use std::path::PathBuf;
use windows_sys::Win32::Foundation::{
    FILETIME, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, NTSTATUS, SetHandleInformation,
    WAIT_ABANDONED, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::{
    GetSystemDirectoryW, GetSystemWindowsDirectoryW, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows_sys::Win32::System::Threading;
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, INFINITE, OpenProcess, OpenThread, PROCESS_DUP_HANDLE,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SUSPEND_RESUME, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, ResumeThread, THREAD_SUSPEND_RESUME, TerminateProcess, WaitForSingleObject,
};

/// The process creation flag that lets a child leave its parent's job object.
pub const CREATE_BREAKAWAY_FROM_JOB: u32 = Threading::CREATE_BREAKAWAY_FROM_JOB;

/// The process creation flag that starts a child with its main thread suspended.
pub const CREATE_SUSPENDED: u32 = Threading::CREATE_SUSPENDED;

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn NtSuspendProcess(process: HANDLE) -> NTSTATUS;
    fn NtResumeProcess(process: HANDLE) -> NTSTATUS;
}

/// The process access rights that `open` requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Access {
    /// Duplicate handles from the process.
    Duplicate,
    /// Read limited process information.
    Query,
    /// Suspend and resume the process.
    SuspendResume,
    /// Terminate the process.
    Terminate,
    /// Wait for the process to exit.
    Wait,
}

impl Access {
    const fn rights(self) -> u32 {
        match self {
            Self::Query => PROCESS_QUERY_LIMITED_INFORMATION,
            Self::Wait => PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            Self::Terminate => PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE,
            Self::SuspendResume => PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SUSPEND_RESUME,
            Self::Duplicate => PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_DUP_HANDLE,
        }
    }
}

/// A process from the system snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ProcessEntry {
    /// The executable file name.
    pub exe: String,
    /// The parent process id.
    pub parent: u32,
    /// The process id.
    pub pid: u32,
}

pub(crate) fn struct_size<T>() -> io::Result<u32> {
    u32::try_from(size_of::<T>()).map_err(io::Error::other)
}

pub(crate) fn owned_or_last_error<H>(handle: H) -> io::Result<OwnedHandle>
where
    H: TryInto<OwnedHandle>,
{
    handle
        .try_into()
        .map_or_else(|_| Err(io::Error::last_os_error()), Ok)
}

/// Opens a process with the given access.
///
/// # Errors
/// Returns an error when the process cannot be opened.
#[inline]
pub fn open(pid: u32, access: Access) -> io::Result<OwnedHandle> {
    // SAFETY: OpenProcess takes plain integers.
    let raw = unsafe { OpenProcess(access.rights(), 0i32, pid) };
    // SAFETY: OpenProcess returns a new handle owned by the caller, or null.
    let handle = unsafe { HandleOrNull::from_raw_handle(raw) };
    owned_or_last_error(handle)
}

/// Reports whether a process has not exited yet.
///
/// # Errors
/// Returns an error when the wait fails.
#[inline]
pub fn is_running(process: BorrowedHandle<'_>) -> io::Result<bool> {
    wait(process, Some(Duration::ZERO)).map(|signaled| !signaled)
}

/// Waits for an object to signal, or for the timeout.
///
/// # Errors
/// Returns an error when the wait fails.
#[inline]
pub fn wait(object: BorrowedHandle<'_>, timeout: Option<Duration>) -> io::Result<bool> {
    let millis = timeout.map_or(INFINITE, |duration| {
        u32::try_from(duration.as_millis())
            .unwrap_or(u32::MAX)
            .min(INFINITE - 1)
    });
    // SAFETY: object is a live handle.
    let waited = unsafe { WaitForSingleObject(object.as_raw_handle(), millis) };
    match waited {
        WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        WAIT_FAILED => Err(io::Error::last_os_error()),
        other => Err(io::Error::other(format!(
            "unexpected wait result {other:#x}"
        ))),
    }
}

/// Terminates a process with the given exit code.
///
/// # Errors
/// Returns an error when the process cannot be opened or terminated.
#[inline]
pub fn terminate(pid: u32, exit_code: u32) -> io::Result<()> {
    let process = open(pid, Access::Terminate)?;
    // SAFETY: process is a live handle with PROCESS_TERMINATE access.
    let ok = unsafe { TerminateProcess(process.as_raw_handle(), exit_code) };
    if ok == 0i32 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn nt_status(what: &str, pid: u32, status: NTSTATUS) -> io::Result<()> {
    if status < 0i32 {
        return Err(io::Error::other(format!(
            "{what} of process {pid} failed with NTSTATUS {status:#x}"
        )));
    }
    Ok(())
}

/// Suspends every thread of a process.
///
/// # Errors
/// Returns an error when the process cannot be opened or suspended.
#[inline]
pub fn suspend(pid: u32) -> io::Result<()> {
    let process = open(pid, Access::SuspendResume)?;
    // SAFETY: process is a live handle with PROCESS_SUSPEND_RESUME access.
    let status = unsafe { NtSuspendProcess(process.as_raw_handle()) };
    nt_status("NtSuspendProcess", pid, status)
}

/// Resumes a suspended process.
///
/// # Errors
/// Returns an error when the process cannot be opened or resumed.
#[inline]
pub fn resume(pid: u32) -> io::Result<()> {
    let process = open(pid, Access::SuspendResume)?;
    // SAFETY: process is a live handle with PROCESS_SUSPEND_RESUME access.
    let status = unsafe { NtResumeProcess(process.as_raw_handle()) };
    nt_status("NtResumeProcess", pid, status)
}

/// Makes the standard handles of this process uninheritable.
///
/// # Errors
/// Returns an error when a standard handle cannot be changed.
#[inline]
pub fn disinherit_std_handles() -> io::Result<()> {
    let which: [STD_HANDLE; 3] = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
    for std_handle in which {
        // SAFETY: GetStdHandle takes a plain constant.
        let handle = unsafe { GetStdHandle(std_handle) };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        if handle.is_null() {
            continue;
        }
        // SAFETY: handle is this process's standard handle, which stays open for the call.
        let ok = unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
        if ok == 0i32 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// The exit code of a process.
///
/// # Errors
/// Returns an error when the exit code cannot be read.
#[inline]
pub fn exit_code(process: BorrowedHandle<'_>) -> io::Result<u32> {
    let mut code = 0u32;
    // SAFETY: process is a live handle and code is writable.
    let ok = unsafe { GetExitCodeProcess(process.as_raw_handle(), &raw mut code) };
    if ok == 0i32 {
        return Err(io::Error::last_os_error());
    }
    Ok(code)
}

/// Resumes a suspended thread.
///
/// # Errors
/// Returns an error when the thread cannot be resumed.
#[inline]
pub fn resume_thread(thread: BorrowedHandle<'_>) -> io::Result<()> {
    // SAFETY: thread is a live handle.
    let previous = unsafe { ResumeThread(thread.as_raw_handle()) };
    if previous == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The creation time of a process as a FILETIME value.
///
/// # Errors
/// Returns an error when the times cannot be read.
#[inline]
pub fn creation_time(process: BorrowedHandle<'_>) -> io::Result<u64> {
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut times = [zero; 4];
    let [creation, exit, kernel, user] = times.each_mut();
    // SAFETY: process is a live handle and every pointer names a writable FILETIME.
    let ok = unsafe { GetProcessTimes(process.as_raw_handle(), creation, exit, kernel, user) };
    if ok == 0i32 {
        return Err(io::Error::last_os_error());
    }
    Ok((u64::from(creation.dwHighDateTime) << 32i32) | u64::from(creation.dwLowDateTime))
}

/// The working set size of a process in bytes.
///
/// # Errors
/// Returns an error when the memory counters cannot be read.
#[inline]
pub fn working_set_bytes(process: BorrowedHandle<'_>) -> io::Result<u64> {
    let size = struct_size::<PROCESS_MEMORY_COUNTERS>()?;
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size,
        ..Default::default()
    };
    // SAFETY: process is a live handle and counters is writable for `size` bytes.
    let ok = unsafe { K32GetProcessMemoryInfo(process.as_raw_handle(), &raw mut counters, size) };
    if ok == 0i32 {
        return Err(io::Error::last_os_error());
    }
    u64::try_from(counters.WorkingSetSize).map_err(io::Error::other)
}

fn snapshot(flags: u32) -> io::Result<OwnedHandle> {
    // SAFETY: CreateToolhelp32Snapshot takes plain integers.
    let raw = unsafe { CreateToolhelp32Snapshot(flags, 0) };
    // SAFETY: the snapshot is a new handle owned by the caller, or INVALID_HANDLE_VALUE.
    let handle = unsafe { HandleOrInvalid::from_raw_handle(raw) };
    owned_or_last_error(handle)
}

/// Every process on the system.
///
/// # Errors
/// Returns an error when the snapshot cannot be read.
#[inline]
pub fn processes() -> io::Result<Vec<ProcessEntry>> {
    let snapshot = snapshot(TH32CS_SNAPPROCESS)?;
    let mut entry = PROCESSENTRY32W {
        dwSize: struct_size::<PROCESSENTRY32W>()?,
        ..Default::default()
    };
    let mut entries = Vec::new();
    // SAFETY: snapshot is a live process snapshot and entry has its size set.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &raw mut entry) } != 0i32;
    while more {
        let exe: Vec<u16> = entry
            .szExeFile
            .iter()
            .copied()
            .take_while(|unit| *unit != 0)
            .collect();
        entries.push(ProcessEntry {
            exe: String::from_utf16_lossy(&exe),
            parent: entry.th32ParentProcessID,
            pid: entry.th32ProcessID,
        });
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &raw mut entry) } != 0i32;
    }
    Ok(entries)
}

fn open_thread(thread_id: u32) -> io::Result<OwnedHandle> {
    // SAFETY: OpenThread takes plain integers.
    let raw = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0i32, thread_id) };
    // SAFETY: OpenThread returns a new handle owned by the caller, or null.
    let handle = unsafe { HandleOrNull::from_raw_handle(raw) };
    owned_or_last_error(handle)
}

/// Resumes every thread of a process.
///
/// # Errors
/// Returns an error when a thread cannot be opened or resumed, or the process has no thread.
#[inline]
pub fn resume_threads(pid: u32) -> io::Result<()> {
    let snapshot = snapshot(TH32CS_SNAPTHREAD)?;
    let mut entry = THREADENTRY32 {
        dwSize: struct_size::<THREADENTRY32>()?,
        ..Default::default()
    };
    let mut resumed = false;
    // SAFETY: snapshot is a live thread snapshot and entry has its size set.
    let mut more = unsafe { Thread32First(snapshot.as_raw_handle(), &raw mut entry) } != 0i32;
    while more {
        if entry.th32OwnerProcessID == pid {
            let thread = open_thread(entry.th32ThreadID)?;
            resume_thread(thread.as_handle())?;
            resumed = true;
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot.as_raw_handle(), &raw mut entry) } != 0i32;
    }
    if !resumed {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("process {pid} has no thread"),
        ));
    }
    Ok(())
}

/// The physical memory of the machine in bytes.
///
/// # Errors
/// Returns an error when the memory status cannot be read.
#[inline]
pub fn total_physical_memory() -> io::Result<u64> {
    let mut status = MEMORYSTATUSEX {
        dwLength: struct_size::<MEMORYSTATUSEX>()?,
        ..Default::default()
    };
    // SAFETY: status is writable and its length field is set.
    let ok = unsafe { GlobalMemoryStatusEx(&raw mut status) };
    if ok == 0i32 {
        return Err(io::Error::last_os_error()); // LCOV_EXCL_LINE - reason: Win32 call fails only when the OS is out of resources, issue: 8104
    }
    Ok(status.ullTotalPhys)
}

/// The system and Windows directories, in that order.
///
/// # Errors
/// Returns an error when a directory cannot be read.
#[inline]
pub fn system_dirs() -> io::Result<[PathBuf; 2]> {
    Ok([
        // SAFETY: wide_dir passes a writable buffer of the length it names.
        wide_dir(|buffer, len| unsafe { GetSystemDirectoryW(buffer, len) })?,
        // SAFETY: as above.
        wide_dir(|buffer, len| unsafe { GetSystemWindowsDirectoryW(buffer, len) })?,
    ])
}

fn wide_dir(get: impl Fn(*mut u16, u32) -> u32) -> io::Result<PathBuf> {
    let mut buffer = vec![0u16; 260];
    loop {
        let len = u32::try_from(buffer.len()).map_err(io::Error::other)?;
        let written = usize::try_from(get(buffer.as_mut_ptr(), len)).map_err(io::Error::other)?;
        if written == 0 {
            return Err(io::Error::last_os_error()); // LCOV_EXCL_LINE - reason: Win32 call fails only when the OS is out of resources, issue: 8104
        }
        if written < buffer.len() {
            buffer.truncate(written);
            return Ok(PathBuf::from(OsString::from_wide(&buffer)));
        }
        buffer.resize(written, 0); // LCOV_EXCL_LINE - reason: the Windows directories fit in MAX_PATH, issue: 8104
    }
}
