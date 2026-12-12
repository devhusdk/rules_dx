use super::output_bases::{
    find_output_bases, output_base_idle, output_base_used, scan_output_bases,
};
use super::{Host as _, OutputBase, SYSTEM, Server};
use core::slice;
use core::time::Duration;
use std::fs;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time;

#[test]
fn output_bases_are_found_by_their_workspace_marker() {
    let scratch = dx_test_scratch::tempdir("dx-wt-bases-");
    let root = scratch.path().join("root");
    fs::create_dir_all(root.join("install")).expect("install");
    fs::create_dir_all(root.join("aaa")).expect("base");
    fs::write(root.join("aaa").join("DO_NOT_BUILD_HERE"), "/gone/ws\n").expect("marker");
    fs::write(root.join("aaa").join("lock"), "").expect("lock");
    let bases = scan_output_bases(&[root.clone(), root.clone(), scratch.path().join("none")]);
    assert_eq!(
        bases,
        vec![OutputBase {
            dir: root.join("aaa"),
            workspace: PathBuf::from("/gone/ws"),
        }]
    );
}

#[test]
fn a_marker_without_lock_or_execroot_is_not_an_output_base() {
    let scratch = dx_test_scratch::tempdir("dx-wt-shape-");
    let root = scratch.path().join("root");
    for name in ["bare", "built"] {
        fs::create_dir_all(root.join(name)).expect("dir");
        fs::write(root.join(name).join("DO_NOT_BUILD_HERE"), "/gone/ws\n").expect("marker");
    }
    fs::create_dir_all(root.join("built").join("execroot")).expect("execroot");
    let found: Vec<PathBuf> = find_output_bases(slice::from_ref(&root), 2)
        .into_iter()
        .map(|base| base.dir)
        .collect();
    assert_eq!(found, vec![root.join("built")]);
}

pub(super) fn aged(path: &Path, secs: u64) {
    let file = File::options().write(true).open(path).expect("open");
    file.set_modified(
        time::UNIX_EPOCH
            .checked_add(Duration::from_secs(secs))
            .expect("time"),
    )
    .expect("set time");
}

#[test]
fn a_missing_lock_file_is_unknown_and_use_follows_the_newest_file() {
    let scratch = dx_test_scratch::tempdir("dx-wt-used-");
    let base = scratch.path().join("base");
    fs::create_dir_all(&base).expect("base");
    assert_eq!(output_base_idle(&base), None);
    assert_eq!(output_base_used(&base), None);
    fs::write(base.join("lock"), "").expect("lock");
    fs::write(base.join("command.log"), "").expect("log");
    aged(&base.join("lock"), 100);
    aged(&base.join("command.log"), 300);
    assert_eq!(output_base_used(&base), Some(300));
    let server = Server {
        pid: 1,
        rss_bytes: 0,
        workspace: None,
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    };
    assert_eq!(SYSTEM.server_idle(&server), None);
    assert_eq!(SYSTEM.server_last_used(&server), None);
}

#[cfg(target_os = "linux")]
mod linux {
    use crate::host::output_bases::output_base_idle;
    use std::fs;
    use std::fs::File;

    #[test]
    fn the_idle_probe_ignores_flock() {
        let scratch = dx_test_scratch::tempdir("dx-wt-idle-");
        let base = scratch.path().join("base");
        fs::create_dir_all(&base).expect("base");
        let lock = base.join("lock");
        fs::write(&lock, "").expect("lock");
        assert_eq!(output_base_idle(&base), Some(true));

        let flocked = File::open(&lock).expect("open");
        flocked.try_lock().expect("flock");
        assert_eq!(output_base_idle(&base), Some(true));
        drop(flocked);
        assert_eq!(output_base_idle(&base), Some(true));
    }
}
