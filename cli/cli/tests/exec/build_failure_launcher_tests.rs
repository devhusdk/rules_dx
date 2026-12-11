use super::test_support::{encode_bep, printf_octal};
use dx_plan::disk::WARN_BELOW_ENV;
use dx_testing::CommandExt as _;
use std::fs;
use std::process::{Command, Stdio};

const MODULE: &str = "module(name = \"acme_renamed\", version = \"1.2.3\")\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";
const FAKE_BAZEL: &str = r#"#!/bin/sh
case " $* " in *" build "*|*" test "*|*" coverage "*) ;; *) exit 0 ;; esac
for arg in "$@"; do
  case "$arg" in --build_event_binary_file=*) bep="${arg#--build_event_binary_file=}" ;; esac
done
printf "$FAKE_BEP" > "$bep"
exit 1
"#;
const DIAGNOSTIC: &str = r#"{"$message_type":"diagnostic","message":"cannot find value `y` in this scope","code":{"code":"E0425","explanation":null},"level":"error","spans":[{"file_name":"ünï/src/main.rs","byte_start":30,"byte_end":31,"line_start":3,"line_end":3,"column_start":5,"column_end":6,"is_primary":true,"text":[],"label":"not found in this scope","suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[{"message":"a local variable with a similar name exists: `x`","level":"help","spans":[],"children":[]}],"rendered":null}"#;
const SIGNALLED_BAZEL: &str = r#"#!/bin/sh
case " $* " in *" build "*) kill -KILL $$ ;; esac
exit 0
"#;

fn run(verb: &str) -> (Option<i32>, String, String) {
    let (code, out, err, _) = run_with(verb, &["--output=json"]);
    (code, out, err)
}

fn run_with(verb: &str, flags: &[&str]) -> (Option<i32>, String, String, Option<String>) {
    let scratch = dx_test_scratch::scratch("dx-failure-launcher-").unwrap();
    let base = scratch.path().to_path_buf();
    let workspace = base.join("ws");
    let bin = base.join("bin");
    let tmp = base.join("tmp");
    for dir in [&workspace, &bin, &tmp, &workspace.join(".dx")] {
        fs::create_dir_all(dir).expect("dir");
    }
    fs::write(workspace.join("MODULE.bazel"), MODULE).expect("module");
    fs::write(workspace.join(".dx/pins"), "0.0.0\n").expect("pin");
    fs::write(workspace.join("BUILD.bazel"), "").expect("build file");
    dx_testing::empty_git_repo(&workspace);
    let stderr_file = base.join("action-stderr");
    fs::write(&stderr_file, format!("{DIAGNOSTIC}\n")).expect("stderr");
    let bep = serde_json::json!({
        "id": {"actionCompleted": {
            "primaryOutput": "bazel-out/k8-fastbuild/bin/\u{fc}n\u{ef}/bin",
            "label": "//\u{fc}n\u{ef}:bin",
            "configuration": {"id": "cfg1"},
        }},
        "action": {
            "success": false,
            "type": "Rustc",
            "exitCode": 1i32,
            "stderr": {"uri": format!("file://{}", stderr_file.display())},
            "label": "//\u{fc}n\u{ef}:bin",
            "configuration": {"id": "cfg1"},
        },
    })
    .to_string();
    let bazel = bin.join("bazel");
    dx_testing::executable_script(&bazel, FAKE_BAZEL);
    let output = Command::new(dx_testing::runfiles_root().join("cli/cli/dx"))
        .arg(verb)
        .args(flags)
        .arg("//...")
        .current_dir(&workspace)
        .env_clear()
        .env("PATH", bin.as_os_str())
        .env("HOME", &base)
        .env("TMPDIR", &tmp)
        .env(WARN_BELOW_ENV, "0")
        .env(
            "FAKE_BEP",
            printf_octal(&encode_bep(&bep).expect("bep fixture")),
        )
        .stdin(Stdio::null())
        .run_output()
        .expect("dx runs");
    let report = fs::read_to_string(workspace.join("failures.json")).ok();
    (
        output.status.code(),
        String::from_utf8(output.stdout).expect("stdout"),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        report,
    )
}

#[test]
fn the_launcher_reports_a_failed_rust_action_in_a_renamed_consumer() {
    for verb in ["build", "test"] {
        let (code, out, err) = run(verb);
        assert_eq!(code, Some(1i32), "{verb}\n{out}\n{err}");
        let events: Vec<serde_json::Value> = out
            .lines()
            .map(|line| serde_json::from_str(line).expect("NDJSON"))
            .collect();
        let failures: Vec<_> = events
            .iter()
            .filter(|event| event["event"] == "build_failure")
            .collect();
        assert_eq!(failures.len(), 1, "{verb}\n{out}\n{err}");
        assert_eq!(failures[0]["target"], "//\u{fc}n\u{ef}:bin");
        assert_eq!(failures[0]["stage"], "compilation");
        assert_eq!(failures[0]["diagnostics"]["items"][0]["code"], "E0425");
        let related = &failures[0]["diagnostics"]["items"][0]["related"];
        assert_eq!(related[0]["role"], "label");
        assert_eq!(related[0]["message"], "not found in this scope");
        assert_eq!(related[1]["role"], "help");
        assert_eq!(
            events.last().expect("events")["event"],
            "command_finished",
            "{out}"
        );
        assert!(
            !events.iter().any(|event| event["event"] == "test_outcome"),
            "{out}"
        );
    }
}

#[test]
fn the_launcher_writes_the_failures_report_in_a_renamed_consumer() {
    for verb in ["build", "test", "coverage"] {
        let (code, out, err, report) = run_with(verb, &["--report=failures=failures.json"]);
        assert_eq!(code, Some(1i32), "{verb}\n{out}\n{err}");
        assert!(
            out.contains("Wrote failures report to failures.json."),
            "{out}"
        );
        let report_2: serde_json::Value =
            serde_json::from_str(&report.expect("report file")).expect("JSON");
        assert_eq!(report_2["exit_code"], 1i32, "{verb}");
        assert_eq!(report_2["complete"], true);
        assert_eq!(report_2["failures"][0]["target"], "//\u{fc}n\u{ef}:bin");
        assert_eq!(report_2["failures"][0]["stage"], "compilation");
        assert_eq!(
            report_2["failures"][0]["diagnostics"]["items"][0]["code"],
            "E0425"
        );
        let related = &report_2["failures"][0]["diagnostics"]["items"][0]["related"];
        assert_eq!(related[0]["role"], "label");
        assert_eq!(related[0]["message"], "not found in this scope");
        assert_eq!(related[1]["role"], "help");
        assert_eq!(report_2["failures"][0]["stderr"]["status"], "structured");
    }
}

#[test]
fn the_launcher_reports_a_bazel_killed_by_its_own_signal() {
    let scratch = dx_test_scratch::scratch("dx-signalled-launcher-").unwrap();
    let base = scratch.path();
    let workspace = base.join("ws");
    let bin = base.join("bin");
    let tmp = base.join("tmp");
    for dir in [&workspace, &bin, &tmp, &workspace.join(".dx")] {
        fs::create_dir_all(dir).expect("dir");
    }
    fs::write(workspace.join("MODULE.bazel"), MODULE).expect("module");
    fs::write(workspace.join(".dx/pins"), "0.0.0\n").expect("pin");
    fs::write(workspace.join("BUILD.bazel"), "").expect("build file");
    dx_testing::empty_git_repo(&workspace);
    let bazel = bin.join("bazel");
    dx_testing::executable_script(&bazel, SIGNALLED_BAZEL);
    let output = Command::new(dx_testing::runfiles_root().join("cli/cli/dx"))
        .args(["build", "--output=json", "//..."])
        .current_dir(&workspace)
        .env_clear()
        .env("PATH", bin.as_os_str())
        .env("HOME", base)
        .env("TMPDIR", &tmp)
        .env(WARN_BELOW_ENV, "0")
        .stdin(Stdio::null())
        .run_output()
        .expect("dx runs");
    let out = String::from_utf8(output.stdout).expect("stdout");
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1i32), "{out}\n{err}");
    let events: Vec<serde_json::Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).expect("NDJSON"))
        .collect();
    let error = events
        .iter()
        .find(|event| event["event"] == "error")
        .unwrap_or_else(|| panic!("no error event\n{out}\n{err}"));
    assert_eq!(error["code"], "bazel_signalled", "{out}");
    let last = events.last().expect("events");
    assert_eq!(last["event"], "command_finished", "{out}");
    assert_eq!(last["exit_code"], 1i32, "{out}");
}
