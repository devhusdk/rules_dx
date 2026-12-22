use dx_error::notice::NoticeCode;
use std::path::PathBuf;

use dx_worktree::ops::{Added, Released, Warning};

use super::support::{added, with};
use crate::hook::{create_output, remove_output};

fn render_create(added: &Added) -> (i32, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = create_output(&mut out, &mut err, added);
    (
        code,
        String::from_utf8(out).expect("utf8"),
        String::from_utf8(err).expect("utf8"),
    )
}

#[test]
fn hook_create_prints_only_the_path_and_warns_on_stderr() {
    let (code, text, stderr) = render_create(&added());
    assert_eq!(code, 0i32);
    assert_eq!(text, "/cache/slots/3\n");
    assert_eq!(
        stderr,
        "dx worktree: cannot fetch origin, using local refs: offline\n"
    );
}

fn render_remove(released: Option<&Released>) -> (i32, String) {
    let mut err = Vec::new();
    let code = remove_output(&mut err, released);
    (code, String::from_utf8(err).expect("utf8"))
}

#[test]
fn hook_remove_writes_every_warning_in_order_and_none_without_warnings() {
    let mut released = Released::new(
        false,
        Some("x".to_owned()),
        PathBuf::from("/cache/slots/4"),
        false,
        Some(4),
        vec![
            Warning::new(NoticeCode::DiskLow, "low disk: 1 GiB free".to_owned()),
            Warning::new(NoticeCode::DiskLow, "second".to_owned()),
        ],
    );
    let (code, stderr) = render_remove(Some(&released));
    assert_eq!(code, 0i32);
    assert_eq!(
        stderr,
        "dx worktree: low disk: 1 GiB free\ndx worktree: second\n"
    );
    released.warnings.clear();
    assert_eq!(render_remove(Some(&released)), (0i32, String::new()));
    assert_eq!(render_remove(None), (0i32, String::new()));
}

#[test]
fn hook_create_writes_every_warning_in_order_and_none_without_warnings() {
    let mut warned = added();
    warned.warnings.push(Warning::new(
        NoticeCode::DiskLow,
        "low disk: 1 GiB free; removed 2 output bases; 9 GiB free now".to_owned(),
    ));
    let (code, text, stderr) = render_create(&warned);
    assert_eq!(code, 0i32);
    assert_eq!(text, "/cache/slots/3\n");
    assert_eq!(
        stderr,
        "dx worktree: cannot fetch origin, using local refs: offline\n\
         dx worktree: low disk: 1 GiB free; removed 2 output bases; 9 GiB free now\n"
    );
    let quiet = with(added(), |item0: &mut Added| {
        item0.warnings = Vec::new();
    });
    let (quiet_code, quiet_out, quiet_err) = render_create(&quiet);
    assert_eq!(quiet_code, 0i32);
    assert_eq!(quiet_out, "/cache/slots/3\n");
    assert_eq!(quiet_err, "");
}
