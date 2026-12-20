use serde_json::Value;
use std::env;
use std::fs;

type Failure = Box<dyn std::error::Error>;

struct StatusRun {
    events: Vec<Value>,
    exit: i32,
    stderr: String,
}

impl StatusRun {
    fn check(&self, name: &str) -> Option<&Value> {
        self.events
            .iter()
            .find(|event| event["event"] == "status" && event["name"] == name)
    }

    fn error_code(&self) -> Option<&str> {
        self.events
            .iter()
            .find(|event| event["event"] == "error")
            .and_then(|event| event["code"].as_str())
    }

    fn tools_record(&self) -> Option<&Value> {
        self.events
            .iter()
            .find(|event| event["event"] == "capability" && event["name"] == "workspace:tools")
    }
}

fn read(key: &str) -> Result<String, Failure> {
    let rel =
        env::var(key).map_err(|error| format!("{key} must name a captured output: {error}"))?;
    let path = dx_testing::resolve_runfiles(&rel);
    let text =
        fs::read_to_string(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
    Ok(text)
}

#[test]
fn the_public_label_answers_help_from_the_consumer_repository() {
    let help = read("DX_PUBLIC_HELP").unwrap();
    assert!(
        help.starts_with("dx - Run Bazel workflows"),
        "the public launcher must print its own help: {help}"
    );
}

#[test]
fn root_module_public_label_is_the_source_binary() {
    assert_eq!(
        read("DX_PUBLIC_HELP").unwrap(),
        read("DX_CRATE_HELP").unwrap(),
        "in the root module, @rules_dx//dx/launch:dx must stay the source binary @rules_dx//cli/cli:dx"
    );
}

#[test]
fn the_public_label_runs_real_commands_over_a_consumer_workspace() {
    let pins = read("DX_PREBUILT_PINS").unwrap();
    let release = pins
        .lines()
        .find_map(|line| line.strip_prefix("DX_VERSION = \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .expect("pins.bzl must define DX_VERSION");
    let version = read("DX_PUBLIC_VERSION").unwrap();
    assert!(
        version.contains(&format!("dx {release}")),
        "version: {version}"
    );
    let status = read("DX_PUBLIC_STATUS").unwrap();
    assert!(status.contains("pin: ok"), "status: {status}");
    let completion = read("DX_PUBLIC_COMPLETION").unwrap();
    assert!(
        completion.contains("_clap_complete_dx"),
        "completion: {completion}"
    );
}

fn status_run(key: &str) -> Result<StatusRun, Failure> {
    let text = read(key)?;
    let mut run = StatusRun {
        exit: -1,
        events: Vec::new(),
        stderr: String::new(),
    };
    for line in text.lines() {
        if let Some(code) = line.strip_prefix("exit=") {
            run.exit = code.parse()?;
        } else if line.starts_with('{') && run.exit < 0i32 {
            run.events.push(serde_json::from_str(line)?);
        } else {
            run.stderr.push_str(line);
            run.stderr.push('\n');
        }
    }
    Ok(run)
}

#[test]
fn consumer_status_reports_a_healthy_selected_tool() {
    let run = status_run("DX_STATUS_HEALTHY").unwrap();
    assert_eq!(run.exit, 0i32, "{}", run.stderr);
    assert_eq!(run.check("module").unwrap()["severity"], "info");
    assert_eq!(run.check("pin").unwrap()["severity"], "info");
    let tools = run.check("tools").unwrap();
    assert_eq!(tools["severity"], "info", "{tools}");
    let detail = tools["detail"].as_str().expect("detail");
    assert!(detail.starts_with("available:"), "{tools}");
    assert!(detail.contains("aaaaaaaaaaaa"), "{tools}");
    assert_eq!(run.tools_record().unwrap()["availability"], "available");
    assert_eq!(run.tools_record().unwrap()["source"], "workspace-record");
    assert_eq!(run.error_code(), None);
}

#[test]
fn consumer_status_keeps_unobserved_evidence_unknown() {
    let run = status_run("DX_STATUS_UNSELECTED").unwrap();
    assert_eq!(run.exit, 0i32, "{}", run.stderr);
    let tools = run.check("tools").unwrap();
    assert_eq!(tools["severity"], "warning");
    assert!(
        tools["detail"]
            .as_str()
            .expect("detail")
            .starts_with("unknown:"),
        "{tools}"
    );
    assert_eq!(tools["hint"], "dx sync");
    assert_eq!(run.tools_record().unwrap()["availability"], "unknown");
}

#[test]
fn consumer_status_findings_use_their_own_error_code() {
    let bare = status_run("DX_STATUS_BARE").unwrap();
    assert_eq!(bare.exit, 1i32);
    assert_eq!(bare.error_code(), Some("status_check_failed"));
    assert_eq!(bare.check("module").unwrap()["severity"], "error");
    assert_eq!(bare.check("module").unwrap()["hint"], "dx init");
    assert_eq!(bare.check("pin").unwrap()["severity"], "warning");
    let skew = status_run("DX_STATUS_SKEW").unwrap();
    assert_eq!(skew.exit, 1i32);
    assert_eq!(skew.error_code(), Some("status_check_failed"));
    let module = skew.check("module").unwrap();
    assert!(
        module["detail"].as_str().expect("detail").contains("9.9.9"),
        "{module}"
    );
}

#[test]
fn consumer_status_detects_missing_and_corrupt_tools() {
    let missing = if cfg!(windows) {
        "tool is missing"
    } else {
        "tool points at a missing Bazel artifact"
    };
    for (key, problem) in [
        ("DX_STATUS_MISSING_TOOL", missing),
        ("DX_STATUS_CORRUPT_TOOL", "tool is not a managed link"),
    ] {
        let run = status_run(key).unwrap();
        assert_eq!(run.exit, 1i32, "{key}");
        assert_eq!(run.error_code(), Some("status_check_failed"), "{key}");
        assert!(
            run.stderr.contains("failed checks: tools"),
            "{key}: {}",
            run.stderr
        );
        let tools = run.check("tools").unwrap();
        assert_eq!(tools["severity"], "error", "{key}");
        let detail = tools["detail"].as_str().expect("detail");
        assert!(detail.starts_with("unavailable:"), "{key}: {tools}");
        assert!(detail.contains(problem), "{key}: {tools}");
        assert_eq!(tools["hint"], "dx sync", "{key}");
        assert_eq!(
            run.tools_record().unwrap()["availability"],
            "unavailable",
            "{key}"
        );
    }
}

fn events(output: &str) -> Vec<Value> {
    output
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("--output=json prints JSON lines"))
        .collect()
}

fn error_event(output: &str) -> Option<Value> {
    events(output)
        .into_iter()
        .find(|event| event["event"] == "error")
}

fn finished(output: &str) -> Option<(Value, Value)> {
    events(output)
        .into_iter()
        .find(|event| event["event"] == "command_finished")
        .map(|event| {
            (
                event["exit_code"].clone(),
                event["results_complete"].clone(),
            )
        })
}

#[test]
fn consumer_dependency_sets_audit_and_reject_edit() {
    for (key, set) in [
        ("DX_SETS_SECURITY", "pypi-frontend"),
        ("DX_SETS_SECURITY_NPM", "web"),
        ("DX_SETS_SECURITY_RUBY", "gems"),
        ("DX_SETS_SECURITY_CARGO", "crates"),
        ("DX_SETS_SECURITY_CPAN", "cpan_deps"),
        ("DX_SETS_SECURITY_SWIFTPM", "swiftpm"),
        ("DX_SETS_SECURITY_COMPOSER", "vendor"),
    ] {
        let error = error_event(&read(key).unwrap()).unwrap();
        assert_eq!(error["code"], "offline_required", "{key}: {error}");
        assert!(
            error["message"]
                .as_str()
                .is_some_and(|message| message.starts_with(&format!(
                    "audit security: failed to assess {set}: offline_required:"
                ))),
            "{key}: {error}"
        );
    }
    let license = read("DX_SETS_LICENSE").unwrap();
    let notices: Vec<Value> = events(&license)
        .into_iter()
        .filter(|event| event["event"] == "notice")
        .map(|event| event["code"].clone())
        .collect();
    assert_eq!(
        notices,
        ["audit_license_clean"],
        "license passes with no packages: {license}"
    );
    assert_eq!(
        finished(&license),
        Some((0.into(), true.into())),
        "{license}"
    );
    for (key, code, message, exit) in [
        (
            "DX_SETS_EDIT",
            "invalid_arguments",
            "update needs one package, not a whole set: \"pypi-frontend\" selects the set; use `pypi-frontend:<package> <version>`",
            2i32,
        ),
        (
            "DX_SETS_UPDATE_RUBY",
            "offline_required",
            "failed to check gems: offline_required: cannot update gems without network (re-run without --offline once connected)",
            1i32,
        ),
        (
            "DX_SETS_EDIT_PINNED",
            "update_widen_failed",
            "update pending: gems:rack 1.0 is not declared in apps/rb/Gemfile (run `dx update gems:rack 1.0 --apply`)",
            1i32,
        ),
        (
            "DX_SETS_EDIT_CARGO",
            "update_widen_failed",
            "update pending: crates:serde 2.0.0 is not declared in apps/rs/Cargo.toml (run `dx update crates:serde 2.0.0 --apply`)",
            1i32,
        ),
        (
            "DX_SETS_EDIT_CARGO_HUB",
            "update_set_unsupported",
            "cannot check crates: dependency set \"crates\" cannot resolve cargo hub \"crates\": MODULE.bazel must list \"crates\" in use_repo of the crate extension",
            1i32,
        ),
        (
            "DX_SETS_EDIT_COMPOSER",
            "update_widen_failed",
            "failed to add vendor:acme/other: unsupported manifest shape in apps/php/composer.json: expected exact semver (nothing added)",
            1i32,
        ),
        (
            "DX_SETS_EDIT_OPAM",
            "update_widen_failed",
            "failed to add ocaml_app:lwt: unsupported manifest shape in apps/ml/ocaml_app.opam: expected exact semver (nothing added)",
            1i32,
        ),
        (
            "DX_SETS_BAD_KIND",
            "invalid_arguments",
            "cannot read dependency sets from MODULE.bazel: npm.npm_translate_lock at line 3 needs literal arguments",
            2i32,
        ),
    ] {
        let output = read(key).unwrap();
        let error = error_event(&output).unwrap();
        assert_eq!(
            (&error["code"], &error["message"]),
            (&code.into(), &message.into()),
            "{key}: {output}"
        );
        assert_eq!(
            finished(&output).map(|(exit_code, _)| exit_code),
            Some(exit.into()),
            "{key}: {output}"
        );
    }
}

#[test]
fn consumer_init_creates_a_new_directory() {
    let apply = read("DX_INIT_DIR_APPLY").unwrap();
    for path in [
        "wrote myproj/MODULE.bazel\n",
        "wrote myproj/.bazelversion\n",
    ] {
        assert!(apply.contains(path), "apply lacks {path}: {apply}");
    }
    assert!(
        apply.contains("exit=0"),
        "apply records its exit code: {apply}"
    );
    let module = read("DX_SCAFFOLD_MODULE").unwrap();
    assert!(
        module.contains("name = \"myproj\""),
        "the module is named after the directory: {module}"
    );
    assert!(
        !module.contains("include("),
        "the module includes nothing: {module}"
    );
    assert!(
        !apply.contains("third_party/rules_dx"),
        "init writes no third_party/rules_dx: {apply}"
    );
    assert!(
        !read("DX_SCAFFOLD_BAZELVERSION").unwrap().trim().is_empty(),
        "a fresh directory pins Bazel"
    );
    let reapply = read("DX_INIT_DIR_REAPPLY").unwrap();
    assert!(
        reapply.contains("exit=0"),
        "re-apply into the now-initialised directory succeeds: {reapply}"
    );
    assert!(
        !reapply.contains("wrote myproj/MODULE.bazel\n"),
        "re-apply leaves MODULE.bazel alone: {reapply}"
    );
}

#[test]
fn consumer_init_applies_and_rechecks_a_foreign_tree() {
    let apply = read("DX_INIT_APPLY").unwrap();
    for file in [
        ".bazelignore",
        ".envrc",
        ".vscode/settings.json",
        ".github/workflows/ci.yml",
        "AGENTS.md",
    ] {
        assert!(
            apply.contains(&format!("wrote {file}\n")),
            "init writes {file}: {apply}"
        );
    }
    assert!(
        !apply.contains("wrote .claude/settings.json\n"),
        "init leaves tool files to --agents: {apply}"
    );
    assert!(
        !apply.contains("wrote MODULE.bazel\n"),
        "init keeps the MODULE.bazel of an existing tree: {apply}"
    );
    assert!(
        apply.contains("exit=0"),
        "apply records its exit code: {apply}"
    );
    let check = read("DX_INIT_CHECK").unwrap();
    assert!(
        check.contains("would create"),
        "check mode reports drift instead of writing: {check}"
    );
    assert!(check.contains("exit=1"), "check mode fails: {check}");
    let clean = read("DX_INIT_CLEAN").unwrap();
    assert!(
        clean.contains("init current: my_project"),
        "an applied tree rechecks clean: {clean}"
    );
    assert!(clean.contains("exit=0"), "a clean tree passes: {clean}");
    let bad = read("DX_INIT_BAD").unwrap();
    assert!(
        bad.contains("invalid directory for dx init"),
        "a directory outside the workspace fails: {bad}"
    );
    assert!(bad.contains("exit=2"), "usage errors exit 2: {bad}");
}

#[test]
fn consumer_dependency_set_fixtures_fail_closed() {
    for (key, prefix) in [
        (
            "DX_SETS_NOLOCK",
            "audit license: failed to assess pypi-frontend: could not read apps/frontend/uv.lock:",
        ),
        (
            "DX_SETS_SECURITY_LUAROCKS",
            "audit security: failed to assess rocks: no advisory backend for LuaRocks rocks;",
        ),
    ] {
        let output = read(key).unwrap();
        let error = error_event(&output).unwrap();
        assert_eq!(error["code"], "audit_failed", "{key}: {error}");
        assert!(
            error["message"]
                .as_str()
                .is_some_and(|message| message.starts_with(prefix)),
            "{key}: {error}"
        );
        assert_eq!(
            finished(&output),
            Some((1.into(), false.into())),
            "{key}: {output}"
        );
    }
}
