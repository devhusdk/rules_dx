use crate::job_list::{assigned, complete_len};
use crate::win32::{
    Access, next_process, open, owned_or_last_error, process_id, struct_size, wait,
};
use core::ptr::{null, null_mut};
use core::time::Duration;
use std::io;
use std::os::windows::io::{
    AsHandle as _, AsRawHandle as _, BorrowedHandle, HandleOrNull, OwnedHandle,
};
use std::time::Instant;
use windows_sys::Win32::Foundation::{
    ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::IO::{
    CreateIoCompletionPort, GetQueuedCompletionStatus, OVERLAPPED,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_ASSOCIATE_COMPLETION_PORT,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectAssociateCompletionPortInformation, JobObjectBasicAccountingInformation,
    JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::SystemServices::JOB_OBJECT_MSG_ACTIVE_PROCESS_ZERO;
use windows_sys::Win32::System::Threading::{INFINITE, TerminateProcess};

const _: () = assert!(size_of::<usize>() == 8, "dx supports only 64-bit Windows");

const LIST_ATTEMPTS: usize = 8;

const MESSAGE_WAIT: Duration = Duration::from_secs(1);

const TICKS_PER_MICRO: u64 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Limit {
    BreakawayOk,
    KillOnClose,
}

#[derive(Debug)]
pub struct JobObject {
    handle: OwnedHandle,
    port: Option<OwnedHandle>,
}

impl JobObject {
    #[inline]
    pub fn active_processes(&self) -> io::Result<u32> {
        Ok(self.accounting()?.ActiveProcesses)
    }

    fn accounting(&self) -> io::Result<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION> {
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let size = struct_size::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>()?;
        // SAFETY: info is writable for the size passed and the job handle is live.
        let queried = unsafe {
            QueryInformationJobObject(
                self.handle.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size,
                null_mut(),
            )
        };
        if queried == 0i32 {
            return Err(io::Error::last_os_error()); // LCOV_EXCL_LINE - reason: Win32 call fails only when the OS is out of resources, issue: 8104
        }
        Ok(info)
    }

    #[inline]
    pub fn assign(&self, process: BorrowedHandle<'_>) -> io::Result<()> {
        // SAFETY: both handles are live for the call.
        let assigned = unsafe {
            AssignProcessToJobObject(self.handle.as_raw_handle(), process.as_raw_handle())
        };
        if assigned == 0i32 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    #[inline]
    pub fn cpu_time(&self) -> io::Result<Duration> {
        let info = self.accounting()?;
        let ticks = info.TotalUserTime.saturating_add(info.TotalKernelTime);
        let micros = u64::try_from(ticks).map_err(io::Error::other)? / TICKS_PER_MICRO;
        Ok(Duration::from_micros(micros))
    }

    // Why: the job counts a process out before its files and mapped images are released. Only the process handle is signaled after that.
    #[inline]
    pub fn end(&self, exit_code: u32, deadline: Instant) -> io::Result<()> {
        let openable = self.check_openable();
        self.terminate(exit_code)?;
        self.wait_empty(deadline)?;
        for (pid, process) in self.members()? {
            let left = deadline.saturating_duration_since(Instant::now());
            if !wait(process.as_handle(), Some(left))? {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("process {pid} is still ending at the deadline"),
                ));
            }
        }
        openable
    }

    // Why: the walk in `members` skips a process that may not be opened, so `end` would not wait for it. One that is already ending is in no list, so if it may not be opened either, nothing reports it.
    fn check_openable(&self) -> io::Result<()> {
        for pid in self.process_ids()? {
            if let Err(err) = open(pid, Access::Wait)
                && err.raw_os_error() != Some(ERROR_INVALID_PARAMETER.cast_signed())
            {
                return Err(io::Error::new(
                    err.kind(),
                    format!("process {pid} of the job cannot be opened to wait for its end: {err}"),
                ));
            }
        }
        Ok(())
    }

    fn contains(&self, process: &OwnedHandle) -> io::Result<bool> {
        let mut inside = 0i32;
        // SAFETY: both handles are live and inside is a writable BOOL.
        let checked = unsafe {
            IsProcessInJob(
                process.as_raw_handle(),
                self.handle.as_raw_handle(),
                &raw mut inside,
            )
        };
        if checked == 0i32 {
            return Err(io::Error::last_os_error()); // LCOV_EXCL_LINE - reason: Win32 call fails only when the OS is out of resources, issue: 8104
        }
        Ok(inside != 0i32)
    }

    // Why: the job's own list leaves out a process that is ending. The process object keeps its job, and stays in the walk, until the process has released everything. Microsoft does not document that; `a_member_that_left_the_list_of_the_job_is_still_found` checks it.
    pub(crate) fn members(&self) -> io::Result<Vec<(u32, OwnedHandle)>> {
        let mut members = Vec::new();
        let mut walked = next_process(None)?;
        while let Some(process) = walked {
            walked = next_process(Some(process.as_handle()))?;
            if self.contains(&process)? {
                members.push((process_id(process.as_handle())?, process));
            }
        }
        Ok(members)
    }

    #[inline]
    pub fn new(limit: Limit) -> io::Result<Self> {
        // SAFETY: CreateJobObjectW accepts null attributes and a null name.
        let raw = unsafe { CreateJobObjectW(null(), null()) };
        // SAFETY: CreateJobObjectW returns a new handle owned by the caller, or null.
        let or_null = unsafe { HandleOrNull::from_raw_handle(raw) };
        let handle = owned_or_last_error(or_null)?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = match limit {
            Limit::KillOnClose => JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            Limit::BreakawayOk => JOB_OBJECT_LIMIT_BREAKAWAY_OK,
        };
        let size = struct_size::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()?;
        // SAFETY: handle is a live job and info is the extended limit structure of the size passed.
        let applied = unsafe {
            SetInformationJobObject(
                handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size,
            )
        };
        if applied == 0i32 {
            return Err(io::Error::last_os_error()); // LCOV_EXCL_LINE - reason: Win32 call fails only when the OS is out of resources, issue: 8104
        }
        Ok(Self { handle, port: None })
    }

    #[inline]
    pub fn with_completion_port(limit: Limit) -> io::Result<Self> {
        let mut job = Self::new(limit)?;
        // SAFETY: INVALID_HANDLE_VALUE with a null existing port creates a new port that is not tied to a file.
        let raw = unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, null_mut(), 0, 1) };
        // SAFETY: CreateIoCompletionPort returns a new handle owned by the caller, or null.
        let or_null = unsafe { HandleOrNull::from_raw_handle(raw) };
        let port = owned_or_last_error(or_null)?;
        let info = JOBOBJECT_ASSOCIATE_COMPLETION_PORT {
            CompletionKey: job.handle.as_raw_handle(),
            CompletionPort: port.as_raw_handle(),
        };
        let size = struct_size::<JOBOBJECT_ASSOCIATE_COMPLETION_PORT>()?;
        // SAFETY: the job and port handles are live and info is the association structure of the size passed.
        let associated = unsafe {
            SetInformationJobObject(
                job.handle.as_raw_handle(),
                JobObjectAssociateCompletionPortInformation,
                (&raw const info).cast(),
                size,
            )
        };
        if associated == 0i32 {
            return Err(io::Error::last_os_error()); // LCOV_EXCL_LINE - reason: Win32 call fails only when the OS is out of resources, issue: 8104
        }
        job.port = Some(port);
        Ok(job)
    }

    #[inline]
    pub fn process_ids(&self) -> io::Result<Vec<u32>> {
        let mut capacity = 64usize;
        for _ in 0..LIST_ATTEMPTS {
            let mut buffer = vec![0usize; capacity.saturating_add(1)];
            let len = buffer
                .len()
                .checked_mul(size_of::<usize>())
                .and_then(|bytes| u32::try_from(bytes).ok())
                .ok_or_else(|| io::Error::other("the job's process list is too large"))?;
            // SAFETY: buffer is writable for len bytes and the job handle is live.
            let queried = unsafe {
                QueryInformationJobObject(
                    self.handle.as_raw_handle(),
                    JobObjectBasicProcessIdList,
                    buffer.as_mut_ptr().cast(),
                    len,
                    null_mut(),
                )
            } != 0i32;
            let err = io::Error::last_os_error();
            let header = buffer.first().copied().unwrap_or(0);
            if queried && let Some(listed) = complete_len(header, capacity) {
                return buffer
                    .iter()
                    .skip(1)
                    .take(listed)
                    .map(|&pid| u32::try_from(pid).map_err(io::Error::other))
                    .collect();
                // LCOV_EXCL_START - reason: the list outgrowing its buffer between two calls, issue: 8104
            }
            if !queried && err.raw_os_error() != Some(ERROR_MORE_DATA.cast_signed()) {
                return Err(err);
            }
            capacity = assigned(header)
                .saturating_add(16)
                .max(capacity.saturating_mul(2));
        }
        Err(io::Error::other("the job's process list kept growing"))
        // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
    }

    #[inline]
    pub fn wait_empty(&self, deadline: Instant) -> io::Result<()> {
        let port = self.port()?;
        let active = loop {
            let active = self.active_processes()?;
            let now = Instant::now();
            if active == 0 {
                return Ok(());
            }
            if now >= deadline {
                break active;
            }
            let slice_end = now
                .checked_add(MESSAGE_WAIT)
                .map_or(deadline, |end| end.min(deadline));
            if self.zero_message_on(port, slice_end)? {
                return Ok(());
            }
        };
        let message = match self.process_ids() {
            Ok(pids) => {
                format!("{active} processes are still in the job at the deadline: {pids:?}")
            }
            Err(_) => format!("{active} processes are still in the job at the deadline"),
        };
        Err(io::Error::new(io::ErrorKind::TimedOut, message))
    }

    pub(crate) fn zero_message_on(&self, port: &OwnedHandle, until: Instant) -> io::Result<bool> {
        loop {
            let millis = u32::try_from(until.saturating_duration_since(Instant::now()).as_millis())
                .unwrap_or(u32::MAX)
                .min(INFINITE - 1);
            let mut message = 0u32;
            let mut key = 0usize;
            let mut overlapped: *mut OVERLAPPED = null_mut();
            // SAFETY: port is a live completion port and the three out pointers are writable locals.
            let dequeued = unsafe {
                GetQueuedCompletionStatus(
                    port.as_raw_handle(),
                    &raw mut message,
                    &raw mut key,
                    &raw mut overlapped,
                    millis,
                )
            };
            if dequeued == 0i32 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() != Some(WAIT_TIMEOUT.cast_signed()) {
                    return Err(err); // LCOV_EXCL_LINE - reason: Win32 call fails only when the OS is out of resources, issue: 8104
                }
                return Ok(false);
            }
            if message == JOB_OBJECT_MSG_ACTIVE_PROCESS_ZERO
                && key == self.handle.as_raw_handle().addr()
            {
                return Ok(true);
            }
        }
    }

    pub(crate) fn port(&self) -> io::Result<&OwnedHandle> {
        self.port.as_ref().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "the job has no completion port",
            )
        })
    }

    #[inline]
    pub fn terminate(&self, exit_code: u32) -> io::Result<()> {
        // SAFETY: the job handle is live.
        let ended = unsafe { TerminateJobObject(self.handle.as_raw_handle(), exit_code) };
        if ended == 0i32 {
            return Err(io::Error::last_os_error()); // LCOV_EXCL_LINE - reason: Win32 call fails only when the OS is out of resources, issue: 8104
        }
        Ok(())
    }

    #[inline]
    pub fn terminate_member(&self, pid: u32) -> io::Result<()> {
        let process = open(pid, Access::Terminate)?;
        if !self.contains(&process)? {
            return Ok(());
        }
        // SAFETY: process is a live handle with PROCESS_TERMINATE access.
        let ended = unsafe { TerminateProcess(process.as_raw_handle(), 1) };
        if ended == 0i32 {
            return Err(io::Error::last_os_error()); // LCOV_EXCL_LINE - reason: the member exited before it was ended, issue: 8104
        }
        Ok(())
    }
}
