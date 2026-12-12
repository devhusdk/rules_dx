#[cfg(windows)]
use crate::lifecycle::{TerminalJob, attached_targets, install_console_stop};
use crate::lifecycle::{backend, console_stop_signal, env_key};
use dx_os_sys::console::CtrlEvent;
#[cfg(unix)]
use dx_os_sys::errno;
use dx_path::host::Os;
use std::ffi::OsString;
#[cfg(unix)]
use std::io;

#[cfg(windows)]
#[test]
fn attached_targets_is_none_without_a_console() {
    assert_eq!(attached_targets(1, Some(&[2, 3]), &[]), None);
}

#[cfg(windows)]
#[test]
fn attached_targets_is_none_without_a_member_list() {
    assert_eq!(attached_targets(1, None, &[2, 3]), None);
}

#[cfg(windows)]
#[test]
fn attached_targets_never_includes_dx() {
    assert_eq!(attached_targets(1, Some(&[1, 2]), &[1, 2]), Some(vec![2]));
}

#[cfg(windows)]
#[test]
fn attached_targets_skips_members_outside_the_console() {
    assert_eq!(attached_targets(1, Some(&[2, 9]), &[1, 2]), Some(vec![2]));
}

#[cfg(windows)]
#[test]
fn attached_targets_is_the_intersection_in_any_order() {
    assert_eq!(
        attached_targets(1, Some(&[5, 4, 3]), &[3, 9, 5]),
        Some(vec![5, 3])
    );
}

#[cfg(windows)]
#[test]
fn windows_has_no_terminal_job_and_no_signals() {
    install_console_stop().expect("install the console handler");
    assert!(TerminalJob::start().is_none());
    backend::send_kill(1);
    assert!(!backend::tree_alive(1));
}

#[test]
fn console_ctrl_c_and_break_act_as_sigint() {
    assert_eq!(console_stop_signal(CtrlEvent::Interrupt), Some(2i32));
    assert_eq!(console_stop_signal(CtrlEvent::Break), Some(2i32));
    for other in [CtrlEvent::Close, CtrlEvent::Logoff, CtrlEvent::Shutdown] {
        assert_eq!(console_stop_signal(other), None);
    }
}

#[cfg(unix)]
#[test]
fn sending_a_signal_keeps_the_callers_errno() {
    const EINTR: i32 = 4;
    errno::set(EINTR);
    backend::send(i32::MAX - 1, 15);
    assert_eq!(io::Error::last_os_error().raw_os_error(), Some(EINTR));
}

#[test]
fn env_names_fold_case_only_on_windows() {
    for (os, expected) in [
        (Os::Linux, "Path"),
        (Os::Macos, "Path"),
        (Os::Windows, "PATH"),
    ] {
        assert_eq!(
            env_key(&OsString::from("Path"), os),
            OsString::from(expected),
            "{os:?}"
        );
    }
}
