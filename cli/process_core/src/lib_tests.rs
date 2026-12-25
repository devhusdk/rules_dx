use super::*;

fn envs(command: &Command) -> Vec<(&str, Option<&str>)> {
    command
        .get_envs()
        .map(|(key, value)| (key.to_str().unwrap(), value.and_then(OsStr::to_str)))
        .collect()
}

#[test]
fn bazel_is_marked_as_a_child_of_dx() {
    let mut bazel = Command::new(launcher_argv0());
    apply_bazel_env(&mut bazel);
    assert_eq!(envs(&bazel), [("DX_BAZEL_CHILD", Some("1"))]);
}

#[test]
fn bazel_env_reaches_only_bazel_and_yields_to_the_caller() {
    let vars = [
        ("BAZEL_SH", OsString::from("/pg/bash")),
        ("PATH", OsString::from("/pg/cmd")),
    ];
    for program in [launcher_argv0(), "/opt/bin/bazelisk"] {
        let mut bazel = Command::new(program);
        apply_env(&mut bazel, &vars);
        assert_eq!(
            envs(&bazel),
            [("BAZEL_SH", Some("/pg/bash")), ("PATH", Some("/pg/cmd"))],
            "{program}"
        );
    }
    let mut chosen = Command::new(launcher_argv0());
    let _: &mut Command = chosen.env("BAZEL_SH", "/mine/bash");
    apply_env(&mut chosen, &vars);
    assert_eq!(
        envs(&chosen),
        [("BAZEL_SH", Some("/mine/bash")), ("PATH", Some("/pg/cmd"))]
    );
    let mut git = Command::new("./git");
    apply_env(&mut git, &vars);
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
