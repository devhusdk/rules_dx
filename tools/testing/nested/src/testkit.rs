use crate::config::{Config, DEFAULT_HEAP};
#[cfg(unix)]
use crate::processes::kill_servers_in_workspaces;
use crate::reaper::{REAPER_WAITING, spawn_reaper};
use crate::shared;
use std::io::BufReader;
use std::path;
use std::path::Path;
use std::path::PathBuf;
use std::process::Child;
use std::process::Command;
use std::process::Stdio;
use std::sync::mpsc;
use std::thread;

fn runfile(var: &str) -> PathBuf {
    path::absolute(dx_testing::env_file(var)).unwrap_or_else(|error| panic!("{var}: {error}"))
}

pub(crate) fn bazel_wrapper_runfile() -> PathBuf {
    runfile("DX_TEST_NESTED_BAZEL_SHIM")
}

pub(crate) fn probe() -> PathBuf {
    runfile("DX_TEST_NESTED_PROBE")
}

pub(crate) fn probe_command(args: &[&str]) -> Command {
    let mut command = Command::new(probe());
    let _args = command.args(args);
    command
}

pub(crate) fn spawn_piped_reaper(owner: u32, home: &Path) -> Child {
    spawn_reaper(&bazel_wrapper_runfile(), owner, home, Stdio::piped()).expect("reaper")
}

#[track_caller]
pub(crate) fn reaper_waiting(reaper: &mut Child) -> thread::JoinHandle<String> {
    use std::io::BufRead as _;
    let stderr = reaper.stderr.take().expect("the reaper's stderr is piped");
    let (waiting, waited) = mpsc::sync_channel(1);
    let log = thread::spawn(move || {
        let mut log = String::new();
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if line.contains(REAPER_WAITING) && waiting.try_send(()).is_err() {
                continue;
            }
            log.push_str(&line);
            log.push('\n');
        }
        log
    });
    if let Err(error) = waited.recv_timeout(dx_test_wait::time_left()) {
        drop(reaper.kill());
        panic!(
            "the reaper did not report waiting: {error}\nreaper log:\n{}",
            log.join().unwrap_or_default()
        );
    }
    log
}

#[cfg(unix)]
#[track_caller]
pub(crate) fn exited_unreaped(pid: u32) {
    use dx_os_sys::process::await_exit_unreaped;
    let raw = i32::try_from(pid).expect("pid");
    let waited = dx_test_wait::within("the child exiting", dx_test_wait::time_left(), move || {
        await_exit_unreaped(raw)
    });
    match waited {
        Ok(Ok(())) => {}
        Ok(Err(error)) => panic!("waitid {pid}: {error}"),
        Err(error) => panic!("{error}"),
    }
}

pub(crate) fn held(args: &[&str]) -> Child {
    held_by(&mut probe_command(&[&["hold"][..], args].concat()))
}

#[cfg(target_os = "linux")]
pub(crate) fn outlives_its_main_thread(workspace: &Path) -> Child {
    let flag = format!("--workspace_directory={}", workspace.display());
    held_by(probe_command(&["linger", &flag]).current_dir(workspace))
}

fn held_by(command: &mut Command) -> Child {
    use std::io::BufRead as _;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn a held probe");
    let mut ready = String::new();
    let stdout = child
        .stdout
        .as_mut()
        .expect("the held probe's stdout is piped");
    let _read = BufReader::new(stdout)
        .read_line(&mut ready)
        .expect("read the held probe's ready line");
    assert_eq!(ready, "held\n", "the held probe exited before it was ready");
    child
}

pub(crate) fn config(root: &Path, bazel: &Path) -> Config {
    Config {
        bazel: bazel.to_path_buf(),
        heap: DEFAULT_HEAP.to_owned(),
        limit: shared::DEFAULT_LIMIT,
        outputs: None,
        remote: None,
        root: root.to_path_buf(),
        shared: None,
        shim: Some(bazel_wrapper_runfile()),
        trust: Vec::new(),
        windows_symlinks: None,
    }
}

pub(crate) fn recorder(dir: &Path) -> (PathBuf, PathBuf) {
    let bazel = dir.join(dx_path::host::host_filename("real-bazel"));
    dx_testing::copy_executable(&probe(), &bazel);
    (bazel.clone(), bazel.with_extension("log"))
}

#[cfg(unix)]
pub(crate) fn stand_in(workspace: &Path) -> Child {
    held(&[
        &format!("--workspace_directory={}", workspace.display()),
        "--output_base=/home/u/.cache/bazel/_bazel_u/abc",
    ])
}

#[cfg(unix)]
#[track_caller]
pub(crate) fn gone(pid: u32) {
    if let Err(error) = dx_test_wait::pid_gone(pid, dx_test_wait::time_left()) {
        panic!("{error}");
    }
}

#[cfg(unix)]
pub(crate) fn stop(mut child: Child, workspaces: &Path) {
    assert_eq!(kill_servers_in_workspaces(workspaces), Vec::<u32>::new());
    drop(child.wait());
}
