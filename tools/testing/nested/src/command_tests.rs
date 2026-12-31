use crate::capture::{
    SERVER_LOG_LINES, call_deadline, call_deadline_floor, capture, output_within,
};
use crate::command::{apply_env_at, command_head, sh_toolchain_applies, toolchain_bash};
use crate::layout::HOME_DIR;
use crate::testkit::probe_command;
use core::time::Duration;
use dx_path::host::Os;
use std::env;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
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
fn a_stopped_command_reports_what_it_printed() {
    let scratch = dx_test_scratch::tempdir("dx-nested-stopped-");
    let started = scratch.path().join("started");
    let mut command = probe_command(&["stall", &dx_testing::path_text(&started)]);
    let error = output_within(&mut command, Duration::from_hours(1), &|| {
        started.exists().then_some(15i32)
    })
    .expect_err("the command is stopped");
    assert!(
        error.ends_with("after printing:\nbuilt\nfetching\n"),
        "{error}"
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
        value.map(PathBuf::from)
    };
    assert_eq!(bazel_sh(&[]), toolchain_bash());
    assert_eq!(
        bazel_sh(&[("BAZEL_SH", "/mine/bash")]),
        Some(PathBuf::from("/mine/bash"))
    );
}

#[cfg(windows)]
#[test]
fn windows_commands_run_the_bash_in_the_runfiles_so_dx_downloads_none() {
    let bash = toolchain_bash().expect("the Windows sh toolchain has a shell file");
    assert!(bash.is_file(), "{}", bash.display());
}

fn env_of(command: &Command, key: &str) -> Option<OsString> {
    let (_, value) = command
        .get_envs()
        .find(|&(name, _)| name == OsStr::new(key))?;
    value.map(OsStr::to_owned)
}

#[cfg(windows)]
#[test]
fn windows_commands_find_the_powershell_bazel_patches_repos_with() {
    let mut command = Command::new("bazel");
    apply_env_at(Path::new("slot"), &mut command, &[], &[]);
    let path = env_of(&command, "PATH").expect("PATH");
    let found = env::split_paths(&path).any(|dir| dir.join("powershell.exe").is_file());
    assert!(found, "{}", path.display());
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
fn an_instrumented_nested_program_writes_no_profile_into_its_workspace() {
    let mut command = Command::new("dx");
    apply_env_at(Path::new("slot"), &mut command, &[], &[]);
    let profile = env_of(&command, "LLVM_PROFILE_FILE");
    let outer = env::var_os("LLVM_PROFILE_FILE");
    let slot = Path::new("slot").join("%m.profraw").into_os_string();
    assert_eq!(profile, outer.is_none().then_some(slot));
}

#[test]
fn a_nested_call_reports_the_program_and_its_first_arguments() {
    let mut command = Command::new("/x/bin/bazel");
    let _args = command.args(["build", "--a", "--b", "--c", "--d", "--e", "//t"]);
    assert_eq!(command_head(&command), "bazel build --a --b --c --d --e");
}

#[test]
fn an_abruptly_terminated_server_appends_its_logs_to_the_run() {
    let dir = dx_test_scratch::tempdir("nested-crash-");
    let base = dir.path().join("base");
    fs::create_dir_all(base.join("server")).expect("server dir");
    let jvm_out = base.join("server").join("jvm.out");
    let jvm_lines: Vec<String> = (0..=SERVER_LOG_LINES)
        .map(|line| format!("jvm line {line}"))
        .collect();
    fs::write(&jvm_out, jvm_lines.join("\n")).expect("jvm.out");
    fs::write(
        base.join("java.log"),
        "java.lang.OutOfMemoryError: Java heap space\n",
    )
    .expect("java.log");
    let crash = format!(
        "Server terminated abruptly (error code: 14, error message: 'Socket closed', log file: '{}')",
        jvm_out.display()
    );
    let run = capture(probe_command(&["emit", &crash, "33"]), "bazel");
    assert_eq!(run.status.code(), Some(33));
    let stderr: Vec<&str> = run.stderr.lines().collect();
    assert!(stderr.contains(&"java.lang.OutOfMemoryError: Java heap space"));
    assert!(stderr.contains(&format!("jvm line {SERVER_LOG_LINES}").as_str()));
    assert!(stderr.contains(&"jvm line 1"));
    assert!(!stderr.contains(&"jvm line 0"));
}

#[test]
fn a_run_without_a_crashed_server_keeps_its_output() {
    let run = capture(probe_command(&["emit", "Build completed", "0"]), "bazel");
    assert_eq!(run.stderr.trim_end(), "Build completed");
}

#[test]
#[should_panic(expected = "WARNING: Option 'experimental_x' is deprecated: Use --x instead")]
fn a_run_that_passes_a_deprecated_option_fails() {
    let _run = capture(
        probe_command(&[
            "emit",
            "WARNING: Option 'experimental_x' is deprecated: Use --x instead",
            "0",
        ]),
        "bazel",
    );
}

#[test]
#[should_panic(expected = "WARNING: Flag --nox is deprecated. Use --x=false instead.")]
fn a_run_that_passes_a_deprecated_negation_fails() {
    let _run = capture(
        probe_command(&[
            "emit",
            "WARNING: Flag --nox is deprecated. Use --x=false instead.",
            "0",
        ]),
        "bazel",
    );
}

#[test]
fn a_crashed_server_with_missing_logs_says_so() {
    let dir = dx_test_scratch::tempdir("nested-crash-missing-");
    let jvm_out = dir.path().join("base").join("server").join("jvm.out");
    let crash = format!(
        "Server terminated abruptly (error code: 14, error message: 'Socket closed', log file: '{}')",
        jvm_out.display()
    );
    let run = capture(probe_command(&["emit", &crash, "33"]), "bazel");
    assert!(
        run.stderr
            .lines()
            .any(|line| line.starts_with(&format!("cannot read {}", jvm_out.display()))),
        "{}",
        run.stderr
    );
}
