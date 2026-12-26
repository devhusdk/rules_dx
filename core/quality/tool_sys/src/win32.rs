use core::ffi::c_void;
use core::ptr::null_mut;
use core::time::Duration;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io;
use std::os::windows::ffi::OsStringExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{
    AsRawHandle as _, BorrowedHandle, HandleOrInvalid, HandleOrNull, OwnedHandle,
};
use std::path::{Path, PathBuf};
use std::process::{self, Child};
use std::time::Instant;
use windows_sys::Win32::Foundation::{
    FILETIME, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, NTSTATUS,
    STATUS_INFO_LENGTH_MISMATCH, STATUS_NO_MORE_ENTRIES, SetHandleInformation, WAIT_ABANDONED,
    WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
};
use windows_sys::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::{
    GetSystemDirectoryW, GetSystemWindowsDirectoryW, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows_sys::Win32::System::Threading;
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessId, GetProcessTimes, INFINITE, OpenProcess, PROCESS_DUP_HANDLE,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SUSPEND_RESUME, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, ResumeThread, TerminateProcess, WaitForSingleObject,
};

pub const CREATE_BREAKAWAY_FROM_JOB: u32 = Threading::CREATE_BREAKAWAY_FROM_JOB;

pub const CREATE_SUSPENDED: u32 = Threading::CREATE_SUSPENDED;

const FILE_PROCESS_IDS_USING_FILE_INFORMATION: i32 = 47;

const MAX_FILE_USERS: usize = 1 << 16;

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn NtGetNextProcess(
        after: HANDLE,
        access: u32,
        attributes: u32,
        flags: u32,
        next: *mut HANDLE,
    ) -> NTSTATUS;
    fn NtQueryInformationFile(
        file: HANDLE,
        status: *mut IO_STATUS_BLOCK,
        information: *mut c_void,
        length: u32,
        class: i32,
    ) -> NTSTATUS;
    fn NtSuspendProcess(process: HANDLE) -> NTSTATUS;
    fn NtResumeProcess(process: HANDLE) -> NTSTATUS;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Access {
    Duplicate,
    Query,
    SuspendResume,
    Terminate,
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

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ProcessEntry {
    pub exe: String,
    pub parent: u32,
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

#[inline]
pub fn open(pid: u32, access: Access) -> io::Result<OwnedHandle> {
    // SAFETY: OpenProcess takes plain integers.
    let raw = unsafe { OpenProcess(access.rights(), 0i32, pid) };
    // SAFETY: OpenProcess returns a new handle owned by the caller, or null.
    let handle = unsafe { HandleOrNull::from_raw_handle(raw) };
    owned_or_last_error(handle)
}

pub(crate) fn next_process(after: Option<BorrowedHandle<'_>>) -> io::Result<Option<OwnedHandle>> {
    let mut next = null_mut();
    // SAFETY: after is a live process handle or null, and next is writable. Microsoft does not document NtGetNextProcess; ntdll exports it with this signature. It skips processes that may not be opened with the access asked for.
    let status = unsafe {
        NtGetNextProcess(
            after.map_or(null_mut(), |process| process.as_raw_handle()),
            Access::Wait.rights(),
            0,
            0,
            &raw mut next,
        )
    };
    if status == STATUS_NO_MORE_ENTRIES {
        return Ok(None);
    }
    if status < 0i32 {
        return Err(io::Error::other(format!(
            "the walk over all processes with the undocumented NtGetNextProcess failed with NTSTATUS {status:#x}"
        )));
    }
    // SAFETY: a successful call stores a new handle owned by the caller.
    let handle = unsafe { HandleOrNull::from_raw_handle(next) };
    owned_or_last_error(handle).map(Some)
}

pub(crate) fn process_id(process: BorrowedHandle<'_>) -> io::Result<u32> {
    // SAFETY: process is a live handle.
    let pid = unsafe { GetProcessId(process.as_raw_handle()) };
    if pid == 0 {
        return Err(io::Error::last_os_error()); // LCOV_EXCL_LINE - reason: every process handle names a process, issue: 8104
    }
    Ok(pid)
}

#[inline]
pub fn is_running(process: BorrowedHandle<'_>) -> io::Result<bool> {
    wait(process, Some(Duration::ZERO)).map(|signaled| !signaled)
}

fn wait_once(object: BorrowedHandle<'_>, millis: u32) -> io::Result<bool> {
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

// Why: Windows waits in whole milliseconds and can wake a clock tick early. A caller that sees a timeout may rely on the whole time being over.
#[inline]
pub fn wait(object: BorrowedHandle<'_>, timeout: Option<Duration>) -> io::Result<bool> {
    let Some(deadline) = timeout.and_then(|limit| Instant::now().checked_add(limit)) else {
        return wait_once(object, INFINITE);
    };
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let millis = u32::try_from(left.as_nanos().div_ceil(1_000_000))
            .unwrap_or(u32::MAX)
            .min(INFINITE - 1);
        if wait_once(object, millis)? {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
    }
}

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

#[inline]
pub fn suspend(pid: u32) -> io::Result<()> {
    let process = open(pid, Access::SuspendResume)?;
    // SAFETY: process is a live handle with PROCESS_SUSPEND_RESUME access.
    let status = unsafe { NtSuspendProcess(process.as_raw_handle()) };
    nt_status("NtSuspendProcess", pid, status)
}

#[inline]
pub fn resume(pid: u32) -> io::Result<()> {
    let process = open(pid, Access::SuspendResume)?;
    // SAFETY: process is a live handle with PROCESS_SUSPEND_RESUME access.
    let status = unsafe { NtResumeProcess(process.as_raw_handle()) };
    nt_status("NtResumeProcess", pid, status)
}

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

#[inline]
pub fn resume_thread(thread: BorrowedHandle<'_>) -> io::Result<()> {
    // SAFETY: thread is a live handle.
    let previous = unsafe { ResumeThread(thread.as_raw_handle()) };
    if previous == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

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

#[inline]
pub fn other_file_users(path: &Path) -> io::Result<Vec<u32>> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut capacity = 64usize;
    while capacity <= MAX_FILE_USERS {
        let mut buffer = vec![0usize; capacity.saturating_add(1)];
        let length = u32::try_from(size_of_val(buffer.as_slice())).map_err(io::Error::other)?;
        let mut io_status = IO_STATUS_BLOCK::default();
        // SAFETY: file is live, io_status is writable and buffer is writable for length bytes.
        let status = unsafe {
            NtQueryInformationFile(
                file.as_raw_handle(),
                &raw mut io_status,
                buffer.as_mut_ptr().cast(),
                length,
                FILE_PROCESS_IDS_USING_FILE_INFORMATION,
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            capacity = capacity.saturating_mul(4); // LCOV_EXCL_LINE - reason: more than 64 processes with one file open, issue: 8104
            continue; // LCOV_EXCL_LINE - reason: as above, issue: 8104
        }
        if status < 0i32 {
            return Err(io::Error::other(format!(
                "the query for the file's users failed with NTSTATUS {status:#x}"
            )));
        }
        let count = buffer.first().copied().unwrap_or(0) & 0xffff_ffff;
        return buffer
            .iter()
            .skip(1)
            .take(count)
            .map(|&pid| u32::try_from(pid).map_err(io::Error::other))
            .filter(|pid| !matches!(pid, Ok(id) if *id == process::id()))
            .collect();
    }
    Err(io::Error::other("too many processes have the file open")) // LCOV_EXCL_LINE - reason: more than 65536 processes with one file open, issue: 8104
}

fn snapshot(flags: u32) -> io::Result<OwnedHandle> {
    // SAFETY: CreateToolhelp32Snapshot takes plain integers.
    let raw = unsafe { CreateToolhelp32Snapshot(flags, 0) };
    // SAFETY: the snapshot is a new handle owned by the caller, or INVALID_HANDLE_VALUE.
    let handle = unsafe { HandleOrInvalid::from_raw_handle(raw) };
    owned_or_last_error(handle)
}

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

#[inline]
pub fn resume_child(child: &Child) -> io::Result<()> {
    // SAFETY: child owns its process handle, which CreateProcess opened with full access.
    let status = unsafe { NtResumeProcess(child.as_raw_handle()) };
    nt_status("NtResumeProcess", child.id(), status)
}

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
