#[cfg(unix)]
use crate::staged::Scratch;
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
