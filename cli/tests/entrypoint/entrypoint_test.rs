//! Checks the public entry point label of the consumer repository.
use dx_testing::serde_json;
use dx_testing::serde_json::Value;
use std::env;
use std::fs;
use std::path::PathBuf;

struct StatusRun {
    events: Vec<Value>,
    exit: i32,
    stderr: String,
}

impl StatusRun {
    fn check(&self, name: &str) -> &Value {
        self.events
            .iter()
            .find(|event| event["event"] == "status" && event["name"] == name)
            .unwrap_or_else(|| panic!("no {name} check in {:?}", self.events))
    }

    fn error_code(&self) -> Option<&str> {
        self.events
            .iter()
            .find(|event| event["event"] == "error")
            .and_then(|event| event["code"].as_str())
    }

    fn tools_record(&self) -> &Value {
        self.events
            .iter()
            .find(|event| event["event"] == "capability" && event["name"] == "workspace:tools")
            .expect("workspace:tools record")
    }
}

fn read(key: &str) -> String {
    let rel = env::var(key).unwrap_or_else(|_| panic!("{key} must name a captured output"));
    let path: PathBuf = dx_testing::resolve_runfiles(&rel);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

#[test]
fn the_public_label_answers_help_from_the_consumer_repository() {
    let help = read("DX_PUBLIC_HELP");
    assert!(
        help.starts_with("dx - Run Bazel workflows"),
        "the public launcher must print its own help: {help}"
    );
    assert!(help.contains("Usage: dx [COMMAND]"), "help: {help}");
}

#[test]
fn root_module_public_label_is_the_source_binary() {
    assert_eq!(
        read("DX_PUBLIC_HELP"),
        read("DX_CRATE_HELP"),
        "in the root module, @rules_dx//dx/launch:dx must stay the source binary @rules_dx//cli/cli:dx"
    );
}

#[test]
fn the_public_label_runs_real_commands_over_a_consumer_workspace() {
    let pins = read("DX_PREBUILT_PINS");
    let release = pins
        .lines()
        .find_map(|line| line.strip_prefix("DX_VERSION = \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .expect("pins.bzl must define DX_VERSION");
    let version = read("DX_PUBLIC_VERSION");
    assert!(
        version.contains(&format!("dx {release}")),
        "version: {version}"
    );
    let status = read("DX_PUBLIC_STATUS");
    assert!(status.contains("pin: ok"), "status: {status}");
    let completion = read("DX_PUBLIC_COMPLETION");
    assert!(
        completion.contains("_clap_complete_dx"),
        "completion: {completion}"
    );
}

fn status_run(key: &str) -> StatusRun {
    let text = read(key);
    let mut run = StatusRun {
        exit: -1,
        events: Vec::new(),
        stderr: String::new(),
    };
    for line in text.lines() {
        if let Some(code) = line.strip_prefix("exit=") {
            run.exit = code.parse().expect("exit code");
        } else if line.starts_with('{') && run.exit < 0i32 {
            run.events
                .push(serde_json::from_str(line).expect("status JSON line"));
        } else {
            run.stderr.push_str(line);
            run.stderr.push('\n');
        }
    }
    run
}

#[test]
fn consumer_status_reports_a_healthy_selected_tool() {
    let run = status_run("DX_STATUS_HEALTHY");
    assert_eq!(run.exit, 0i32, "{}", run.stderr);
    assert_eq!(run.check("module")["severity"], "info");
    assert_eq!(run.check("pin")["severity"], "info");
    let tools = run.check("tools");
    assert_eq!(tools["severity"], "info", "{tools}");
    let detail = tools["detail"].as_str().expect("detail");
    assert!(detail.starts_with("available:"), "{tools}");
    assert!(detail.contains("aaaaaaaaaaaa"), "{tools}");
    assert_eq!(run.tools_record()["availability"], "available");
    assert_eq!(run.tools_record()["source"], "workspace-record");
    assert_eq!(run.error_code(), None);
}

#[test]
fn consumer_status_keeps_unobserved_evidence_unknown() {
    let run = status_run("DX_STATUS_UNSELECTED");
    assert_eq!(run.exit, 0i32, "{}", run.stderr);
    let tools = run.check("tools");
    assert_eq!(tools["severity"], "warning");
    assert!(
        tools["detail"]
            .as_str()
            .expect("detail")
            .starts_with("unknown:"),
        "{tools}"
    );
    assert_eq!(tools["hint"], "dx sync");
    assert_eq!(run.tools_record()["availability"], "unknown");
}

#[test]
fn consumer_status_findings_use_their_own_error_code() {
    let bare = status_run("DX_STATUS_BARE");
    assert_eq!(bare.exit, 1i32);
    assert_eq!(bare.error_code(), Some("status_check_failed"));
    assert_eq!(bare.check("module")["severity"], "error");
    assert_eq!(bare.check("module")["hint"], "dx init");
    assert_eq!(bare.check("pin")["severity"], "info");
    let skew = status_run("DX_STATUS_SKEW");
    assert_eq!(skew.exit, 1i32);
    assert_eq!(skew.error_code(), Some("status_check_failed"));
    let module = skew.check("module");
    assert!(
        module["detail"].as_str().expect("detail").contains("9.9.9"),
        "{module}"
    );
    let pin = status_run("DX_STATUS_PIN");
    assert_eq!(pin.exit, 0i32);
    assert_eq!(pin.check("pin")["severity"], "warning");
}

#[test]
fn consumer_status_detects_missing_and_corrupt_tools() {
    for (key, problem) in [
        (
            "DX_STATUS_MISSING_TOOL",
            "tool points at a missing Bazel artifact",
        ),
        ("DX_STATUS_CORRUPT_TOOL", "tool is not a managed link"),
    ] {
        let run = status_run(key);
        assert_eq!(run.exit, 1i32, "{key}");
        assert_eq!(run.error_code(), Some("status_check_failed"), "{key}");
        assert!(
            run.stderr.contains("failed checks: tools"),
            "{key}: {}",
            run.stderr
        );
        let tools = run.check("tools");
        assert_eq!(tools["severity"], "error", "{key}");
        let detail = tools["detail"].as_str().expect("detail");
        assert!(detail.starts_with("unavailable:"), "{key}: {tools}");
        assert!(detail.contains(problem), "{key}: {tools}");
        assert_eq!(tools["hint"], "dx sync", "{key}");
        assert_eq!(run.tools_record()["availability"], "unavailable", "{key}");
    }
}

fn error_event(output: &str) -> Value {
    output
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|event| event["event"] == "error")
        .expect("an error event")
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
        let error = error_event(&read(key));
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
    let license = read("DX_SETS_LICENSE");
    assert!(
        license.contains("audit_license_clean"),
        "license passes with no packages: {license}"
    );
    let uv_edit = read("DX_SETS_EDIT");
    assert!(
        uv_edit.contains("update needs one package, not a whole set"),
        "edit asks for a package of the configured uv set: {uv_edit}"
    );
    let update = read("DX_SETS_UPDATE_RUBY");
    assert!(
        update.contains("offline_required"),
        "configured ruby sets check through the lock step: {update}"
    );
    let gems_edit = read("DX_SETS_EDIT_PINNED");
    assert!(
        gems_edit.contains("update pending: gems:rack 1.0 is not declared in apps/rb/Gemfile"),
        "edit leaves the configured ruby set undeclared: {gems_edit}"
    );
    let cargo_edit = read("DX_SETS_EDIT_CARGO");
    assert!(
        cargo_edit
            .contains("update pending: crates:serde 2.0.0 is not declared in apps/rs/Cargo.toml"),
        "edit plans an undeclared cargo package without writing: {cargo_edit}"
    );
    assert!(
        cargo_edit.contains("cannot resolve cargo hub \"crates\""),
        "update refuses a cargo hub missing from use_repo: {cargo_edit}"
    );
    let composer_edit = read("DX_SETS_EDIT_COMPOSER");
    assert!(
        composer_edit.contains("acme/other"),
        "update refuses an undeclared composer package: {composer_edit}"
    );
    let opam_edit = read("DX_SETS_EDIT_OPAM");
    assert!(
        opam_edit.contains("lwt"),
        "update refuses an undeclared opam package: {opam_edit}"
    );
}

#[test]
fn consumer_init_creates_a_new_directory() {
    let apply = read("DX_INIT_DIR_APPLY");
    for path in [
        "wrote myproj/MODULE.bazel\n",
        "wrote myproj/.bazelversion\n",
        "wrote myproj/.dx/pins\n",
        "wrote myproj/tools/dx\n",
    ] {
        assert!(apply.contains(path), "apply lacks {path}: {apply}");
    }
    assert!(
        apply.contains("exit=0"),
        "apply records its exit code: {apply}"
    );
    let module = read("DX_SCAFFOLD_MODULE");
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
        !read("DX_SCAFFOLD_BAZELVERSION").trim().is_empty(),
        "a fresh directory pins Bazel"
    );
    assert!(
        !read("DX_SCAFFOLD_VERSION").trim().is_empty(),
        "the new directory pins a dx version"
    );
    let reapply = read("DX_INIT_DIR_REAPPLY");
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
    let apply = read("DX_INIT_APPLY");
    for file in [
        ".bazelignore",
        "tools/dx",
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
    let check = read("DX_INIT_CHECK");
    assert!(
        check.contains("would create"),
        "check mode reports drift instead of writing: {check}"
    );
    assert!(check.contains("exit=1"), "check mode fails: {check}");
    let clean = read("DX_INIT_CLEAN");
    assert!(
        clean.contains("init current: my_project"),
        "an applied tree rechecks clean: {clean}"
    );
    assert!(clean.contains("exit=0"), "a clean tree passes: {clean}");
    let bad = read("DX_INIT_BAD");
    assert!(
        bad.contains("invalid directory for dx init"),
        "a directory outside the workspace fails: {bad}"
    );
    assert!(bad.contains("exit=2"), "usage errors exit 2: {bad}");
    assert!(
        !read("DX_INIT_VERSION").trim().is_empty(),
        "the wired tree pins a dx version"
    );
}

#[test]
fn consumer_dependency_set_fixtures_fail_closed() {
    let bad = read("DX_SETS_BAD_KIND");
    assert!(
        bad.contains("needs literal arguments"),
        "a computed hub fails closed: {bad}"
    );
    let nolock = read("DX_SETS_NOLOCK");
    assert!(
        nolock.contains("failed to assess pypi-frontend"),
        "a missing lock fails the license audit: {nolock}"
    );
    assert!(
        nolock.contains("apps/frontend/uv.lock"),
        "a missing lock names its path: {nolock}"
    );
}
