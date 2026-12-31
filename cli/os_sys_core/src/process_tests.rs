use super::*;
use std::io::ErrorKind;
use std::os::unix::process::CommandExt as _;
#[cfg(target_os = "linux")]
use std::os::unix::process::ExitStatusExt;
use std::process;
use std::process::Command;
use std::process::Stdio;

#[test]
fn this_process_and_its_group_are_reachable() {
    let me = i32::try_from(process::id()).expect("pid");
    assert_eq!(probe(me), Presence::Reachable);
    if own_group() > 0i32 {
        assert_eq!(probe(-own_group()), Presence::Reachable);
    }
    assert_eq!(group_of(me).expect("getpgid"), own_group());
    assert!(own_session().expect("getsid") >= 0i32);
}

#[test]
fn a_missing_pid_is_missing() {
    assert_eq!(probe(i32::MAX - 1), Presence::Missing);
    assert_eq!(
        signal(i32::MAX - 1, SIGTERM)
            .expect_err("missing")
            .raw_os_error(),
        Some(libc::ESRCH)
    );
}

#[test]
fn pid_zero_and_unknown_signals_are_rejected() {
    assert_eq!(probe(0), Presence::Unknown);
    assert_eq!(
        signal(0, SIGTERM).expect_err("zero").kind(),
        ErrorKind::InvalidInput
    );
    let me = i32::try_from(process::id()).expect("pid");
    assert_eq!(
        signal(me, 0).expect_err("signal 0").kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn a_child_can_be_signalled_and_reaped() {
    let mut child = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .process_group(0)
        .spawn()
        .expect("cat");
    let pid = i32::try_from(child.id()).expect("pid");
    assert_eq!(group_of(pid).expect("getpgid"), pid);
    assert_eq!(stopped_by(pid).expect("waitid"), None);
    signal(-pid, SIGKILL).expect("kill");
    reap(pid).expect("waitpid");
    assert_eq!(probe(pid), Presence::Missing);
    assert!(child.try_wait().is_err(), "already reaped");
}

#[cfg(target_os = "linux")]
#[test]
fn an_unattributed_signal_reaches_the_child() {
    let mut child = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .spawn()
        .expect("cat");
    let pid = i32::try_from(child.id()).expect("pid");
    queue_unattributed(pid, SIGTERM).expect("rt_sigqueueinfo");
    let status = child.wait().expect("wait");
    assert_eq!(ExitStatusExt::signal(&status), Some(SIGTERM));
    assert_eq!(
        queue_unattributed(i32::MAX - 1, SIGTERM)
            .expect_err("missing")
            .raw_os_error(),
        Some(libc::ESRCH)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn stat_start_reads_the_twenty_second_field_after_the_name() {
    let stat = b"42 (a) b) c) S 1 42 42 0 -1 4194560 1 0 0 0 0 0 0 0 20 0 1 0 98765 1 2\n";
    assert_eq!(stat_start(stat), Some(&b"98765"[..]));
    assert_eq!(stat_start(b"42 (short) S 1"), None);
    assert_eq!(stat_start(b"no name"), None);
    assert!(start_time(process::id()).is_some());
}

#[cfg(target_os = "linux")]
#[test]
fn only_a_process_without_a_running_thread_is_a_zombie() {
    let stat = |name: &str, state: &str, threads: u32| {
        format!(
            "42 ({name}) {state} 1 42 42 0 -1 4194560 1 0 0 0 0 0 0 0 20 0 {threads} 0 987 0 0\n"
        )
    };
    assert!(stat_is_zombie(stat("cat", "Z", 1).as_bytes()));
    assert!(!stat_is_zombie(stat("cat", "Z", 3).as_bytes()));
    assert!(!stat_is_zombie(stat("cat", "S", 1).as_bytes()));
    assert!(!stat_is_zombie(stat("a) Z 1", "S", 1).as_bytes()));
    assert!(!stat_is_zombie(b"42 (short) Z 1"));
    assert!(!stat_is_zombie(b"no name"));
}

#[test]
fn a_group_runs_until_its_last_member_ends() {
    let mut leader = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .process_group(0)
        .spawn()
        .expect("leader");
    let group = i32::try_from(leader.id()).expect("pid");
    let mut member = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .process_group(group)
        .spawn()
        .expect("member");
    let other = i32::try_from(member.id()).expect("pid");
    signal(group, SIGKILL).expect("kill the leader");
    await_exit_unreaped(group).expect("the leader ends");
    let with_a_member = group_running(group);
    signal(other, SIGKILL).expect("kill the member");
    await_exit_unreaped(other).expect("the member ends");
    let with_two_zombies = group_running(group);
    let _leader_status = leader.wait().expect("reap the leader");
    let _member_status = member.wait().expect("reap the member");
    assert!(with_a_member, "a zombie leader hid its running member");
    assert!(!with_two_zombies, "zombies counted as running");
    assert!(!group_running(group));
    assert!(!group_running(1));
    assert!(!group_running(0));
}

#[test]
fn a_process_acts_for_a_user_by_its_effective_or_real_id() {
    let cases = [
        (1000, Some(1000), true),
        (0, Some(1000), true),
        (1000, None, true),
        (0, Some(0), false),
        (1001, Some(1001), false),
        (0, None, false),
    ];
    for (effective, real, want) in cases {
        assert_eq!(
            acts_for(effective, real, 1000),
            want,
            "{effective} {real:?}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn stat_cpu_ticks_adds_the_times_of_a_process_and_its_reaped_children() {
    let stat = b"42 (a) b) c) S 1 42 42 0 -1 4194560 9 9 9 9 1 20 300 4000 20 0 1 0 98765 1 2";
    assert_eq!(stat_cpu_ticks(stat), Some(4321));
    for broken in [
        &b"42 (a) S 1 42 42 0 -1 4194560 9 9 9 9 1 20 300"[..],
        b"42",
        b"",
    ] {
        assert_eq!(stat_cpu_ticks(broken), None);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_group_without_members_has_used_no_cpu_time() {
    assert_eq!(
        group_cpu_time(i32::MAX - 1).expect("cpu time"),
        Duration::ZERO
    );
}
