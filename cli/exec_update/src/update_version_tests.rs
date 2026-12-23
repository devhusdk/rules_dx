use super::*;
use crate::test_env::{CannotStart, LAUNCH_ERRORS, TestEnv, generator_of};
use core::cell::Cell;
use core::cell::RefCell;
use dx_plan::args;
use dx_testing::cli;

fn tag_request() -> UpdateRequest {
    UpdateRequest::parse("github-actions:actions/checkout", "v5").expect("request")
}

#[test]
fn gha_tag_is_resolved_through_the_fetch() {
    let sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let seen = RefCell::new(Vec::new());
    let fetch = |url: &str| {
        seen.borrow_mut().push(url.to_owned());
        Ok(format!("{{\"sha\": \"{sha}\"}}"))
    };
    let resolved = resolve_gha_tag_request(&tag_request(), None, false, &fetch).expect("resolved");
    assert_eq!(
        *seen.borrow(),
        ["https://api.github.com/repos/actions/checkout/commits/v5"]
    );
    let text = "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v4\n";
    let widened = resolved.plan_edit(text).expect("edit");
    assert!(widened.ends_with(&format!("@{sha} # v5\n")), "{widened}");
}

#[test]
fn gha_tag_fetch_error_and_offline_resolve_nothing() {
    let failing = |_: &str| Err(DxError::failure("HTTP 404"));
    let (code, message) =
        resolve_gha_tag_request(&tag_request(), None, false, &failing).expect_err("error");
    assert_eq!(code, ErrorCode::UpdateWidenFailed);
    assert!(message.message().contains("HTTP 404"), "{message}");
    let calls = Cell::new(0i32);
    let counting = |_: &str| {
        calls.set(calls.get() + 1i32);
        Err(DxError::failure("unused"))
    };
    let (code_next, _) =
        resolve_gha_tag_request(&tag_request(), None, true, &counting).expect_err("error");
    assert_eq!(code_next, ErrorCode::OfflineRequired);
    assert_eq!(calls.get(), 0i32);
}

struct Generators {
    code: i32,
    runs: RefCell<Vec<Vec<String>>>,
}

impl dx_process::Runner for Generators {
    fn run(
        &self,
        argv: &[String],
        cwd: &Path,
        _env: &[(&str, &str)],
    ) -> std::io::Result<dx_process::ChildStatus> {
        self.runs.borrow_mut().push(generator_of(argv));
        if self.code == 0i32 && argv.iter().any(|arg| arg == pins::QUALITY_LOCK_TARGET) {
            fs::write(cwd.join(pins::QUALITY_LOCK), RUFF_LOCKED)?;
        }
        Ok(dx_process::ChildStatus::exited(self.code))
    }
}

const RUFF: &str = "pins:core/quality/artifacts/pins.json#ruff";
const RUFF_LOCKED: &str = r#"{"ruff": {
    "linux_x86_64": {"checksum_source": "sums file", "upstream_version": "2.0.0"},
    "macos_arm64": {"checksum_source": null, "upstream_version": "2.0.0"}
}}"#;
const RUFF_SOURCES: &str =
    "; digest sources: own download compared with nothing: macos_arm64; sums file: linux_x86_64";
const RUFF_UNLOCKED: &str = r#"{"ruff": {"linux_x86_64": {"upstream_version": "1.0.0"}}}"#;

fn update_current_pins(
    selector: &str,
    flags: &[&str],
    lock: &str,
    code: i32,
) -> (i32, Vec<Vec<String>>, String, String) {
    let env = TestEnv::new("pins-current");
    let write = |path: &str, text: &str| {
        let file = env.workspace.join(path);
        fs::create_dir_all(file.parent().expect("parent")).expect("dirs");
        fs::write(file, text).expect("write");
    };
    write(
        pins::QUALITY_FILE,
        r#"{"tools": {"ruff": {"version": "2.0.0"}}}"#,
    );
    write(pins::QUALITY_LOCK, lock);
    write(pins::DATA_FILE, "");
    write("php/pins.json", r#"{"cells": {}, "version": "2.0.0"}"#);
    let runner = Generators {
        code,
        runs: RefCell::default(),
    };
    let args = [&["update", selector, "2.0.0"], flags].concat();
    let invocation = args::parse(&cli::strings(&args)).expect("parse");
    let mut out = Vec::new();
    let mut err = Vec::new();
    let exit = execute_update_version(&invocation, env.env(&runner, &mut out, &mut err));
    let printed = [out, err].map(|bytes| String::from_utf8(bytes).expect("utf8"));
    let locked = fs::read_to_string(env.workspace.join(pins::QUALITY_LOCK)).expect("lock");
    (exit, runner.runs.into_inner(), printed.concat(), locked)
}

#[test]
fn current_pins_are_finished_or_reported_when_an_earlier_run_stopped() {
    let failed = dx_process::operational_code();
    let lock_run = cli::strings(&[pins::QUALITY_LOCK_TARGET, "--", "--tool", "ruff"]);
    let data_run = cli::strings(&[pins::DATA_TARGET]);
    let generated_run = cli::strings(&[pins::GENERATED_TARGET]);
    let both = vec![lock_run.clone(), data_run.clone(), generated_run.clone()];
    let apply: &[&str] = &["--apply"];
    let frozen: &[&str] = &["--apply", "--frozen"];
    for (selector, flags, lock, code, exit, runs, said, locked) in [
        (
            RUFF,
            apply,
            RUFF_UNLOCKED,
            0i32,
            0i32,
            both.clone(),
            RUFF_SOURCES,
            RUFF_LOCKED,
        ),
        (
            RUFF,
            apply,
            RUFF_LOCKED,
            0i32,
            0i32,
            both,
            RUFF_SOURCES,
            RUFF_LOCKED,
        ),
        (
            RUFF,
            apply,
            RUFF_UNLOCKED,
            3i32,
            failed,
            vec![lock_run],
            "exited 3",
            RUFF_UNLOCKED,
        ),
        (
            RUFF,
            &[],
            RUFF_UNLOCKED,
            0i32,
            failed,
            vec![],
            "update drift",
            RUFF_UNLOCKED,
        ),
        (
            RUFF,
            &[],
            RUFF_LOCKED,
            0i32,
            0i32,
            vec![],
            "no-change",
            RUFF_LOCKED,
        ),
        (
            RUFF,
            frozen,
            RUFF_UNLOCKED,
            0i32,
            failed,
            vec![],
            "while frozen",
            RUFF_UNLOCKED,
        ),
        (
            RUFF,
            frozen,
            RUFF_LOCKED,
            0i32,
            0i32,
            vec![],
            "no-change",
            RUFF_LOCKED,
        ),
        (
            "pins:php/pins.json",
            apply,
            RUFF_LOCKED,
            0i32,
            0i32,
            vec![data_run, generated_run],
            "regenerated",
            RUFF_LOCKED,
        ),
    ] {
        let case = format!("{selector} {flags:?} {lock} exits {code}");
        let (got, ran, printed, now) = update_current_pins(selector, flags, lock, code);
        assert_eq!(got, exit, "{case}: {printed}");
        assert_eq!(ran, runs, "{case}");
        assert!(printed.contains(said), "{case}: {printed}");
        assert_eq!(now, locked, "{case}");
    }
}

#[test]
fn a_moved_quality_tool_says_where_its_digests_come_from() {
    for output in ["--output=text", "--output=json"] {
        let env = TestEnv::new("pins-moved");
        let tool = r#"{"tools": {"ruff": {"version": "1.0.0"}}}"#;
        dx_test_scratch::write_file(&env.workspace, pins::QUALITY_FILE, tool);
        dx_test_scratch::write_file(&env.workspace, pins::QUALITY_LOCK, RUFF_UNLOCKED);
        let runner = Generators {
            code: 0,
            runs: RefCell::default(),
        };
        let words = ["update", RUFF, "2.0.0", "--apply", output];
        let invocation = args::parse(&cli::strings(&words)).expect("parse");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let exit = execute_update_version(&invocation, env.env(&runner, &mut out, &mut err));
        let said = String::from_utf8(out).expect("utf8");
        assert_eq!(exit, 0i32, "{said}{}", String::from_utf8_lossy(&err));
        assert!(said.contains(RUFF_SOURCES), "{output}: {said}");
    }
}

#[test]
fn a_generator_for_current_pins_that_cannot_start_exits_by_cause() {
    for (kind, expected) in LAUNCH_ERRORS {
        let env = TestEnv::new("pins-current-cannot-start");
        dx_test_scratch::write_file(&env.workspace, pins::DATA_FILE, "");
        let current = r#"{"cells": {}, "version": "2.0.0"}"#;
        dx_test_scratch::write_file(&env.workspace, "php/pins.json", current);
        let words = ["update", "pins:php/pins.json", "2.0.0", "--apply"];
        let invocation = args::parse(&cli::strings(&words)).expect("parse");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let runner = CannotStart(kind);
        let exit = execute_update_version(&invocation, env.env(&runner, &mut out, &mut err));
        assert_eq!(
            exit,
            expected,
            "{kind:?}: {}",
            String::from_utf8_lossy(&err)
        );
    }
}
