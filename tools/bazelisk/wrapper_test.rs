//! Runs tools/bazel.ps1 the way Bazelisk does, with a fake Bazel and a fake PATH.
//! `SystemRoot` stays real: `PowerShell` does not start without it.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Host {
    _dir: dx_test_scratch::TempDir,
    root: PathBuf,
    wrapper: PathBuf,
}

impl Host {
    fn command(&self, path: &[&str], args: &[&str]) -> Command {
        let mut cmd = Command::new(system32().join(r"WindowsPowerShell\v1.0\powershell.exe"));
        cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&self.wrapper)
            .args(args)
            .env(
                "PATH",
                std::env::join_paths(
                    path.iter()
                        .map(|dir| self.path(dir))
                        .chain(std::iter::once(system32())),
                )
                .expect("join PATH"),
            )
            .env("BAZEL_REAL", dx_testing::env_file("DX_FAKE_BAZEL"))
            .env_remove("BAZEL_SH")
            .env_remove("DX_BAZEL_CHILD")
            .env_remove("FAKE_BAZEL_EXIT");
        cmd
    }

    fn new(files: &[&str]) -> Self {
        let dir = dx_test_scratch::scratch("bazel-wrapper").expect("scratch directory");
        // The wrapper prints paths with backslashes; TEST_TMPDIR may use forward slashes.
        let root = PathBuf::from(dir.path().to_string_lossy().replace('/', "\\"));
        for file in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().expect("parent directory"))
                .expect("create directory");
            std::fs::write(path, "").expect("create file");
        }
        Self {
            _dir: dir,
            root,
            wrapper: dx_testing::env_file("DX_BAZEL_WRAPPER"),
        }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    fn with_dx(mut self, body: &str) -> Self {
        let tools = self.path("tools");
        std::fs::create_dir_all(&tools).expect("create tools directory");
        self.wrapper = tools.join("bazel.ps1");
        std::fs::copy(dx_testing::env_file("DX_BAZEL_WRAPPER"), &self.wrapper)
            .expect("copy wrapper");
        std::fs::write(tools.join("dx.cmd"), body.replace('\n', "\r\n")).expect("write dx.cmd");
        self
    }
}

fn system32() -> PathBuf {
    Path::new(&std::env::var("SystemRoot").expect("SystemRoot")).join("System32")
}

fn run(cmd: &mut Command) -> (Output, Vec<String>) {
    let output = cmd.output().expect("run the wrapper");
    let lines = String::from_utf8(output.stdout.clone())
        .expect("UTF-8 stdout")
        .lines()
        .map(str::to_owned)
        .collect();
    (output, lines)
}

const GIT: [&str; 3] = [
    r"Other\bash.exe",
    r"Git\cmd\git.exe",
    r"Git\usr\bin\bash.exe",
];

#[test]
fn an_unset_bazel_sh_becomes_the_git_bash_next_to_git() {
    let host = Host::new(&GIT);
    let (output, lines) = run(&mut host.command(&[r"Other", r"Git\cmd"], &["version"]));
    assert!(output.status.success(), "{output:?}");
    let git_bash = host.path(r"Git\usr\bin\bash.exe");
    assert_eq!(
        lines,
        [
            format!("BAZEL_SH={}", git_bash.display()),
            "arg=version".to_owned()
        ]
    );
}

#[test]
fn a_bazel_sh_the_user_set_is_kept() {
    let host = Host::new(&GIT);
    let mut cmd = host.command(&[r"Other", r"Git\cmd"], &[]);
    let (_, lines) = run(cmd.env("BAZEL_SH", r"D:\tools\bash.exe"));
    assert_eq!(lines, [r"BAZEL_SH=D:\tools\bash.exe"]);
}

#[test]
fn bazel_sh_stays_unset_when_git_bash_is_already_first_on_path() {
    let host = Host::new(&GIT);
    let (_, lines) = run(&mut host.command(&[r"Git\usr\bin", r"Other", r"Git\cmd"], &[]));
    assert_eq!(lines, ["BAZEL_SH="]);
}

#[test]
fn without_git_bash_only_the_wsl_launcher_warns_and_bazel_still_runs() {
    let host = Host::new(&[r"Other\bash.exe"]);
    let (output, lines) = run(&mut host.command(&[], &["info"]));
    assert!(output.status.success(), "{output:?}");
    assert_eq!(lines, ["BAZEL_SH=", "arg=info"]);
    let wsl = system32().join("bash.exe").exists();
    let warned = String::from_utf8_lossy(&output.stderr).contains("set BAZEL_SH");
    assert_eq!(warned, wsl, "{output:?}");

    let (output, _) = run(&mut host.command(&["Other"], &["info"]));
    assert!(output.status.success(), "{output:?}");
    let warned = String::from_utf8_lossy(&output.stderr).contains("set BAZEL_SH");
    assert!(!warned, "{output:?}");
}

#[test]
fn arguments_reach_bazel_unchanged() {
    let host = Host::new(&GIT);
    let args = [
        "test",
        "--disk_cache=",
        "--test_env=X=a b",
        r#"--define=q="y z""#,
        "",
        r"C:\dir with space\",
        "-c",
        "opt",
        "--",
        "%PATH%",
    ];
    let (output, lines) = run(&mut host.command(&[r"Git\cmd"], &args));
    assert!(output.status.success(), "{output:?}");
    let passed: Vec<&str> = lines
        .get(1..)
        .unwrap_or_default()
        .iter()
        .map(|line| line.strip_prefix("arg=").expect("arg= prefix"))
        .collect();
    assert_eq!(passed, args);
}

#[test]
fn the_bazel_exit_code_passes_through() {
    let host = Host::new(&GIT);
    let mut cmd = host.command(&[r"Git\cmd"], &["test"]);
    let (output, _) = run(cmd.env("FAKE_BAZEL_EXIT", "3"));
    assert_eq!(output.status.code(), Some(3));
}

fn hook(code: u8) -> String {
    format!(
        "@echo off\nif not \"%1 %2 %3 %4\"==\"worktree hook bazel --\" exit /b 9\necho hook-out\nexit /b {code}\n"
    )
}

#[test]
fn a_hook_that_passes_runs_bazel_and_keeps_its_stdout_off_bazel_stdout() {
    let host = Host::new(&GIT).with_dx(&hook(0));
    let (output, lines) = run(&mut host.command(&[r"Git\cmd"], &["info"]));
    assert!(output.status.success(), "{output:?}");
    assert_eq!(lines.get(1..).unwrap_or_default(), ["arg=info"]);
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("hook-out"), "{output:?}");
    assert!(!err.contains("running Bazel without it"), "{output:?}");
}

#[test]
fn a_refusal_or_a_stop_from_the_hook_stops_bazel() {
    for code in [77, 130, 143] {
        let host = Host::new(&GIT).with_dx(&hook(code));
        let (output, lines) = run(&mut host.command(&[r"Git\cmd"], &["build"]));
        assert_eq!(output.status.code(), Some(i32::from(code)), "{output:?}");
        assert!(lines.is_empty(), "{output:?}");
    }
}

#[test]
fn any_other_hook_failure_warns_and_runs_bazel() {
    for code in [1, 2, 3] {
        let host = Host::new(&GIT).with_dx(&hook(code));
        let (output, lines) = run(&mut host.command(&[r"Git\cmd"], &["build"]));
        assert!(output.status.success(), "{code}: {output:?}");
        assert_eq!(lines.get(1..).unwrap_or_default(), ["arg=build"], "{code}");
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(
            err.contains(&format!("failed (exit {code}); running Bazel without it")),
            "{output:?}"
        );
    }
}
