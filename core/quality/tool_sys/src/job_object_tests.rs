#![cfg(windows)]

use crate::job_object::{JobObject, Limit};
use crate::win32::{
    Access, CREATE_SUSPENDED, open, owned_or_last_error, resume_child, struct_size,
};
use crate::win32_tests::child;
use core::iter;
use core::ptr::{null, null_mut};
use core::time::Duration;
use std::io;
use std::os::windows::io::{AsHandle as _, AsRawHandle as _, HandleOrNull};
use std::os::windows::process::CommandExt as _;
use std::process::Child;
use std::time::Instant;
use windows_sys::Win32::Security::{
    ACL, ACL_REVISION, AdjustTokenPrivileges, DACL_SECURITY_INFORMATION, InitializeAcl,
    InitializeSecurityDescriptor, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_DEBUG_NAME,
    SECURITY_DESCRIPTOR, SetKernelObjectSecurity, SetSecurityDescriptorDacl,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
};
use windows_sys::Win32::System::SystemServices::SECURITY_DESCRIPTOR_REVISION;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

fn suspended_child() -> Child {
    child(None)
        .creation_flags(CREATE_SUSPENDED)
        .spawn()
        .expect("spawn")
}

#[test]
fn a_member_is_listed_counted_and_ended_with_the_job() {
    let job = JobObject::new(Limit::KillOnClose).expect("job");
    let mut child = suspended_child();
    job.assign(child.as_handle()).expect("assign");
    resume_child(&child).expect("resume");
    assert!(job.process_ids().expect("ids").contains(&child.id()));
    assert!(job.active_processes().expect("count") >= 1);
    job.terminate(7).expect("terminate");
    assert_eq!(child.wait().expect("wait").code(), Some(7i32));
}

#[test]
fn terminate_member_ends_only_processes_in_the_job() {
    let job = JobObject::new(Limit::BreakawayOk).expect("job");
    let mut outside = suspended_child();
    job.terminate_member(outside.id()).expect("outside");
    let mut inside = suspended_child();
    job.assign(inside.as_handle()).expect("assign");
    job.terminate_member(inside.id()).expect("inside");
    assert_eq!(inside.wait().expect("wait").code(), Some(1i32));
    assert!(outside.try_wait().expect("poll").is_none());
    outside.kill().expect("kill");
    let _status = outside.wait().expect("wait");
}

#[test]
fn an_empty_job_lists_nothing() {
    let job = JobObject::new(Limit::KillOnClose).expect("job");
    assert_eq!(job.process_ids().expect("ids"), Vec::<u32>::new());
    assert_eq!(job.active_processes().expect("count"), 0);
    assert_eq!(job.cpu_time().expect("cpu time"), Duration::ZERO);
}

#[test]
fn a_member_that_cannot_be_opened_is_an_error() {
    let job = JobObject::new(Limit::KillOnClose).expect("job");
    assert!(job.terminate_member(u32::MAX - 2).is_err());
}

#[test]
fn an_exited_process_cannot_be_assigned() {
    let job = JobObject::new(Limit::KillOnClose).expect("job");
    let mut child = child(Some(0i32)).spawn().expect("spawn");
    let _status = child.wait().expect("wait");
    assert!(job.assign(child.as_handle()).is_err());
}

const FAR: Duration = Duration::from_secs(3600);

#[test]
fn an_empty_job_is_empty_at_once() {
    let job = JobObject::with_completion_port(Limit::KillOnClose).expect("job");
    job.wait_empty(Instant::now() + FAR).expect("empty");
}

#[test]
fn termination_posts_zero_and_a_drained_port_still_reads_empty() {
    let job = JobObject::with_completion_port(Limit::KillOnClose).expect("job");
    let mut child = suspended_child();
    job.assign(child.as_handle()).expect("assign");
    resume_child(&child).expect("resume");
    job.terminate(7).expect("terminate");
    let port = job.port().expect("port");
    assert!(
        job.zero_message_on(port, Instant::now() + FAR)
            .expect("message")
    );
    assert_eq!(child.wait().expect("wait").code(), Some(7i32));
    job.wait_empty(Instant::now() + FAR).expect("empty");
}

#[test]
fn a_member_that_left_the_list_of_the_job_is_still_found() {
    let job = JobObject::with_completion_port(Limit::KillOnClose).expect("job");
    let mut outside = suspended_child();
    let mut inside = suspended_child();
    job.assign(inside.as_handle()).expect("assign");
    job.terminate(7).expect("terminate");
    let _ended = inside.wait().expect("wait");
    assert_eq!(job.process_ids().expect("ids"), Vec::<u32>::new());
    let found: Vec<u32> = job
        .members()
        .expect("members")
        .iter()
        .map(|member| member.0)
        .collect();
    outside.kill().expect("kill");
    let _status = outside.wait().expect("wait");
    assert_eq!(found, [inside.id()]);
}

#[test]
fn an_ended_job_leaves_no_member_running() {
    let job = JobObject::with_completion_port(Limit::KillOnClose).expect("job");
    let mut children: Vec<Child> = iter::repeat_with(suspended_child).take(16).collect();
    for child in &children {
        job.assign(child.as_handle()).expect("assign");
        resume_child(child).expect("resume");
    }
    job.end(7, Instant::now() + FAR).expect("end");
    let codes: Vec<Option<i32>> = children
        .iter_mut()
        .map(|child| child.try_wait().expect("poll")?.code())
        .collect();
    assert_eq!(codes, vec![Some(7i32); children.len()]);
}

fn succeeded(result: i32) {
    assert!(result != 0i32, "{}", io::Error::last_os_error());
}

// Why: with the debug privilege a process may open every other one, whatever its access list says.
fn drop_debug_privilege() {
    let mut raw = null_mut();
    // SAFETY: GetCurrentProcess has no preconditions.
    let me = unsafe { GetCurrentProcess() };
    // SAFETY: the pseudo handle of this process is always live and raw is writable.
    succeeded(unsafe { OpenProcessToken(me, TOKEN_ADJUST_PRIVILEGES, &raw mut raw) });
    // SAFETY: a successful call stores a new handle owned by the caller.
    let token = owned_or_last_error(unsafe { HandleOrNull::from_raw_handle(raw) }).expect("token");
    let mut debug = LUID_AND_ATTRIBUTES::default();
    // SAFETY: a null name means this machine, the privilege name is a constant and the id is writable.
    succeeded(unsafe { LookupPrivilegeValueW(null(), SE_DEBUG_NAME, &raw mut debug.Luid) });
    let disabled = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [debug],
    };
    // SAFETY: token is live, disabled holds one entry, and no previous state is asked for.
    succeeded(unsafe {
        AdjustTokenPrivileges(
            token.as_raw_handle(),
            0i32,
            &raw const disabled,
            0,
            null_mut(),
            null_mut(),
        )
    });
}

fn deny_everyone(child: &Child) {
    let mut nobody = ACL::default();
    let size = struct_size::<ACL>().expect("size");
    // SAFETY: nobody is writable for the size passed.
    succeeded(unsafe { InitializeAcl(&raw mut nobody, size, ACL_REVISION) });
    let mut security = SECURITY_DESCRIPTOR::default();
    // SAFETY: security is a writable descriptor.
    succeeded(unsafe {
        InitializeSecurityDescriptor((&raw mut security).cast(), SECURITY_DESCRIPTOR_REVISION)
    });
    // SAFETY: security is initialized, and nobody outlives it.
    succeeded(unsafe {
        SetSecurityDescriptorDacl((&raw mut security).cast(), 1i32, &raw const nobody, 0i32)
    });
    // SAFETY: child owns its process handle, which CreateProcess opened with full access, and security is initialized.
    succeeded(unsafe {
        SetKernelObjectSecurity(
            child.as_raw_handle(),
            DACL_SECURITY_INFORMATION,
            (&raw mut security).cast(),
        )
    });
}

#[test]
fn a_member_that_may_not_be_opened_is_ended_and_reported() {
    drop_debug_privilege();
    let job = JobObject::with_completion_port(Limit::KillOnClose).expect("job");
    let mut child = suspended_child();
    job.assign(child.as_handle()).expect("assign");
    deny_everyone(&child);
    let denied = open(child.id(), Access::Wait).expect_err("closed to everyone");
    assert_eq!(denied.kind(), io::ErrorKind::PermissionDenied);
    let err = job
        .end(7, Instant::now() + FAR)
        .expect_err("a member that may not be opened");
    assert_eq!(child.wait().expect("wait").code(), Some(7i32));
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    assert!(
        err.to_string()
            .contains(&format!("process {} ", child.id())),
        "{err}"
    );
}

#[test]
fn a_job_without_a_port_cannot_be_waited_on() {
    let job = JobObject::new(Limit::KillOnClose).expect("job");
    let err = job.wait_empty(Instant::now()).expect_err("no port");
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn a_live_member_at_the_deadline_is_an_error() {
    let job = JobObject::with_completion_port(Limit::KillOnClose).expect("job");
    let mut child = suspended_child();
    job.assign(child.as_handle()).expect("assign");
    let err = job.wait_empty(Instant::now()).expect_err("still running");
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    job.terminate(7).expect("terminate");
    let _status = child.wait().expect("wait");
}
