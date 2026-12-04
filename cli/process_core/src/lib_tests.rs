use super::*;
use std::io;
#[cfg(unix)]
use std::os::unix::fs::symlink;
#[cfg(windows)]
use std::os::windows::fs::{symlink_dir, symlink_file};

/// Links `link` to `target`, a directory link on Windows when the target is a directory.
fn link(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return symlink(target, link);
    #[cfg(windows)]
    return match target.is_dir() {
        true => symlink_dir(target, link),
        false => symlink_file(target, link),
    };
}

fn arena_defaults(vars: &[(&str, &str)], linux: bool) -> Vec<(&'static str, &'static str)> {
    let get = |name: &str| {
        vars.iter()
            .find(|pair| pair.0 == name)
            .map(|pair| OsString::from(pair.1))
    };
    bazel_env_defaults(&get, linux)
}

#[test]
fn bazel_env_defaults_mark_the_child_and_set_arena_max_only_when_free() {
    let child = ("DX_BAZEL_CHILD", "1");
    let default = vec![child, ("MALLOC_ARENA_MAX", "2")];
    assert_eq!(arena_defaults(&[], true), default);
    assert_eq!(arena_defaults(&[("MALLOC_ARENA_MAX", "8")], true), [child]);
    assert_eq!(arena_defaults(&[("MALLOC_ARENA_MAX", "")], true), [child]);
    assert_eq!(
        arena_defaults(&[("GLIBC_TUNABLES", "glibc.malloc.arena_max=4")], true),
        [child]
    );
    assert_eq!(
        arena_defaults(&[("GLIBC_TUNABLES", "glibc.malloc.tcache_count=0")], true),
        default
    );
    assert_eq!(arena_defaults(&[], false), [child]);
}

#[test]
fn make_writable_clears_read_only_entries_but_not_through_links() {
    let scratch = dx_test_scratch::scratch("dx-writable-tree-").unwrap();
    let tree = scratch.path().join("tree");
    let outside = scratch.path().join("outside.txt");
    fs::create_dir_all(&tree).expect("tree");
    let read_only = |path: &Path| {
        fs::metadata(path)
            .expect("entry")
            .permissions()
            .readonly()
    };
    let set_read_only = |path: &Path| {
        fs::write(path, "x").expect("file");
        let mut permissions = fs::metadata(path).expect("file").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).expect("read-only");
    };
    set_read_only(&tree.join("f"));
    set_read_only(&outside);
    link(&outside, &tree.join("link")).expect("link");
    make_writable(&tree);
    assert!(!read_only(&tree.join("f")));
    assert!(read_only(&outside), "a link target keeps its mode");
    make_writable(&outside);
    fs::remove_dir_all(&tree).expect("remove");
    scratch.close().expect("cleanup");
}

#[test]
fn make_writable_ignores_a_missing_path() {
    let scratch = dx_test_scratch::scratch("dx-writable-missing-").unwrap();
    make_writable(&scratch.path().join("absent"));
}

#[test]
fn bazel_env_changes_reach_only_bazel_and_yield_to_the_caller() {
    let changes = [
        ("MALLOC_ARENA_MAX", EnvChange::Set(OsString::from("2"))),
        ("BAZEL_SH", EnvChange::Remove),
    ];
    let envs = |command: &Command| -> Vec<(OsString, Option<OsString>)> {
        command
            .get_envs()
            .map(|(key, value)| (key.to_owned(), value.map(OsStr::to_owned)))
            .collect()
    };
    let mut bazel = Command::new(launcher_argv0());
    apply_env_changes(&mut bazel, &changes);
    assert_eq!(
        envs(&bazel),
        [
            (OsString::from("BAZEL_SH"), None),
            (
                OsString::from("MALLOC_ARENA_MAX"),
                Some(OsString::from("2"))
            ),
        ]
    );
    let mut chosen = Command::new(launcher_argv0());
    let _: &mut Command = chosen.env("MALLOC_ARENA_MAX", "8");
    apply_env_changes(&mut chosen, &changes);
    assert_eq!(
        envs(&chosen),
        [
            (OsString::from("BAZEL_SH"), None),
            (
                OsString::from("MALLOC_ARENA_MAX"),
                Some(OsString::from("8"))
            ),
        ]
    );
    let mut git = Command::new("./git");
    apply_env_changes(&mut git, &changes);
    assert_eq!(envs(&git), []);
}

#[test]
fn a_recorded_stop_signal_is_reported_with_its_exit_code() {
    assert_eq!(interrupted(), None);
    #[cfg(windows)]
    {
        use crate::lifecycle::test_exports::RecordStop;
        use dx_os_sys::console::{CtrlEvent, CtrlHandler};
        assert!(!RecordStop::handle(CtrlEvent::Close));
        assert_eq!(interrupted(), None);
        assert!(RecordStop::handle(CtrlEvent::C));
        assert_eq!(interrupted(), Some(2_i32));
    }
    record_interrupt(2);
    assert_eq!(interrupted(), Some(2_i32));
}
