use crate::capture::{call_deadline, call_deadline_floor};
use crate::command::{SH_TOOLCHAIN_PATH, apply_env_at, command_head, sh_toolchain_applies};
use crate::layout::HOME_DIR;
use core::time::Duration;
use dx_path::host::Os;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

#[test]
fn call_deadline_follows_the_test_timeout_above_the_floor() {
    for (os, floor) in [(Os::Linux, 300), (Os::Macos, 300), (Os::Windows, 1500)] {
        let floor = Duration::from_secs(floor);
        assert_eq!(call_deadline_floor(os), floor);
        assert_eq!(call_deadline(os, None), floor);
        assert_eq!(call_deadline(os, Some("junk")), floor);
        assert_eq!(call_deadline(os, Some("60")), floor);
        assert_eq!(call_deadline(os, Some("3000")), Duration::from_secs(2970));
    }
    assert_eq!(
        call_deadline(Os::Linux, Some("1000")),
        Duration::from_secs(970)
    );
    assert_eq!(
        call_deadline(Os::Windows, Some("1000")),
        Duration::from_mins(25)
    );
}

#[test]
fn the_sh_toolchain_skips_linux_and_an_empty_path() {
    assert!(!sh_toolchain_applies(Os::Linux, "/bin/bash"));
    assert!(sh_toolchain_applies(Os::Macos, "/bin/bash"));
    assert!(sh_toolchain_applies(Os::Windows, "/bin/bash"));
    for os in [Os::Linux, Os::Macos, Os::Windows] {
        assert!(!sh_toolchain_applies(os, ""));
    }
}

#[test]
fn non_linux_commands_get_the_sh_toolchain_bash_and_callers_can_override_it() {
    let bazel_sh = |envs: &[(&str, &str)]| {
        let mut command = Command::new("/x");
        apply_env_at(Path::new("/h"), &mut command, envs, &[]);
        let (_, value) = command.get_envs().find(|&(key, _)| key == "BAZEL_SH")?;
        value.map(|text| text.to_string_lossy().into_owned())
    };
    let toolchain =
        sh_toolchain_applies(Os::host(), SH_TOOLCHAIN_PATH).then(|| SH_TOOLCHAIN_PATH.to_owned());
    assert_eq!(bazel_sh(&[]), toolchain);
    assert_eq!(
        bazel_sh(&[("BAZEL_SH", "/mine/bash")]).as_deref(),
        Some("/mine/bash")
    );
}

fn env_of(command: &Command, key: &str) -> Option<OsString> {
    let (_, value) = command
        .get_envs()
        .find(|&(name, _)| name == OsStr::new(key))?;
    value.map(OsStr::to_owned)
}

#[test]
fn the_command_home_is_the_slot_home_unless_the_caller_names_one() {
    let slot = Path::new("slot");
    let mut command = Command::new("dx");
    apply_env_at(slot, &mut command, &[], &[]);
    let slot_home = Some(slot.join(HOME_DIR).into_os_string());
    assert_eq!(env_of(&command, "HOME"), slot_home);
    assert_eq!(env_of(&command, "USERPROFILE"), slot_home);

    let mut caller = Command::new("dx");
    apply_env_at(slot, &mut caller, &[("HOME", "caller-home")], &[]);
    assert_eq!(env_of(&caller, "HOME"), Some(OsString::from("caller-home")));
    assert_eq!(env_of(&caller, "USERPROFILE"), slot_home);
}

#[test]
fn a_nested_call_reports_the_program_and_its_first_arguments() {
    let mut command = Command::new("/x/bin/bazel");
    let _args = command.args(["build", "--a", "--b", "--c", "--d", "--e", "//t"]);
    assert_eq!(command_head(&command), "bazel build --a --b --c --d --e");
}
