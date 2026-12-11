use super::test_support::install_fake_bazel;
use dx_plan::disk::WARN_BELOW_ENV;
use dx_testing::CommandExt as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MODULE: &str = "module(name = \"sample\", version = \"0.0.0\")\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";

struct Finished {
    code: Option<i32>,
    scratch: dx_test_scratch::TempDir,
    stderr: Vec<u8>,
    stdout: Vec<u8>,
}

impl Finished {
    fn context(&self) -> String {
        format!(
            "log:\n{}\nstderr:\n{}",
            fs::read_to_string(self.dir().join("bazel.log")).unwrap_or_default(),
            String::from_utf8_lossy(&self.stderr).replace('\0', "")
        )
    }

    fn dir(&self) -> &Path {
        self.scratch.path()
    }
}

fn run(name: &str, words: &[&str], probe_args: &str) -> Finished {
    let scratch = dx_test_scratch::scratch(name).unwrap();
    let base = scratch.path().to_path_buf();
    let workspace = base.join("ws");
    let bin = base.join("bin");
    let tmp = base.join("tmp");
    for dir in [&workspace, &bin, &tmp, &workspace.join(".dx")] {
        fs::create_dir_all(dir).expect("probe dir");
    }
    fs::write(workspace.join("MODULE.bazel"), MODULE).expect("module");
    fs::write(workspace.join(".dx/pins"), "0.0.0\n").expect("pin");
    fs::write(workspace.join("BUILD.bazel"), "").expect("build file");
    dx_testing::empty_git_repo(&workspace);
    install_fake_bazel(&bin);
    let output = Command::new(dx_testing::runfiles_root().join("cli/cli/dx"))
        .args(words)
        .current_dir(&workspace)
        .env_clear()
        .env("PATH", bin.as_os_str())
        .env("HOME", &base)
        .env("DX_CACHE_DIR", base.join("cache"))
        .env("TMPDIR", &tmp)
        .env(WARN_BELOW_ENV, "0")
        .env("FAKE_BEPS", &base)
        .env("FAKE_BAZEL_LOG", base.join("bazel.log"))
        .env("FAKE_PROBE", dx_testing::process_probe())
        .env("FAKE_PROBE_ARGS", probe_args)
        .env("FAKE_VERBS", "build,run,test")
        .stdin(Stdio::null())
        .run_output()
        .expect("dx runs");
    Finished {
        code: output.status.code(),
        scratch,
        stderr: output.stderr,
        stdout: output.stdout,
    }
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
    assert_eq!(text.code, Some(0i32), "{}", text.context());
    assert_eq!(zeros(&text.stdout), 0x0040_0000);
    assert_eq!(zeros(&text.stderr), 0);
    assert_eq!(run_dirs_in(text.dir()), Vec::<PathBuf>::new());

    let json = run(
        "dx-stream-json-",
        &["build", "//...", "--output=json"],
        probe,
    );
    assert_eq!(json.code, Some(0i32), "{}", json.context());
    assert_eq!(zeros(&json.stderr), 0x0040_0000);
    assert_eq!(finished_exit(&json_events(&json.stdout)), Some(0));
    assert_eq!(run_dirs_in(json.dir()), Vec::<PathBuf>::new());
}

#[test]
fn a_failed_build_keeps_its_status_and_reports_it() {
    let probe = "--stderr-text=boom --exit-code=3";
    let text = run("dx-stream-fail-", &["build", "//..."], probe);
    assert_eq!(text.code, Some(3i32), "{}", text.context());
    assert!(String::from_utf8_lossy(&text.stderr).contains("boom"));

    let json = run(
        "dx-stream-fail-json-",
        &["build", "//...", "--output=json"],
        probe,
    );
    assert_eq!(json.code, Some(3i32), "{}", json.context());
    let events = json_events(&json.stdout);
    assert!(
        events.iter().any(|event| event["code"] == "bazel_failed"),
        "{events:?}"
    );
    assert_eq!(finished_exit(&events), Some(3));
}
