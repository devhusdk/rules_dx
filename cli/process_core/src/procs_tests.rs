use crate::procs::*;
use core::time::Duration;
use dx_os_sys::process::await_exit_unreaped;
use std::process::{self, Command, ExitStatus};

#[test]
fn this_process_is_alive_and_a_reaped_child_is_not() {
    let _fork = dx_testing::forking();
    assert!(pid_alive(process::id()));
    let mut child = Command::new(dx_testing::process_probe())
        .spawn()
        .expect("spawn");
    let pid = child.id();
    let _: ExitStatus = child.wait().expect("wait");
    assert!(!pid_alive(pid));
}

#[test]
fn a_pid_that_does_not_exist_is_not_alive() {
    assert!(!pid_alive(u32::MAX - 7));
}

#[cfg(windows)]
#[test]
fn an_exited_child_with_an_open_handle_is_not_alive() {
    let _fork = dx_testing::forking();
    let mut child = Command::new("cmd")
        .args(["/C", "exit 0"])
        .spawn()
        .expect("spawn");
    let pid = child.id();
    dx_test_wait::pid_gone(pid, Duration::from_secs(30)).unwrap();
    assert!(!pid_alive(pid));
    let _: ExitStatus = child.wait().expect("wait");
}

#[cfg(windows)]
#[test]
fn a_child_that_exited_with_259_is_not_alive() {
    let _fork = dx_testing::forking();
    let mut child = Command::new("cmd")
        .args(["/C", "exit 259"])
        .spawn()
        .expect("spawn");
    let pid = child.id();
    let _: ExitStatus = child.wait().expect("wait");
    assert!(!pid_alive(pid));
}

#[cfg(windows)]
#[test]
fn the_live_table_has_this_process_and_its_parent() {
    assert_eq!(boot_id(), None);
    let own = process::id();
    let table = process_table();
    let (_, parent, _) = table
        .iter()
        .find(|(pid, _, _)| *pid == own)
        .expect("own pid");
    assert!(table.iter().any(|(pid, _, _)| pid == parent));
}

#[cfg(windows)]
#[test]
fn command_lines_see_a_child_with_a_marker_and_memory() {
    let _fork = dx_testing::forking();
    let mut child = Command::new("cmd")
        .args(["/K", "echo ready& rem dx-procs-marker"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn");
    let pid = child.id();
    let stdout = child.stdout.take().expect("stdout");
    let ready = dx_test_wait::within(
        "cmd running",
        Duration::from_secs(30),
        move || {
            let mut line = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(stdout), &mut line)
                .map(|_| line)
        },
    )
    .unwrap()
    .expect("read cmd output");
    assert!(ready.starts_with("ready"), "{ready:?}");
    let found = command_lines().into_iter().find(|info| info.pid == pid);
    child.kill().expect("kill");
    let _: ExitStatus = child.wait().expect("wait");
    let info = found.expect("child listed");
    assert!(info.command_line.contains("dx-procs-marker"));
    assert!(info.rss_bytes > 0);
}

#[test]
fn this_process_has_a_stable_start_time() {
    let first = start_time(process::id());
    assert!(first.is_some());
    assert_eq!(first, start_time(process::id()));
}

#[cfg(target_os = "macos")]
#[test]
fn start_time_has_microseconds_after_the_seconds() {
    let start = start_time(process::id()).expect("start");
    let (secs, micros) = start.split_once('.').expect("seconds and microseconds");
    assert!(secs.parse::<u64>().expect("seconds") > 0);
    assert_eq!(micros.len(), 6);
    assert_eq!(start_time(u32::MAX), None);
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
#[test]
fn start_time_runs_ps_in_the_c_locale() {
    let command = start_time_command(process::id());
    assert!(
        command
            .get_envs()
            .any(|(key, value)| key == "LC_ALL" && value == Some(std::ffi::OsStr::new("C")))
    );
}

#[cfg(unix)]
#[test]
fn procargs_take_argc_arguments_after_the_padded_path() {
    let mut buffer = 2i32.to_ne_bytes().to_vec();
    buffer.extend_from_slice(b"/bin/java\0\0\0java\0--workspace_directory=/w a\0HOME=/h\0");
    assert_eq!(
        parse_procargs(&buffer).as_deref(),
        Some("java\0--workspace_directory=/w a")
    );
    assert_eq!(parse_procargs(buffer.get(..6).expect("prefix")), None);
}

#[cfg(unix)]
#[test]
fn the_command_line_table_has_this_process() {
    let own = process::id();
    let table = command_line_table();
    let entry = table
        .iter()
        .find(|candidate| candidate.0 == own)
        .expect("own pid");
    assert!(entry.1.chars().next().is_some());
}

#[cfg(unix)]
#[test]
fn an_unreaped_child_is_a_zombie() {
    let _fork = dx_testing::forking();
    let mut child = Command::new(dx_testing::process_probe())
        .spawn()
        .expect("spawn");
    let pid = child.id();
    let raw = i32::try_from(pid).expect("pid fits");
    dx_test_wait::within(
        "the child exiting",
        Duration::from_secs(30),
        move || await_exit_unreaped(raw),
    )
    .unwrap()
    .expect("waitid");
    assert!(zombie(pid), "no zombie");
    assert!(!zombie(process::id()));
    let _: ExitStatus = child.wait().expect("wait");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_child_names_this_process_as_its_parent() {
    let _fork = dx_testing::forking();
    let mut child = Command::new(dx_testing::process_probe())
        .arg("--sleep-ms=60000")
        .spawn()
        .expect("spawn");
    let found = parent_and_name(child.id());
    drop(child.kill());
    let _: ExitStatus = child.wait().expect("wait");
    let (parent, name) = found.expect("the child is listed");
    assert_eq!(parent, process::id());
    assert!(name.chars().next().is_some());
}

#[cfg(unix)]
#[test]
fn a_pid_that_does_not_exist_has_no_parent() {
    assert_eq!(parent_and_name(u32::MAX - 7), None);
}

#[cfg(unix)]
#[test]
fn the_stat_line_gives_the_parent_and_a_name_with_spaces_and_parens() {
    assert_eq!(
        parse_stat_parent("42 (my (odd) name) S 7 42 42 0 -1"),
        Some((7, "my (odd) name".to_owned()))
    );
    assert_eq!(parse_stat_parent("42 (sh) S"), None);
    assert_eq!(parse_stat_parent("garbage"), None);
}
