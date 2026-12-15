use super::test_support::{Harness, encode_bep, install_fake_bazel};
use dx_path::state;
use dx_path::state::RULE_GRAPH;
use dx_plan::args::help::help_command_in;
use dx_plan::args::{Command as DxCommand, json_output_intent, parse_with};
use dx_plan::disk::WARN_BELOW_ENV;
use dx_testing::CommandExt as _;
use quality_result::proto::FileSnapshot;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Stdio};

#[cfg(unix)]
mod unix;

const MODULE: &str = "module(name = \"acme_renamed\", version = \"1.2.3\")\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\nbazel_dep(name = \"rules_dx_rust\", version = \"0.0.0\")\n";
const JSON_MODES: [JsonMode; 4] = [
    (&["--output=json"], &[]),
    (&["--output=json", "-q"], &[]),
    (&[], &[("DX_OUTPUT", "json")]),
    (&["-q"], &[("DX_OUTPUT", "json")]),
];

type JsonMode = (
    &'static [&'static str],
    &'static [(&'static str, &'static str)],
);

struct Consumer {
    _scratch: dx_test_scratch::TempDir,
    base: PathBuf,
}

struct Outcome {
    bazel: Vec<String>,
    err: String,
    out: String,
    status: ExitStatus,
}

impl Outcome {
    fn built(&self) -> bool {
        self.bazel
            .iter()
            .any(|line| line.contains(" build ") || line.contains(" test "))
    }

    fn context(&self) -> String {
        format!(
            "status {:?}\nstdout:\n{}\nstderr:\n{}\nbazel:\n{}",
            self.status,
            self.out,
            self.err,
            self.bazel.join("\n")
        )
    }

    fn events(&self) -> Vec<serde_json::Value> {
        self.out
            .lines()
            .map(|line| serde_json::from_str(line).expect("stdout is NDJSON only"))
            .collect()
    }

    fn kinds(&self) -> Vec<String> {
        self.events()
            .iter()
            .map(|event| event["event"].as_str().expect("event").to_owned())
            .collect()
    }
}

impl Consumer {
    fn bazel_calls(&self) -> Vec<String> {
        fs::read_to_string(self.log())
            .unwrap_or_default()
            .lines()
            .map(|line| format!(" {line} "))
            .collect()
    }

    fn command(&self, args: &[&str], env: &[(&str, &str)], bazel: bool) -> Command {
        let bin = self.base.join(if bazel { "bin" } else { "nobin" });
        dx_atomic_fs::discard_file(self.log());
        dx_atomic_fs::discard_file(self.base.join("bazel.log.gate"));
        dx_atomic_fs::discard_file(self.base.join("bazel.log.started"));
        let mut command = Command::new(dx_testing::dx_binary());
        let _unused = command
            .args(args)
            .current_dir(self.workspace())
            .env_clear()
            .env("BAZEL_TEST", "1")
            .env("PATH", dx_testing::path_value([&bin]))
            .env("FAKE_PROBE", dx_testing::process_probe())
            .envs(dx_testing::hermetic_vars(&self.base))
            .env("TMPDIR", self.base.join("tmp"))
            .env(WARN_BELOW_ENV, "0")
            .env("BAZEL_SH", "bash")
            .env("FAKE_LOG", self.log())
            .env("FAKE_BEPS", &self.base)
            .stdin(Stdio::null());
        for &(key, value) in env {
            let _unused_2 = command.env(key, value);
        }
        command
    }

    fn log(&self) -> PathBuf {
        self.base.join("bazel.log")
    }

    fn new() -> Self {
        let scratch = dx_test_scratch::tempdir("dx-error-boundary-");
        let base = scratch.path().to_path_buf();
        let workspace = base.join("ws");
        for dir in [
            workspace.join(".dx"),
            workspace.join("src"),
            base.join("bin"),
            base.join("nobin"),
            base.join("tmp"),
        ] {
            fs::create_dir_all(dir).expect("dir");
        }
        fs::write(workspace.join("MODULE.bazel"), MODULE).expect("module");
        fs::write(workspace.join(".dx/pins"), "0.0.0\n").expect("pin");
        fs::write(workspace.join("BUILD.bazel"), "").expect("build file");
        fs::write(workspace.join("src/main.rs"), "fn main() {}\n").expect("source");
        dx_testing::empty_git_repo(&workspace);
        install_fake_bazel(&base.join("bin"));
        let mut cut = encode(&[
            r#"{"id":{"started":{}},"started":{}}"#,
            r#"{"id":{"testResult":{}}}"#,
        ]);
        let _cut = cut.pop();
        fs::write(base.join("cutbep.bep"), cut).expect("cut bep");
        fs::write(base.join("badbep.bep"), dx_bep_testing::UNDECODABLE_FRAME).expect("bad bep");
        Self {
            _scratch: scratch,
            base,
        }
    }

    fn run(&self, args: &[&str], env: &[(&str, &str)], bazel: bool) -> Outcome {
        let output = self
            .command(args, env, bazel)
            .run_output()
            .expect("dx runs");
        Outcome {
            bazel: self.bazel_calls(),
            err: String::from_utf8_lossy(&output.stderr).into_owned(),
            out: String::from_utf8(output.stdout).expect("stdout"),
            status: output.status,
        }
    }

    fn stage_findings(&self) -> String {
        let source = b"x = 1\n";
        fs::write(self.workspace().join("src/a.py"), source).expect("source");
        let snapshot = vec![FileSnapshot {
            path: "src/a.py".to_owned(),
            digest: dx_digest::blake3(source).to_vec(),
        }];
        let result = Harness::result_full(
            vec![Harness::diagnostic("unused", false)],
            vec![],
            vec![],
            snapshot,
        );
        let path = self.base.join("findings.pb");
        fs::write(&path, result).expect("result");
        let named = serde_json::json!({
            "id": {"namedSet": {"id": "0"}},
            "namedSetOfFiles": {"files": [{"uri": format!("file://{}", path.display())}]},
        })
        .to_string();
        let bep = encode(&[
            &named,
            r#"{"id":{"targetCompleted":{"label":"//test:corpus"}},"completed":{"success":true,"outputGroup":[{"name":"dx_results","fileSets":[{"id":"0"}]}]}}"#,
            r#"{"id":{"buildMetrics":{}},"lastMessage":true}"#,
        ]);
        fs::write(self.base.join("findings.bep"), bep).expect("findings bep");
        let witness = serde_json::json!({
            "mode": "check",
            "result": "clean",
            "scopes": [{"value": "//...", "results_complete": true}],
            "files": [],
            "ignored_imports": [],
        });
        witness.to_string()
    }

    fn workspace(&self) -> PathBuf {
        self.base.join("ws")
    }
}

fn encode(lines: &[&str]) -> Vec<u8> {
    encode_bep(&lines.join("\n")).expect("bep fixture")
}

fn with_mode<'input>(args: &[&'input str], flags: &[&'input str]) -> Vec<&'input str> {
    let mut words = args.to_vec();
    words.extend_from_slice(flags);
    words
}

fn assert_terminal_failure(outcome: &Outcome, code: &str, cause: &str, exit: i32) {
    let context = outcome.context();
    assert_eq!(outcome.status.code(), Some(exit), "{context}");
    let events = outcome.events();
    let kinds = outcome.kinds();
    assert!(kinds.len() >= 2, "{context}");
    assert_eq!(
        kinds[kinds.len().saturating_sub(2)..],
        ["error", "command_finished"],
        "{context}"
    );
    assert_eq!(
        kinds.iter().filter(|kind| *kind == "error").count(),
        1,
        "{context}"
    );
    let error = &events[events.len().saturating_sub(2)];
    assert_eq!(error["code"], code, "{context}");
    assert_eq!(error["cause"], cause, "{context}");
    let finished = &events[events.len().saturating_sub(1)];
    assert_eq!(finished["exit_code"], exit, "{context}");
    assert_eq!(finished["results_complete"], false, "{context}");
    assert!(
        outcome.err.contains(
            error["message"]
                .as_str()
                .expect("message")
                .lines()
                .next()
                .expect("line")
        ),
        "{context}"
    );
}

#[test]
fn input_and_default_failures_end_in_one_error_before_any_bazel_call() {
    let cwd = ["build", "--cwd", "src"];
    assert!(
        parse_with(&cwd, &|_: &str| None).is_err(),
        "dx {cwd:?} must be rejected by the parser"
    );
    let consumer = Consumer::new();
    for (flags, env) in JSON_MODES {
        let dry_run = with_mode(&["build", "--dry-run"], flags);
        let env_get = |name: &str| {
            env.iter()
                .find(|&&(key, _)| key == name)
                .map(|&(_, value)| value.to_owned())
        };
        assert!(
            parse_with(&dry_run, &env_get).is_err(),
            "dx {dry_run:?} must be rejected by the parser"
        );
        assert!(
            json_output_intent(&dry_run, &env_get, false),
            "dx {dry_run:?} must report its failure as JSON"
        );
        for (args, code) in [
            (vec!["build", "no/such/path"], "invalid_scope"),
            (vec!["run", "no/such/path"], "invalid_scope"),
        ] {
            let outcome = consumer.run(&with_mode(&args, flags), env, true);
            assert_terminal_failure(&outcome, code, "input", 2);
            assert!(outcome.bazel.is_empty(), "{}", outcome.context());
            assert_eq!(
                outcome.kinds(),
                ["error", "command_finished"],
                "{}",
                outcome.context()
            );
        }
    }
    let outcome = consumer.run(&["build", "--dry-run", "--output=json"], &[], true);
    assert_terminal_failure(&outcome, "invalid_arguments", "input", 2);
    assert!(outcome.bazel.is_empty(), "{}", outcome.context());
    assert_eq!(
        outcome.kinds(),
        ["error", "command_finished"],
        "{}",
        outcome.context()
    );
}

#[test]
fn the_low_disk_notice_follows_the_injected_floor_not_the_host_disk() {
    let consumer = Consumer::new();
    let build = ["build", "//src:bin", "--output=json"];
    let quiet = consumer.run(&build, &[], true);
    assert_eq!(
        quiet.kinds(),
        ["command_started", "command_finished"],
        "{}",
        quiet.context()
    );
    let floor = u64::MAX.to_string();
    let low = consumer.run(&build, &[(WARN_BELOW_ENV, &floor)], true);
    assert_eq!(
        low.kinds(),
        ["command_started", "notice", "command_finished"],
        "{}",
        low.context()
    );
    assert_eq!(low.events()[1]["code"], "disk_low", "{}", low.context());
}

#[test]
fn text_only_commands_ignore_a_json_output_default() {
    let env_get = |name: &str| (name == "DX_OUTPUT").then(|| "json".to_owned());
    for (args, command) in [
        (&["completion"][..], DxCommand::Completion),
        (&["deploy", "--bogus"][..], DxCommand::Deploy),
    ] {
        let error = parse_with(args, &env_get).expect_err("the parser rejects the arguments");
        assert!(
            !json_output_intent(args, &env_get, false),
            "dx {args:?} must keep its failure in text"
        );
        assert_eq!(help_command_in(args), Some(command), "dx {args:?}");
        let rendered = format!("dx: {error}\n{}", command.usage());
        assert!(
            rendered.contains(&format!("Usage: dx {} ", command.name())),
            "{rendered}"
        );
    }
}

#[test]
fn agent_sessions_keep_text_only_failures_in_text() {
    let consumer = Consumer::new();
    let agent = [("CLAUDECODE", "1")];
    let outcome = consumer.run(&["deploy", "--bogus"], &agent, false);
    assert_eq!(outcome.status.code(), Some(2i32), "{}", outcome.context());
    assert!(outcome.out.is_empty(), "{}", outcome.context());
    assert!(outcome.err.starts_with("dx: "), "{}", outcome.context());
    assert!(
        outcome.err.contains("Usage: dx deploy "),
        "{}",
        outcome.context()
    );
}

#[test]
fn owned_and_unowned_file_scopes_resolve_before_building() {
    let consumer = Consumer::new();
    let cached = state::local_dir(&consumer.workspace()).join(RULE_GRAPH);
    for (flags, env) in JSON_MODES {
        dx_atomic_fs::discard_dir(&cached);
        let unowned = consumer.run(&with_mode(&["build", "src/main.rs"], flags), env, true);
        assert_terminal_failure(&unowned, "no_owner", "input", 2);
        assert_eq!(
            unowned.kinds(),
            ["error", "command_finished"],
            "{}",
            unowned.context()
        );
        assert!(!unowned.built(), "{}", unowned.context());
        let mut owner_env = env.to_vec();
        owner_env.push(("FAKE_QUERY", "owner"));
        dx_atomic_fs::discard_dir(&cached);
        let owned = consumer.run(
            &with_mode(&["build", "src/main.rs"], flags),
            &owner_env,
            true,
        );
        assert_eq!(owned.status.code(), Some(0i32), "{}", owned.context());
        assert_eq!(
            owned.kinds(),
            ["command_started", "command_finished"],
            "{}",
            owned.context()
        );
        assert!(
            owned
                .bazel
                .last()
                .is_some_and(|line| line.contains(" build ") && line.ends_with(" //src:bin ")),
            "{}",
            owned.context()
        );
    }
}

#[test]
fn a_failed_query_keeps_its_status_and_excerpt_and_never_builds() {
    let consumer = Consumer::new();
    for (flags, env) in JSON_MODES {
        let mut fail_env = env.to_vec();
        fail_env.push(("FAKE_QUERY", "fail"));
        let outcome = consumer.run(
            &with_mode(&["build", "src/main.rs"], flags),
            &fail_env,
            true,
        );
        assert_terminal_failure(&outcome, "query_failed", "query", 2);
        assert_eq!(
            outcome.kinds(),
            ["error", "command_finished"],
            "{}",
            outcome.context()
        );
        let error = &outcome.events()[0];
        assert_eq!(error["status"], 7i32, "{}", outcome.context());
        assert_eq!(error["phase"], "resolve", "{}", outcome.context());
        assert_eq!(error["truncated"], false, "{}", outcome.context());
        let excerpt = error["excerpt"].as_str().expect("excerpt");
        assert!(excerpt.starts_with("Loading: 1 package\n"), "{excerpt}");
        assert!(
            excerpt.ends_with("ERROR: no such target //src:gone"),
            "{excerpt}"
        );
        assert!(
            outcome.err.contains("  ERROR: no such target //src:gone\n"),
            "{}",
            outcome.context()
        );
        assert_eq!(
            outcome
                .bazel
                .iter()
                .filter(|line| line.contains(" query "))
                .count(),
            1,
            "{}",
            outcome.context()
        );
        assert!(!outcome.built(), "{}", outcome.context());
    }
}

#[test]
fn a_query_that_cannot_launch_is_not_an_empty_selection() {
    let consumer = Consumer::new();
    for (flags, env) in JSON_MODES {
        let outcome = consumer.run(&with_mode(&["build", "src/main.rs"], flags), env, false);
        assert_terminal_failure(&outcome, "query_launch_failed", "query_launch", 1);
        assert_eq!(
            outcome.kinds(),
            ["error", "command_finished"],
            "{}",
            outcome.context()
        );
        assert!(
            outcome.events()[0].get("status").is_none(),
            "{}",
            outcome.context()
        );
    }
}

#[test]
fn an_unavailable_bazel_is_a_tool_failure_after_the_start() {
    let consumer = Consumer::new();
    for (flags, env) in JSON_MODES {
        let outcome = consumer.run(&with_mode(&["build", "//..."], flags), env, false);
        assert_terminal_failure(&outcome, "launch_failed", "tool_unavailable", 1);
        assert_eq!(
            outcome.kinds(),
            ["command_started", "error", "command_finished"],
            "{}",
            outcome.context()
        );
    }
}

#[test]
fn malformed_build_events_are_a_collection_failure() {
    let consumer = Consumer::new();
    for (flags, env) in JSON_MODES {
        let mut bad_env = env.to_vec();
        bad_env.push(("FAKE_BUILD", "badbep"));
        let outcome = consumer.run(&with_mode(&["test", "//..."], flags), &bad_env, true);
        assert_terminal_failure(&outcome, "invalid_bep", "collection", 1);
        assert_eq!(
            outcome.kinds()[0],
            "command_started",
            "{}",
            outcome.context()
        );
    }
}

fn assert_bazel_exit_kept(outcome: &Outcome, results: &Path, code: i32, absent: &str) {
    let context = outcome.context();
    assert_eq!(outcome.status.code(), Some(code), "{context}");
    let events = outcome.events();
    let has = |kind: &str, field: &str, value: &str| {
        events
            .iter()
            .any(|event| event["event"] == kind && event[field] == value)
    };
    assert!(
        has("notice", "code", "build_events_incomplete"),
        "{context}"
    );
    assert!(has("error", "code", "incomplete_results"), "{context}");
    let failure = if code == 37i32 {
        "server_crashed"
    } else {
        "bazel_failed"
    };
    assert!(has("error", "code", failure), "{context}");
    assert!(!has("error", "code", absent), "{context}");
    let report = events
        .iter()
        .find(|event| event["event"] == "report" && event["format"] == "results")
        .unwrap_or_else(|| panic!("results report event\n{context}"));
    assert_eq!(report["results_complete"], false, "{context}");
    let finished = events.last().expect("events");
    assert_eq!(finished["event"], "command_finished", "{context}");
    assert_eq!(finished["exit_code"], code, "{context}");
    let document: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(results).expect("results")).expect("json");
    assert_eq!(document["exit_code"], code, "{context}");
    assert_eq!(document["complete"], false, "{context}");
}

#[test]
fn a_missing_event_file_keeps_bazels_usage_exit() {
    let consumer = Consumer::new();
    let results = consumer.workspace().join(".dx/local/results.json");
    fs::create_dir_all(results.parent().expect("parent")).expect("dx dir");
    for (flags, env) in JSON_MODES {
        fs::write(&results, "stale").expect("stale results");
        let mut run_env = env.to_vec();
        run_env.extend([("FAKE_BUILD", "nobep"), ("FAKE_EXIT", "2")]);
        let outcome = consumer.run(&with_mode(&["test", "//..."], flags), &run_env, true);
        assert_bazel_exit_kept(&outcome, &results, 2, "unreadable_bep");
    }
}

#[test]
fn a_cut_off_event_file_keeps_bazels_crash_exit() {
    let consumer = Consumer::new();
    let results = consumer.workspace().join(".dx/local/results.json");
    fs::create_dir_all(results.parent().expect("parent")).expect("dx dir");
    for (flags, env) in JSON_MODES {
        fs::write(&results, "stale").expect("stale results");
        let mut run_env = env.to_vec();
        run_env.extend([("FAKE_BUILD", "cutbep"), ("FAKE_EXIT", "37")]);
        let outcome = consumer.run(&with_mode(&["test", "//..."], flags), &run_env, true);
        assert_bazel_exit_kept(&outcome, &results, 37, "invalid_bep");
    }
}

#[test]
fn a_report_that_cannot_be_written_fails_after_the_build() {
    let consumer = Consumer::new();
    for (flags, env) in JSON_MODES {
        let outcome = consumer.run(
            &with_mode(
                &["build", "//...", "--report=failures=missing/f.json"],
                flags,
            ),
            env,
            true,
        );
        let context = outcome.context();
        assert_eq!(outcome.status.code(), Some(1i32), "{context}");
        assert_eq!(
            outcome.kinds(),
            ["command_started", "error", "command_finished"],
            "{context}"
        );
        let events = outcome.events();
        assert_eq!(events[1]["code"], "report_failed", "{context}");
        assert_eq!(events[1]["cause"], "report", "{context}");
        assert_eq!(events[2]["exit_code"], 1i32, "{context}");
        assert!(outcome.err.contains("dx: report_failed: "), "{context}");
        assert!(outcome.built(), "{context}");
    }
}

#[test]
fn text_mode_failures_keep_stdout_empty() {
    let consumer = Consumer::new();
    let outcome = consumer.run(&["build", "src/main.rs"], &[("FAKE_QUERY", "fail")], true);
    assert_eq!(outcome.status.code(), Some(2i32), "{}", outcome.context());
    assert!(outcome.out.is_empty(), "{}", outcome.context());
    assert!(
        outcome.err.starts_with("dx: query_failed: "),
        "{}",
        outcome.context()
    );
    assert!(
        outcome.err.contains("Bazel exited 7"),
        "{}",
        outcome.context()
    );
}

#[test]
fn check_keeps_every_phase_finding_when_the_report_cannot_be_written() {
    let consumer = Consumer::new();
    let workspace = consumer.workspace();
    let plan = dx_adopt::plan_user_patches(&workspace).expect("plan");
    drop(dx_adopt::user_patches::apply(&workspace, &plan).expect("patches"));
    let witness = consumer.stage_findings();
    fs::create_dir_all(consumer.workspace().join("rep.sarif")).expect("destination dir");
    let outcome = consumer.run(
        &[
            "check",
            "//test:corpus",
            "--output=json",
            "--report",
            "sarif=rep.sarif",
        ],
        &[
            ("FAKE_BUILD", "findings"),
            ("FAKE_WITNESS", witness.as_str()),
        ],
        true,
    );
    let context = outcome.context();
    assert_eq!(outcome.status.code(), Some(1i32), "{context}");
    let events = outcome.events();
    let finished: Vec<(String, i64)> = events
        .iter()
        .filter(|event| event["event"] == "phase_finished")
        .map(|event| {
            (
                event["phase"].as_str().expect("phase").to_owned(),
                event["exit_code"].as_i64().expect("exit"),
            )
        })
        .collect();
    assert_eq!(
        finished,
        [
            ("generate".to_owned(), 0),
            ("format".to_owned(), 1),
            ("lint".to_owned(), 1),
            ("typecheck".to_owned(), 1)
        ],
        "{context}"
    );
    let findings: Vec<&str> = events
        .iter()
        .filter(|event| event["event"] == "diagnostic")
        .map(|event| event["correlation"].as_str().expect("correlation"))
        .collect();
    assert_eq!(
        findings,
        ["check/format", "check/lint", "check/typecheck"],
        "{context}"
    );
    let errors: Vec<&str> = events
        .iter()
        .filter(|event| event["event"] == "error")
        .map(|event| event["code"].as_str().expect("code"))
        .collect();
    assert_eq!(errors, ["report_failed"], "{context}");
    let last = events.last().expect("events");
    assert_eq!(last["event"], "command_finished", "{context}");
    assert_eq!(last["exit_code"], 1i32, "{context}");
    assert_eq!(last["results_complete"], true, "{context}");
    assert!(outcome.err.contains("dx: report_failed: "), "{context}");
}
