use crate::bazelrc::wrapper_argv;
use crate::config::{Config, DEFAULT_HEAP};
use crate::shared;
use crate::shim::{install_shim, old_shim, shim_args, shim_argv};
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

#[test]
fn shim_argv_puts_the_startup_flags_before_the_forwarded_args() {
    let text = "/r/bazel\r\n--output_user_root=/b/0/u\n--max_idle_secs=5\n";
    let (program, args) = shim_argv(text, &os(&["--nohome_rc", "info", "a b"])).expect("argv");
    assert_eq!(program, OsString::from("/r/bazel"));
    assert_eq!(
        args,
        os(&[
            "--output_user_root=/b/0/u",
            "--max_idle_secs=5",
            "--nohome_rc",
            "info",
            "a b"
        ])
    );
    assert_eq!(shim_argv("", &[]), None);
    assert_eq!(shim_argv("\n--x\n", &[]), None);
}

#[test]
fn shim_args_round_trip_and_reject_newlines() {
    let config = Config {
        bazel: PathBuf::from("/r/bazel"),
        heap: DEFAULT_HEAP.to_owned(),
        limit: shared::DEFAULT_LIMIT,
        outputs: None,
        remote: None,
        root: PathBuf::from("/b"),
        shared: None,
        shim: None,
        trust: Vec::new(),
        windows_symlinks: None,
    };
    let argv = wrapper_argv(&config, Path::new("/b/0/u"), Path::new("/b/0/bazelrc"));
    let text = shim_args(&argv).expect("args");
    let (program, forwarded) = shim_argv(&text, &os(&["build"])).expect("argv");
    let mut back = vec![program];
    back.extend(forwarded);
    let mut want: Vec<OsString> = argv.iter().map(OsString::from).collect();
    want.push(OsString::from("build"));
    assert_eq!(back, want);
    let error =
        shim_args(&["/r/bazel".to_owned(), "--bazelrc=/a\nb".to_owned()]).expect_err("newline");
    assert!(error.contains("line break"), "{error}");
}

#[test]
fn install_shim_replaces_a_read_only_copy_and_skips_an_identical_one() {
    let dir = dx_test_scratch::tempdir("dx-tools-testing-nested-");
    let src = dir.path().join("shim");
    fs::write(&src, "new").expect("write");
    let mut readonly = fs::metadata(&src).expect("meta").permissions();
    readonly.set_readonly(true);
    fs::set_permissions(&src, readonly.clone()).expect("chmod");
    let dst = dir.path().join("bin").join("bazel");
    fs::create_dir_all(dst.parent().expect("parent")).expect("mkdir");
    fs::write(&dst, "old").expect("write");
    fs::set_permissions(&dst, readonly).expect("chmod");
    dx_test_scratch::obey_permissions();
    fs::write(old_shim(&dst, 1), "stale").expect("write");
    install_shim(&src, &dst).expect("install");
    assert_eq!(fs::read_to_string(&dst).expect("read"), "new");
    assert!(!fs::metadata(&dst).expect("meta").permissions().readonly());
    assert!(!old_shim(&dst, 1).exists());
    let before = fs::metadata(&dst).expect("meta").modified().expect("mtime");
    install_shim(&src, &dst).expect("again");
    let after = fs::metadata(&dst).expect("meta").modified().expect("mtime");
    assert_eq!(before, after);
}
