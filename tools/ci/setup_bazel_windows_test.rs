#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

fn script() -> std::path::PathBuf {
    dx_testing::env_file("DX_SETUP_WINDOWS_SH")
}

fn fake_cygpath(bin: &Path) {
    fs::create_dir_all(bin).expect("bin dir");
    let path = bin.join("cygpath");
    fs::write(&path, "#!/bin/sh\nshift\nprintf '%s\\n' \"$1\"\n").expect("write cygpath");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
}

fn run(work: &Path, mounts: &Path) -> (i32, String) {
    let bin = work.join("bin");
    fake_cygpath(&bin);
    let done = Command::new("bash")
        .arg(script())
        .current_dir(work)
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("GITHUB_ENV", work.join("env"))
        .env("DX_WINDOWS_MOUNTS", mounts)
        .output()
        .expect("run bash");
    let mut output = String::from_utf8_lossy(&done.stdout).into_owned();
    output.push_str(&String::from_utf8_lossy(&done.stderr));
    (done.status.code().unwrap_or(-1), output)
}

#[test]
fn a_file_or_dangling_link_where_a_directory_belongs_is_replaced() {
    let scratch = dx_test_scratch::scratch("setup_windows").unwrap();
    let work = scratch.path();
    let mounts = work.join("mounts");
    fs::create_dir_all(mounts.join("c")).expect("drive");
    fs::write(mounts.join("c/bz"), "x").expect("file");
    std::os::unix::fs::symlink(mounts.join("gone"), mounts.join("c/_bazel")).expect("link");
    let (code, output) = run(work, &mounts);
    assert_eq!(code, 0, "{output}");
    assert!(mounts.join("c/bz").is_dir(), "file replaced");
    assert!(mounts.join("c/_bazel").is_dir(), "dangling link replaced");
    assert!(!mounts.join("d").exists(), "a missing drive is left alone");
}

#[test]
fn the_output_user_root_follows_the_d_drive() {
    for (drive, expected) in [(None, "C:/bz"), (Some("d"), "D:/bz")] {
        let scratch = dx_test_scratch::scratch("setup_windows_root").unwrap();
        let work = scratch.path();
        let mounts = work.join("mounts");
        fs::create_dir_all(mounts.join("c")).expect("drive");
        if let Some(drive) = drive {
            fs::create_dir_all(mounts.join(drive)).expect("drive");
        }
        let (code, output) = run(work, &mounts);
        assert_eq!(code, 0, "{output}");
        let rc = fs::read_to_string(work.join("user.bazelrc")).expect("user.bazelrc");
        assert!(
            rc.contains(&format!("--output_user_root={expected}")),
            "{rc}"
        );
    }
}

#[test]
fn the_test_path_does_not_depend_on_the_host() {
    let mut seen = Vec::new();
    for (shell, system) in [
        ("C:\\Program Files\\Git\\usr\\bin\\bash.exe", "C:\\Windows"),
        ("D:\\tools\\git\\usr\\bin\\bash.exe", "D:\\WINNT"),
    ] {
        let scratch = dx_test_scratch::scratch("setup_windows_path").unwrap();
        let work = scratch.path();
        let mounts = work.join("mounts");
        let git = mounts.join("c/Program Files/Git/cmd");
        fs::create_dir_all(&git).expect("git dir");
        fs::write(git.join("git.exe"), "").expect("git.exe");
        let bin = work.join("bin");
        fake_cygpath(&bin);
        let done = Command::new("bash")
            .arg(script())
            .current_dir(work)
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("BAZEL_SH", shell)
            .env("SYSTEMROOT", system)
            .env("DX_WINDOWS_MOUNTS", &mounts)
            .output()
            .expect("run bash");
        assert!(done.status.success(), "{done:?}");
        let rc = fs::read_to_string(work.join("user.bazelrc")).expect("user.bazelrc");
        let line = rc
            .lines()
            .find(|line| line.contains("--test_env=PATH="))
            .expect("a test PATH line")
            .to_owned();
        seen.push(line);
    }
    assert_eq!(seen[0], seen[1], "the PATH followed the host");
    assert!(
        seen[0].contains(r"C:\\Program Files\\Git\\cmd"),
        "git.exe must stay reachable: {}",
        seen[0]
    );
}
