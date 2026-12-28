use std::io;

use dx_error::code::ErrorCode;
use dx_worktree::WorktreeError;

use super::support::parsed;
use crate::event::fail;

#[test]
fn stopped_error_reports_cancelled_with_128_plus_signal() {
    let invocation = parsed(&["worktree", "list", "--disk"]);
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = fail(&invocation, &mut out, &mut err, &WorktreeError::stopped(15));
    assert_eq!(code, 143i32);
    assert_eq!(
        String::from_utf8(err).expect("utf8"),
        format!(
            "dx: cancelled: stopped by signal 15\n{}\n{}\n",
            ErrorCode::Cancelled.explanation(),
            ErrorCode::Cancelled.next()
        )
    );
}

#[test]
fn failures_report_the_code_of_the_worktree_error_and_its_next_step() {
    let invocation = parsed(&["worktree", "list"]);
    for (error, want_code, want_line, code) in [
        (
            WorktreeError::from(io::Error::other("disk gone")),
            1i32,
            "dx: io_failed: disk gone",
            ErrorCode::IoFailed,
        ),
        (
            WorktreeError::usage(ErrorCode::NotASlot, "/tmp/x is not a slot"),
            2i32,
            "dx: not_a_slot: /tmp/x is not a slot",
            ErrorCode::NotASlot,
        ),
    ] {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let exit = fail(&invocation, &mut out, &mut err, &error);
        assert_eq!(exit, want_code);
        assert_eq!(
            String::from_utf8(err).expect("utf8"),
            format!("{want_line}\n{}\n{}\n", code.explanation(), code.next())
        );
    }
}
