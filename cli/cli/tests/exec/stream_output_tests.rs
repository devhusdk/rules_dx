use super::test_support::{SAMPLE_MODULE, install_fake_bazel};
use dx_testing::CommandExt as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

const RESTART: &str = "WARNING: Running Bazel server needs to be killed, because the following startup options are different:\n  - Only in old server: --host_jvm_args=-Dx=1\n  - Only in new server: \n";

struct Finished {
    scratch: dx_test_scratch::TempDir,
    status: ExitStatus,
    stderr: Vec<u8>,
    stdout: Vec<u8>,
}

impl Finished {
    fn context(&self) -> String {
        format!(
            "{}\nlog:\n{}\nstderr:\n{}",
            self.status,
            fs::read_to_string(self.dir().join("bazel.log")).unwrap_or_default(),
            String::from_utf8_lossy(&self.stderr).replace('\0', "")
        )
    }

    fn dir(&self) -> &Path {
        self.scratch.path()
    }
}

fn dx_command(base: &Path, words: &[&str], probe_args: &str) -> Command {
    let workspace = base.join("ws");
    let bin = base.join("bin");
    let tmp = base.join("tmp");
    for dir in [&workspace, &bin, &tmp] {
        fs::create_dir_all(dir).expect("probe dir");
    }
    fs::write(workspace.join("MODULE.bazel"), SAMPLE_MODULE).expect("module");
    fs::write(workspace.join("BUILD.bazel"), "").expect("build file");
    dx_testing::empty_git_repo(&workspace);
    install_fake_bazel(&bin);
    let mut command = Command::new(dx_testing::dx_binary());
    let _configured = command
        .args(words)
        .current_dir(&workspace)
        .env_clear()
        .env("PATH", bin.as_os_str())
        .envs(dx_testing::hermetic_vars(base))
        .env("TMPDIR", &tmp)
        .env("FAKE_BEPS", base)
        .env("FAKE_BAZEL_LOG", base.join("bazel.log"))
        .env("FAKE_PROBE", dx_testing::process_probe())
        .env("FAKE_PROBE_ARGS", probe_args)
        .env("FAKE_VERBS", "build,run,test")
        .stdin(Stdio::null());
    command
}

fn finish(scratch: dx_test_scratch::TempDir, mut command: Command) -> Finished {
    let output = command.run_output().expect("dx runs");
    Finished {
        scratch,
        status: output.status,
        stderr: output.stderr,
        stdout: output.stdout,
    }
}

fn run(name: &str, words: &[&str], probe_args: &str) -> Finished {
    let scratch = dx_test_scratch::tempdir(name);
    let command = dx_command(scratch.path(), words, probe_args);
    finish(scratch, command)
}

pub(crate) fn json_events(stdout: &[u8]) -> Vec<serde_json::Value> {
    String::from_utf8_lossy(stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("not JSON: {line}")))
        .collect()
}

pub(crate) fn finished_exit(events: &[serde_json::Value]) -> Option<i64> {
    events
        .iter()
        .find(|event| event["event"] == "command_finished")
        .and_then(|event| event["exit_code"].as_i64())
}

pub(crate) fn run_dirs_in(base: &Path) -> Vec<PathBuf> {
    fs::read_dir(base.join("tmp"))
        .expect("probe tmp")
        .map(|entry| entry.expect("tmp entry").path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("dx-run-"))
        })
        .collect()
}

fn zeros(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .fold(0, |count, &byte| count + usize::from(byte == 0))
}

#[test]
fn large_streaming_output_reaches_stdout_in_text_and_stderr_in_json() {
    let probe = "--stdout-bytes=4194304";
    let text = run("dx-stream-text-", &["build", "//..."], probe);
    assert_eq!(text.status.code(), Some(0i32), "{}", text.context());
    assert_eq!(zeros(&text.stdout), 0x0040_0000);
    assert_eq!(zeros(&text.stderr), 0);
    assert_eq!(run_dirs_in(text.dir()), Vec::<PathBuf>::new());

    let json = run(
        "dx-stream-json-",
        &["build", "//...", "--output=json"],
        probe,
    );
    assert_eq!(json.status.code(), Some(0i32), "{}", json.context());
    assert_eq!(zeros(&json.stderr), 0x0040_0000);
    assert_eq!(finished_exit(&json_events(&json.stdout)), Some(0));
    assert_eq!(run_dirs_in(json.dir()), Vec::<PathBuf>::new());
}

#[test]
fn a_failed_build_keeps_its_status_and_reports_it() {
    let probe = "--stderr-text=boom --exit-code=3";
    let text = run("dx-stream-fail-", &["build", "//..."], probe);
    assert_eq!(text.status.code(), Some(3i32), "{}", text.context());
    assert!(String::from_utf8_lossy(&text.stderr).contains("boom"));

    let json = run(
        "dx-stream-fail-json-",
        &["build", "//...", "--output=json"],
        probe,
    );
    assert_eq!(json.status.code(), Some(3i32), "{}", json.context());
    let events = json_events(&json.stdout);
    assert!(
        events.iter().any(|event| event["code"] == "bazel_failed"),
        "{events:?}"
    );
    assert_eq!(finished_exit(&events), Some(3));
}

#[test]
fn a_bazel_restart_fails_a_build_only_behind_the_shim() {
    for (shim, code, status) in [(false, 0i32, "ok"), (true, 1i32, "failed")] {
        let scratch = dx_test_scratch::tempdir("dx-stream-restart-");
        let base = scratch.path();
        let words = ["build", "//...", "--output=json"];
        let mut command = dx_command(base, &words, "--exit-code=0");
        let _warns = command
            .env("PROCESS_PROBE_CALL_LOG", base.join("call.log"))
            .env("PROCESS_PROBE_CALL_STDERR", RESTART);
        if shim {
            let _shimmed = command
                .env("DX_SHIM", "1")
                .env("BUILD_WORKSPACE_DIRECTORY", base.join("ws"));
        }
        let done = finish(scratch, command);
        assert_eq!(done.status.code(), Some(code), "{}", done.context());
        let events = json_events(&done.stdout);
        assert!(
            events.iter().any(|event| {
                event["event"] == "diagnostic" && event["rule"] == "bazel_server_restarted"
            }),
            "{events:?}"
        );
        let end = events.last().expect("events");
        assert_eq!(end["event"], "command_finished", "{events:?}");
        assert_eq!(end["exit_code"], code, "{events:?}");
        assert_eq!(end["status"], status, "{events:?}");
    }
}

#[test]
fn a_discard_from_asked_options_passes_behind_the_shim() {
    let discard =
        "WARNING: Build option --copt ('[]' -> '[-DX=1]') has changed, discarding analysis cache.";
    let cases: [(&[&str], i32); 3] = [
        (&["build", "//...", "--", "--copt=-DX=1"], 0),
        (&["build", "//...", "--release"], 0),
        (&["build", "//..."], 1),
    ];
    for (words, code) in cases {
        let scratch = dx_test_scratch::tempdir("dx-stream-asked-");
        let base = scratch.path();
        let mut command = dx_command(base, words, "--exit-code=0");
        let _shimmed = command
            .env("PROCESS_PROBE_CALL_LOG", base.join("call.log"))
            .env("PROCESS_PROBE_CALL_STDERR", discard)
            .env("DX_SHIM", "1")
            .env("BUILD_WORKSPACE_DIRECTORY", base.join("ws"));
        let done = finish(scratch, command);
        assert_eq!(
            done.status.code(),
            Some(code),
            "{words:?}: {}",
            done.context()
        );
    }
}
