use super::*;

fn arena_defaults(vars: &[(&str, &str)], os: Os) -> Vec<(&'static str, &'static str)> {
    let get = |name: &str| {
        vars.iter()
            .find(|pair| pair.0 == name)
            .map(|pair| OsString::from(pair.1))
    };
    bazel_env_defaults(&get, os)
}

#[test]
fn bazel_env_defaults_mark_the_child_and_set_arena_max_only_when_free() {
    let child = ("DX_BAZEL_CHILD", "1");
    let arena = ("MALLOC_ARENA_MAX", "2");
    let cases: [(&[(&str, &str)], bool); 5] = [
        (&[], true),
        (&[("MALLOC_ARENA_MAX", "8")], false),
        (&[("MALLOC_ARENA_MAX", "")], false),
        (&[("GLIBC_TUNABLES", "glibc.malloc.arena_max=4")], false),
        (&[("GLIBC_TUNABLES", "glibc.malloc.tcache_count=0")], true),
    ];
    for (vars, arena_on_linux) in cases {
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            let expected = if arena_on_linux && os == Os::Linux {
                vec![child, arena]
            } else {
                vec![child]
            };
            assert_eq!(arena_defaults(vars, os), expected, "{vars:?} on {os:?}");
        }
    }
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

#[test]
fn the_bazel_child_env_applies_the_changes_dx_makes_for_bazel() {
    let host = [
        ("PATH", "/usr/bin"),
        ("BAZEL_SH", "/bin/bash"),
        ("CC", "gcc"),
    ]
    .map(|(key, value)| (OsString::from(key), OsString::from(value)));
    let changes = [
        ("PATH", EnvChange::Set(OsString::from("/git/bin;/usr/bin"))),
        ("BAZEL_SH", EnvChange::Remove),
        ("MALLOC_ARENA_MAX", EnvChange::Set(OsString::from("2"))),
    ];
    let seen = child_env(host, &changes);
    let pairs: Vec<(&str, &str)> = seen
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("CC", "gcc"),
            ("MALLOC_ARENA_MAX", "2"),
            ("PATH", "/git/bin;/usr/bin")
        ]
    );
}
