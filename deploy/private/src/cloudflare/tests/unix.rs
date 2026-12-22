use super::{SITE, TOKEN, env, launch, site};
use crate::cloudflare::deploy::pages_deploy_run;
use crate::cloudflare::error::PagesError;
use crate::cloudflare::scan::{pages_entry_name, pages_scan_site};
use crate::test_support::stub_tool;
use dx_testing::CommandExt as _;
use std::ffi::OsStr;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

#[test]
fn scan_follows_symlinks_to_regular_files() {
    let target = site(&[("real.txt", "12345")]);
    let dir = site(&[("index.html", "x")]);
    symlink(target.path().join("real.txt"), dir.path().join("app.txt")).expect("symlink");
    let files = pages_scan_site(dir.path()).expect("scan");
    let linked = files
        .iter()
        .find(|item| item.path == "app.txt")
        .expect("linked");
    assert_eq!(linked.size, 5);
}

#[test]
fn scan_rejects_unsafe_names_and_special_files() {
    use std::os::unix::ffi::OsStrExt as _;
    let raw = OsStr::from_bytes(b"bad\xff").to_owned();
    assert!(matches!(
        pages_entry_name(Path::new("/site"), raw).expect_err("utf8"),
        PagesError::NotUtf8 {
            dir: _dir,
            name: _name
        }
    ));
    let control = site(&[("index.html", "x"), ("a\u{1}b", "x")]);
    assert!(matches!(
        pages_scan_site(control.path()).expect_err("control"),
        PagesError::UnsafePath {
            control: true,
            rel: _rel
        }
    ));
    let slash = site(&[("index.html", "x"), ("a\\b", "x")]);
    assert!(matches!(
        pages_scan_site(slash.path()).expect_err("backslash"),
        PagesError::UnsafePath {
            control: false,
            rel: _rel
        }
    ));
    let special = site(&[("index.html", "x")]);
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let bound = Command::new(stub_tool(tools.path(), "bind-socket"))
        .current_dir(special.path())
        .run_output()
        .expect("bind socket");
    dx_testing::assert_success(&bound);
    assert!(matches!(
        pages_scan_site(special.path()).expect_err("special"),
        PagesError::Special { rel } if rel == "sock"
    ));
}

#[test]
fn signalled_wrangler_exits_nonzero() {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let wrangler = stub_tool(tools.path(), "abort");
    let site = site(&SITE);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = pages_deploy_run(
        &launch("main"),
        site.path(),
        &wrangler,
        &env(TOKEN),
        &mut out,
        &mut err,
    );
    assert_eq!(code, 1i32);
    assert_eq!(out, b"");
    let err = String::from_utf8_lossy(&err);
    assert!(err.contains("wrangler was killed by a signal;"), "{err}");
}
