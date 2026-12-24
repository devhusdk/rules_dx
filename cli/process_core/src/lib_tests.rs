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
    for program in [launcher_argv0(), "/opt/bin/bazelisk"] {
        let mut bazel = Command::new(program);
        apply_env_changes(&mut bazel, &changes);
        assert_eq!(
            envs(&bazel),
            [
                (OsString::from("BAZEL_SH"), None),
                (
                    OsString::from("MALLOC_ARENA_MAX"),
                    Some(OsString::from("2"))
                ),
            ],
            "{program}"
        );
    }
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
    #[cfg(unix)]
    let quiet = {
        use std::io::{Read as _, Write as _};

        let (mut quiet, mut typing) = io::pipe().expect("pipe");
        typing.write_all(b"k").expect("key");
        wait_for_input(&quiet).expect("a typed key ends the wait");
        quiet.read_exact(&mut [0u8]).expect("key");
        (quiet, typing)
    };
    record_interrupt(2);
    assert_eq!(interrupted(), Some(2i32));
    #[cfg(unix)]
    {
        wait_for_input(&quiet.0).expect("a stop before the check ends the wait");
        let wake = WAKE.get().expect("the first wait opened the pipe");
        fd::wait_either(&quiet.0, &wake.0).expect("a stop after the check ends the wait");
    }
}

#[test]
fn only_a_missing_or_exited_windows_process_is_not_alive() {
    let error = io::Error::from_raw_os_error;
    for (opened, alive) in [
        (Ok(Ok(true)), true),
        (Ok(Ok(false)), false),
        (Ok(Err(error(87))), true),
        (Err(error(87)), false),
        (Err(error(5)), true),
        (Err(error(8)), true),
        (Err(io::Error::other("no code")), true),
    ] {
        let case = format!("{opened:?}");
        assert_eq!(alive_on_windows(opened), alive, "{case}");
    }
}
