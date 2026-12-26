#![cfg(windows)]

use crate::job_object::{JobObject, Limit};
use crate::win32::{CREATE_SUSPENDED, resume_child};
use crate::win32_tests::child;
use core::iter;
use core::time::Duration;
use std::io;
use std::os::windows::io::AsHandle as _;
use std::os::windows::process::CommandExt as _;
use std::process::Child;
use std::time::Instant;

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
