use super::*;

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
        use crate::lifecycle::windows_backend::RecordStop;
        use dx_os_sys::console::{CtrlEvent, CtrlHandler as _};
        assert!(!RecordStop::handle(CtrlEvent::Close));
        assert_eq!(interrupted(), None);
        assert!(RecordStop::handle(CtrlEvent::Interrupt));
        assert_eq!(interrupted(), Some(2_i32));
    }
    record_interrupt(2);
    assert_eq!(interrupted(), Some(2i32));
}
