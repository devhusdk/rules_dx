use super::lock_refresh_head;
#[cfg(unix)]
use crate::staged::Scratch;
use dx_plan::args;
use dx_process::root_lock;
use dx_testing::cli;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::fs::Permissions;
#[cfg(unix)]
#[test]
fn scratch_removal_survives_a_read_only_module_cache() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = Scratch::create("readonly").expect("scratch");
    let dir = scratch.0.join("gomodcache/pkg/mod");
    fs::create_dir_all(&dir).expect("dir");
    fs::write(dir.join("f.go"), "package f\n").expect("file");
    fs::set_permissions(&dir, Permissions::from_mode(0o500)).expect("chmod");
    let path = scratch.0.clone();
    drop(scratch);
    assert!(!path.exists(), "{path:?}");
}

#[test]
fn lock_refresh_keeps_startup_options_and_drops_the_build_mode_config() {
    let mut invocation = args::parse(&cli::strings(&["update", "--apply"])).expect("parse");
    invocation.bazel_startup_options = vec!["--output_base=/ob".to_owned()];
    let argv = root_lock::argv(&lock_refresh_head(&invocation));
    assert_eq!(argv.first().map(String::as_str), Some("bazel"));
    assert!(argv.contains(&"--output_base=/ob".to_owned()), "{argv:?}");
    assert!(
        !argv.iter().any(|arg| arg.contains("dx_build_dev")),
        "{argv:?}"
    );
}
