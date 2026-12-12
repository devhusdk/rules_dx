use crate::qualify::{host_msvc_denies, lock_differs, windows_run_account};
use dx_path::host::Os;
use std::path::PathBuf;

#[test]
fn lock_differs_accepts_the_same_lock() {
    assert!(!lock_differs("{\"a\": 1}\n", "{\"a\": 1}\n"));
}

#[test]
fn lock_differs_reports_a_different_lock() {
    assert!(lock_differs("{\"a\": 1}\n", "{\"a\": 2}\n"));
}

#[test]
fn lock_differs_ignores_crlf() {
    assert!(!lock_differs("a\r\nb\r\n", "a\nb\n"));
}

#[test]
fn run_accounts_fit_the_account_limit_and_differ() {
    let one = windows_run_account("dx-hermetic-1-0");
    assert_eq!(one.len(), 20);
    assert!(one.starts_with("dxh-"));
    assert_ne!(one, windows_run_account("dx-hermetic-1-1"));
    assert_eq!(one, windows_run_account("dx-hermetic-1-0"));
}

#[test]
fn host_msvc_denies_is_empty_off_windows() {
    assert_eq!(host_msvc_denies(Os::Linux, true), Vec::<PathBuf>::new());
    assert_eq!(host_msvc_denies(Os::Macos, true), Vec::<PathBuf>::new());
    assert_eq!(host_msvc_denies(Os::Windows, false), Vec::<PathBuf>::new());
}
