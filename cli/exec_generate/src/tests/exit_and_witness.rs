use super::*;

const HELLO: &str = "rust/tests/fixtures/hello/BUILD.bazel";

fn diagnostic_codes(err: &str) -> Vec<&str> {
    stderr_diagnostics(err)
        .into_iter()
        .map(|(code, _)| code)
        .collect()
}

#[test]
fn generate_apply_leaves_module_alone_while_no_family_has_a_module() {
    let mut harness = Harness::new("generate-family-apply");
    let module = "module(name = \"app\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";
    harness.write_source("MODULE.bazel", module);
    harness.write_source("app.sh", "");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let after = fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
    assert_eq!(user_patches::without_include(&after), module);
}

#[test]
fn generate_apply_writes_a_missing_rules_dx_include_before_reading_the_module() {
    let mut harness = Harness::new("generate-include-missing");
    harness.write_source(
        "MODULE.bazel",
        "module(name = \"app\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n\
         include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n",
    );
    harness.write_source("app.sh", "");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        harness
            .workspace
            .join("third_party/rules_dx/rules_dx.MODULE.bazel")
            .is_file()
    );
}

fn loading_workspace(name: &str, mode: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source(
        "MODULE.bazel",
        "module(name = \"app\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n",
    );
    harness.write_source(
        "web/BUILD.bazel",
        "load(\"@aspect_rules_ts//ts:defs.bzl\", \"ts_project\")\n",
    );
    harness.intended = Some(intended_witness(mode, true, "", ""));
    harness
}

#[test]
fn generate_apply_declares_the_rule_sets_build_files_load() {
    let harness = loading_workspace("generate-loaded-apply", "default");
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let module = module_of(&harness);
    let version = RULES_DX_DEPS
        .iter()
        .find(|entry| entry.0 == "aspect_rules_ts")
        .map(|entry| entry.1)
        .expect("pinned");
    assert_eq!(
        module
            .bazel_dep_version("aspect_rules_ts")
            .map(|literal| literal.value.as_str()),
        Ok(version),
        "{}",
        module.source()
    );
    assert!(
        module
            .repo_imports("rules_ts")
            .iter()
            .any(|import| import.alias == "npm_typescript"),
        "{}",
        module.source()
    );
    let (code_7, out_3, err_6) = harness.run(&["generate", "--apply"]);
    assert_eq!(code_7, 0i32, "{out_3}{err_6}");
    assert_eq!(module_of(&harness).source(), module.source());
}

const TS_BUILD: &str = "load(\"@aspect_rules_ts//ts:defs.bzl\", \"ts_project\")\n";

pub(super) struct GazelleWrites<'a> {
    pub(super) file: &'a str,
    pub(super) inner: FakeRunner,
    pub(super) text: &'a str,
    pub(super) workspace: &'a Path,
}

impl dx_process::Runner for GazelleWrites<'_> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
        self.inner.pinned_tool(var)
    }

    fn run(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        if env.iter().any(|pair| pair.0 == GENERATE_ENV_INTENDED) {
            dx_testing::write(&self.workspace.join(self.file), self.text);
        }
        self.inner.run(argv, cwd, env)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

#[test]
fn generate_apply_declares_the_rule_sets_of_the_build_files_gazelle_writes() {
    let mut harness = Harness::new("generate-loaded-written");
    harness.write_source(
        "MODULE.bazel",
        "module(name = \"app\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n",
    );
    harness.write_source("web/app.ts", "");
    harness.intended = Some(intended_witness(
        "default",
        true,
        &intended_create("web/BUILD.bazel", TS_BUILD.as_bytes()),
        "",
    ));
    let inv = invocation(&["generate", "--apply"]);
    let runner = GazelleWrites {
        file: "web/BUILD.bazel",
        inner: harness.runner(),
        text: TS_BUILD,
        workspace: &harness.workspace,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = harness.run_streams(&inv, &runner, &mut out, &mut err);
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(&err)
    );
    assert_eq!(code, 0i32, "{said}");
    let module = module_of(&harness);
    assert!(
        module.bazel_dep("aspect_rules_ts").is_ok(),
        "{said}{}",
        module.source()
    );
}

#[test]
fn generate_apply_refreshes_the_root_lock_after_the_module_is_edited() {
    let harness = loading_workspace("generate-loaded-refresh", "default");
    harness.write_source("MODULE.bazel.lock", "{}\n");
    let runner = ModuleAtRefresh {
        inner: harness.runner(),
        seen: RefCell::new(Vec::new()),
        workspace: &harness.workspace,
    };
    let inv = invocation(&["generate", "--apply"]);
    let code = harness.run_streams(&inv, &runner, &mut Vec::new(), &mut Vec::new());
    assert_eq!(code, 0i32);
    let seen = runner.seen.borrow();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(
        seen.iter().all(|deps| deps.contains("aspect_rules_ts")),
        "{seen:?}"
    );
}

#[test]
fn generate_check_reports_an_undeclared_loaded_rule_set() {
    let harness = loading_workspace("generate-loaded-check", "check");
    let (code, out, err) = harness.run(&["generate"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        dx_notes(&err).ends_with(&[
            "BUILD files use aspect_rules_ts; MODULE.bazel needs bazel_dep aspect_rules_ts 3.10.1",
            "BUILD files load TypeScript rules; MODULE.bazel needs use_repo npm_typescript from the aspect_rules_ts typescript extension",
            "MODULE.bazel would gain a bazel_dep for each module the BUILD files use; run dx generate --apply",
        ]),
        "{err}"
    );
    let module = module_of(&harness);
    assert!(
        module.bazel_dep("aspect_rules_ts").is_err(),
        "{}",
        module.source()
    );
}

#[test]
fn generate_json_emits_one_error_per_generation_error() {
    for (name, args) in [
        (
            "generate-errors-apply",
            vec!["generate", "--apply", "--output=json"],
        ),
        ("generate-errors-check", vec!["generate", "--output=json"]),
    ] {
        let mut harness = Harness::new(name);
        let mode = if args.contains(&"--apply") {
            "default"
        } else {
            "check"
        };
        harness.bazel_code = 1i32;
        harness.intended = Some(intended_witness_failed(
            mode,
            r#"{"language":"cc","message":"boom"},{"language":"go","package":"pkg","message":"bad"}"#,
        ));
        let (code, out, err) = harness.run(&args);
        assert_eq!(code, 1i32, "{out}{err}");
        let events = Stream::of(&out);
        let failed: Vec<_> = events
            .0
            .iter()
            .filter(|item| item["code"] == "generation_failed")
            .collect();
        assert_eq!(failed.len(), 2, "{out}");
        assert_eq!(failed[0]["message"], "boom");
        assert!(failed[0].get("path").is_none(), "{out}");
        assert_eq!(failed[1]["path"], "pkg");
        assert_eq!(failed[1]["phase"], "execute");
        assert!(!events.codes().contains(&"bazel_failed"), "{out}");
        assert_eq!(events.finished()["results_complete"], false, "{out}");
        assert_eq!(events.finished()["exit_code"], 1i32, "{out}");
    }
}

#[test]
fn generate_text_with_generation_errors_exits_1() {
    let mut harness = Harness::new("generate-errors-text");
    harness.bazel_code = 1i32;
    harness.intended = Some(intended_witness_failed(
        "default",
        r#"{"language":"cc","message":"boom"}"#,
    ));
    let (code, out, err) = harness.run(&["generate", "--apply", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(out, "Running generate for //...\n");
}

#[test]
fn generate_failure_without_witness_stays_incomplete() {
    for (name, bazel_code, exit_code) in [
        ("generate-json-ok", 0i32, 1i32),
        ("generate-json-fail", 2i32, 2i32),
    ] {
        let mut harness = Harness::new(name);
        harness.bazel_code = bazel_code;
        let (code, out, _) = harness.run(&["generate", "--output=json"]);
        assert_eq!(code, exit_code, "{out}");
        let events = Stream::of(&out);
        assert_eq!(events.started()["mode"], "check", "{out}");
        assert_eq!(events.finished()["results_complete"], false, "{out}");
        assert!(events.finished().get("changes").is_none(), "{out}");
        assert!(events.changes().is_empty(), "{out}");
        if bazel_code == 0i32 {
            assert!(events.codes().contains(&"invalid_result"), "{out}");
        }
    }
}

struct WitnessIsADirectory(FakeRunner);

impl dx_process::Runner for WitnessIsADirectory {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.0.free_disk_bytes(path)
    }

    fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
        self.0.pinned_tool(var)
    }

    fn run(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        if let Some(pair) = env.iter().find(|pair| pair.0 == GENERATE_ENV_INTENDED) {
            fs::create_dir_all(cwd.join(pair.1))?;
        }
        self.0.run(argv, cwd, env)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.0.vars()
    }
}

#[test]
fn generate_names_a_witness_it_cannot_read() {
    let harness = Harness::new("generate-witness-dir");
    let runner = WitnessIsADirectory(harness.runner());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = harness.run_streams(&invocation(&["generate"]), &runner, &mut out, &mut err);
    let text = String::from_utf8(err).expect("stderr");
    assert_eq!(code, 1i32, "{text}");
    assert!(
        matches!(
            stderr_diagnostics(&text)[..],
            [("invalid_result", message)] if message.starts_with("cannot read ")
        ),
        "{text}"
    );
}

#[test]
fn generate_success_without_witness_fails_closed_in_text() {
    let harness = Harness::new("generate-no-witness");
    let (code, out, err) = harness.run(&["generate", "--output=text"]);
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "invalid_result",
            "generate completed without a result manifest"
        )],
        "{err}"
    );
    assert_eq!(generated_files(&out), [], "{out}");
}

#[test]
fn generate_malformed_witness_fails_closed() {
    let mut harness = Harness::new("generate-malformed");
    harness.intended = Some(b"not json".to_vec());
    let (code, out, err) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(diagnostic_codes(&err), ["invalid_result"], "{err}");
    let events = Stream::of(&out);
    assert!(events.codes().contains(&"invalid_result"), "{out}");
    assert!(events.changes().is_empty(), "{out}");
    assert_eq!(events.finished()["results_complete"], false, "{out}");
}

#[test]
fn generate_invalid_witness_fails_closed() {
    let mut harness = Harness::new("generate-invalid");
    harness.intended = Some(intended_witness("check", false, "", ""));
    let (code, _, err) = harness.run(&["generate", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(diagnostic_codes(&err), ["invalid_result"], "{err}");
}

#[test]
fn generate_partial_default_reports_attempted_prefix() {
    let mut harness = Harness::generate_witness("xyz\n", "generate-partial");
    harness.bazel_code = 2i32;
    let (code, out, _) = harness.run(&["generate", "--apply", "--output=json"]);
    assert_eq!(code, 2i32, "{out}");
    let events = Stream::of(&out);
    let changes = events.changes();
    assert!(!changes.is_empty(), "{out}");
    assert!(
        changes.iter().all(|change| change["effect"] != "proposed"),
        "{out}"
    );
    assert_eq!(events.with_code("bazel_failed")["exit_code"], 2i32, "{out}");
    let finished = events.finished();
    assert_eq!(finished["results_complete"], false, "{out}");
    assert_eq!(finished["exit_code"], 2i32, "{out}");
    assert_eq!(finished["changes"]["applied"], 1i32, "{out}");
    assert_eq!(finished["changes"]["refused"], 0i32, "{out}");
    assert_eq!(finished["changes"]["modify"], 1i32, "{out}");
}

#[test]
fn generate_partial_default_text_lists_written_files() {
    let mut harness = Harness::generate_witness("xyz\n", "generate-partial-text");
    harness.bazel_code = 2i32;
    let (code, out, err) = harness.run(&["generate", "--apply", "--output=text"]);
    assert_eq!(code, 2i32, "{out}{err}");
    assert_eq!(generated_files(&out), [("Modified", HELLO)], "{out}");
}

#[test]
fn generate_not_applied_fails_and_text_reports_the_json_refusals() {
    let json = Harness::generate_witness("stale\n", "generate-not-applied");
    let (code, out, err) = json.run(&["generate", "--apply", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let refused = change_effects(&out);
    assert_eq!(
        refused,
        [refused_change(
            "rust/tests/fixtures/hello/BUILD.bazel",
            "write_mismatch"
        )],
        "{out}"
    );
    assert_eq!(Stream::of(&out).finished()["exit_code"], 1i32, "{out}");
    let text = Harness::generate_witness("stale\n", "generate-not-applied-text");
    let (text_code, text_out, text_err) = text.run(&["generate", "--apply", "--output=text"]);
    assert_eq!(text_code, 1i32, "{text_out}{text_err}");
    assert_eq!(cli::not_applied(&text_err), refused, "{text_err}");
}

#[test]
fn generate_kind_follows_the_gazelle_status() {
    use super::GazelleStatus::{Completed, Failed};
    assert_eq!(generate_kind(1, Completed, true), PhaseKind::Findings);
    assert_eq!(
        generate_kind(1, Completed, false),
        PhaseKind::GenerateFailed
    );
    assert_eq!(generate_kind(1, Failed(1), true), PhaseKind::GenerateFailed);
    assert_eq!(
        generate_kind(1, Failed(1), false),
        PhaseKind::GenerateFailed
    );
    assert_eq!(generate_kind(2, Failed(2), true), PhaseKind::Selection);
    assert_eq!(generate_kind(8, Failed(8), true), PhaseKind::Cancelled);
    assert_eq!(generate_kind(36, Failed(36), true), PhaseKind::Host);
    assert_eq!(generate_kind(0, Completed, true), PhaseKind::Clean);
}

fn diff_exit_harness(name: &str, patch: Option<&[u8]>) -> Harness {
    let mut harness = Harness::new(name);
    harness.generate_code = Some(1i32);
    harness.patch = patch.map(<[u8]>::to_vec);
    harness.intended = Some(intended_witness(
        "check",
        true,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        "",
    ));
    harness
}

#[test]
fn generate_check_exit_one_without_a_patch_is_a_tool_failure() {
    for (name, patch) in [
        ("generate-no-patch", None),
        ("generate-empty-patch", Some(&b""[..])),
    ] {
        let harness = diff_exit_harness(name, patch);
        let (_, out, err) = harness.run(&["generate", "--output=json"]);
        assert!(
            Stream::of(&out).codes().contains(&"bazel_failed"),
            "{out}{err}"
        );
    }
}

#[test]
fn generate_check_exit_one_with_a_patch_is_findings() {
    let harness = diff_exit_harness("generate-patch", Some(b"--- a\n+++ b\n"));
    let (code, out, err) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = Stream::of(&out);
    assert!(!events.codes().contains(&"bazel_failed"), "{out}");
    assert!(!events.changes().is_empty(), "{out}");
}

#[test]
fn generate_check_failure_after_a_diff_reports_bazel_failed() {
    let mut harness = diff_exit_harness("generate-diff-exit-two", Some(b"--- a\n+++ b\n"));
    harness.generate_code = Some(2i32);
    let (code, out, err) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code, 2i32, "{out}{err}");
    let events = Stream::of(&out);
    assert!(events.codes().contains(&"bazel_failed"), "{out}");
    assert_eq!(events.finished()["exit_code"], 2i32, "{out}");
}

#[test]
fn generate_check_exit_one_with_a_clean_witness_is_a_failure() {
    let mut harness = Harness::new("generate-clean-exit-one");
    harness.generate_code = Some(1i32);
    harness.patch = Some(b"--- a\n+++ b\n".to_vec());
    harness.intended = Some(intended_witness("check", true, "", ""));
    let (code, out, err) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = Stream::of(&out);
    assert!(events.codes().contains(&"bazel_failed"), "{out}");
    assert_eq!(events.finished()["exit_code"], 1i32, "{out}");
}

#[test]
fn generate_witness_result_contradicting_files_fails_closed() {
    let mut harness = Harness::new("generate-contradicting-result");
    harness.intended = Some(intended_witness_with_result(
        "check",
        "clean",
        true,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        "",
    ));
    let (code, out, err) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = Stream::of(&out);
    assert!(events.codes().contains(&"invalid_result"), "{out}");
    assert!(events.changes().is_empty(), "{out}");
}

#[test]
fn generate_check_reports_changes_without_mutations() {
    let mut harness = Harness::new("generate-check-json");
    harness.intended = Some(intended_witness(
        "check",
        true,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        &intended_ignored("rust/tests/fixtures/hello/BUILD.bazel", "rust", "serde"),
    ));
    let (code, out, err) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = Stream::of(&out);
    assert_eq!(events.started()["mode"], "check", "{out}");
    assert!(!events.changes().is_empty(), "{out}");
    assert!(events.codes().contains(&"ignored_import"), "{out}");
    assert_eq!(events.finished()["exit_code"], 1i32, "{out}");
}

#[test]
fn generate_check_reports_changes_despite_diff_exit() {
    let mut harness = Harness::new("generate-check-diff-exit");
    harness.intended = Some(intended_witness(
        "check",
        true,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        &intended_ignored("rust/tests/fixtures/hello/BUILD.bazel", "rust", "serde"),
    ));
    harness.bazel_code = 1i32;
    harness.patch = Some(b"--- a\n+++ b\n".to_vec());
    let (code, out, err) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = Stream::of(&out);
    assert!(!events.codes().contains(&"bazel_failed"), "{out}");
    assert_eq!(events.started()["mode"], "check", "{out}");
    assert!(!events.changes().is_empty(), "{out}");
    assert!(events.codes().contains(&"ignored_import"), "{out}");
    assert_eq!(events.finished()["exit_code"], 1i32, "{out}");
}

#[test]
fn generate_check_text_lists_changes_and_clean_succeeds() {
    let mut harness = Harness::new("generate-check-text");
    harness.intended = Some(intended_witness(
        "check",
        true,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        "",
    ));
    let (code, out, err) = harness.run(&["generate", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(plan_summaries(&out), [("generate", "//...")], "{out}");
    assert_eq!(generated_files(&out), [("Modified", HELLO)], "{out}");

    let mut clean = Harness::new("generate-check-clean");
    clean.intended = Some(intended_witness("check", true, "", ""));
    let (code_6, out_2, err_5) = clean.run(&["generate", "--output=text"]);
    assert_eq!(code_6, 0i32, "{out_2}{err_5}");
    assert_eq!(plan_summaries(&out_2), [("generate", "//...")], "{out_2}");
    assert_eq!(generated_files(&out_2), [], "{out_2}");
}

#[test]
fn generate_incomplete_check_reports_nothing() {
    let mut harness = Harness::new("generate-incomplete-check");
    harness.write_source("rust/tests/fixtures/hello/BUILD.bazel", "xyz\n");
    harness.intended = Some(intended_witness(
        "check",
        false,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        "",
    ));
    harness.bazel_code = 2i32;
    let (code, out, _) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code, 2i32, "{out}");
    let events = Stream::of(&out);
    assert!(events.changes().is_empty(), "{out}");
    assert_eq!(events.finished()["results_complete"], false, "{out}");
    assert!(events.finished().get("changes").is_none(), "{out}");
}

#[test]
fn generate_diff_renders_validated_patch_only() {
    let harness = Harness::generate_witness("xyz\n", "generate-diff");
    let (code, out, err) = harness.run(&["generate", "--apply", "--diff"]);
    assert_eq!(code, 0i32, "{err}");
    assert_eq!(
        out,
        format!("--- a/{HELLO}\n+++ b/{HELLO}\n@@ -1,1 +1,1 @@\n-abc\n+xyz\n")
    );
    assert_eq!(err, "", "{err}");
}

#[test]
fn generate_diff_reports_an_empty_create_instead_of_an_unappliable_patch() {
    let mut harness = Harness::new("generate-diff-empty-create");
    harness.intended = Some(intended_witness(
        "default",
        true,
        &intended_create("new/BUILD.bazel", b""),
        "",
    ));
    let (code, out, err) = harness.run(&["generate", "--apply", "--diff"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(out, "", "{out}");
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            ErrorCode::DiffFailed.name(),
            "failed to render generate patch: cannot create empty \"new/BUILD.bazel\": a unified diff has no hunk for a file with no content"
        )],
        "{err}"
    );
}

#[test]
fn generate_diff_renders_a_non_empty_create() {
    let mut harness = Harness::new("generate-diff-create");
    harness.write_source("new/BUILD.bazel", "# created\n");
    harness.intended = Some(intended_witness(
        "default",
        true,
        &intended_create("new/BUILD.bazel", b"# created\n"),
        "",
    ));
    let (code, out, err) = harness.run(&["generate", "--apply", "--diff"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        out,
        "--- /dev/null\n+++ b/new/BUILD.bazel\n@@ -0,0 +1,1 @@\n+# created\n"
    );
    assert_eq!(err, "", "{err}");
}

#[test]
fn generate_dispatch_env_carries_scope_mode_and_witness() {
    let harness = Harness::generate_witness("xyz\n", "generate-dispatch");
    let (code, out, err) = harness.run(&["generate", "--apply", "//a:one", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let seen = harness.seen_env.borrow();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(
        seen[0], seen[1],
        "the run that finds nothing left asks the same"
    );
    let env: HashMap<&str, &str> = seen[0]
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    assert_eq!(
        env.get(GENERATE_ENV_SCOPE).copied(),
        Some(r#"[{"dirs":["a"],"element":"//a:one","excluded":[],"recursive":false}]"#),
        "{seen:?}"
    );
    assert_eq!(env.get(GENERATE_ENV_MODE).copied(), Some("default"));
    assert_eq!(
        env.get(GENERATE_ENV_DROP_DEPS),
        None,
        "dx generate --apply reports deps"
    );
    let intended = env
        .get(GENERATE_ENV_INTENDED)
        .copied()
        .expect("witness path");
    assert!(
        Path::new(intended)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json")),
        "{intended}"
    );
    assert_eq!(
        fs::read(intended).expect("witness bytes"),
        settled_witness(&harness.intended.expect("canned witness")),
        "runner observes the dispatched witness path"
    );

    let mut check = Harness::new("generate-dispatch-check");
    check.intended = Some(intended_witness("check", true, "", ""));
    let (code_5, _, err_4) = check.run(&["generate", "--output=text"]);
    assert_eq!(code_5, 0i32, "{err_4}");
    let seen_2 = check.seen_env.borrow();
    assert_eq!(
        seen_2[0]
            .iter()
            .find_map(|pair| (pair.0 == GENERATE_ENV_MODE).then_some(pair.1.as_str())),
        Some("check"),
        "{seen_2:?}"
    );
}

#[test]
fn generate_quiet_apply_prints_nothing() {
    let mut quiet = Harness::new("generate-quiet");
    quiet.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, _) = quiet.run(&["generate", "--apply", "--quiet"]);
    assert_eq!(code, 0i32, "{out}");
    assert_eq!(out, "", "{out:?}");
}

#[test]
fn generate_scoped_run_resolves_labels_without_queries() {
    let harness = Harness::generate_witness("xyz\n", "generate-scoped");
    let (code, out, err) = harness.run(&["generate", "--apply", "//a:one", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert_eq!(plan_summaries(&out), [("generate", "//a:one")], "{out}");
    assert!(
        harness.query.calls.borrow().is_empty(),
        "label scope issues no ownership queries"
    );
}

#[test]
fn generate_unresolvable_scope_fails_pre_exec() {
    let harness = Harness::new("generate-bad-scope");
    let (code, _, err) = harness.run(&["generate", "no/such/dir"]);
    assert_eq!(code, 2i32, "{err}");
}

#[test]
fn generate_reports_and_conflicts_fail_pre_exec() {
    let harness = Harness::new("generate-report");
    let (code, _, err) = harness.run(&["generate", "--report=sarif=out.sarif"]);
    assert_eq!(code, 2i32, "{err}");
    assert_eq!(
        dx_notes(&err).first(),
        Some(
            &"option \"--report=sarif=out.sarif\" is not supported by dx generate: use it with dx build|check|coverage|license|lint|security|test|typecheck|watch"
        ),
        "{err}"
    );

    let harness_2 = Harness::new("generate-conflict");
    let (code_4, _, err_3) = harness_2.run(&["generate", "--", "--home_rc"]);
    assert_eq!(code_4, 2i32, "{err_3}");
}

#[test]
fn generate_launch_failure_and_signal_are_operational() {
    let mut harness = Harness::new("generate-launchfail");
    harness.io_error = true;
    let (code, out, err) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(Stream::of(&out).codes().contains(&"launch_failed"), "{out}");

    let mut signalled = Harness::new("generate-signalled");
    signalled.signalled = true;
    let (code_3, _, err_2) = signalled.run(&["generate", "--output=text"]);
    assert_eq!(code_3, 1i32, "{err_2}");
    assert_eq!(diagnostic_codes(&err_2), ["bazel_signalled"], "{err_2}");
}

#[test]
fn generate_default_checks_without_writing() {
    let mut harness = Harness::new("generate-default-check");
    harness.write_source("rust/tests/fixtures/hello/BUILD.bazel", "xyz\n");
    harness.intended = Some(intended_witness(
        "check",
        true,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        "",
    ));
    let (code, out, err) = harness.run(&["generate", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(plan_summaries(&out), [("generate", "//...")], "{out}");
    assert_eq!(generated_files(&out), [("Modified", HELLO)], "{out}");
    assert_eq!(
        fs::read(
            harness
                .workspace
                .join("rust/tests/fixtures/hello/BUILD.bazel")
        )
        .expect("source"),
        b"xyz\n",
        "default check leaves sources untouched"
    );
    assert_eq!(err, "", "{err}");
}

#[test]
fn generate_default_check_json_reports_changes_without_mutations() {
    let mut harness = Harness::new("generate-default-check-json");
    harness.intended = Some(intended_witness(
        "check",
        true,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        "",
    ));
    let (code, out, err) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = Stream::of(&out);
    assert_eq!(events.started()["mode"], "check", "{out}");
    assert!(!events.changes().is_empty(), "{out}");
    assert_eq!(events.finished()["exit_code"], 1i32, "{out}");
}

fn generate_phase(harness: &Harness, words: &[&str]) -> PhaseRun {
    let parsed = dx_plan::args::parse(&cli::strings(words)).expect("parse");
    let inv = dx_plan::args::apply_here(&parsed, &harness.workspace, &harness.cwd).expect("here");
    let request = inv.generate_request().expect("generate request");
    let runner = harness.runner();
    let mut out = Vec::new();
    let mut err = Vec::new();
    execute_generate_phase(&request, harness.env(&runner, &mut out, &mut err))
}

#[test]
fn generate_apply_phase_reports_its_modify_as_touched() {
    let harness = Harness::generate_witness("xyz\n", "generate-phase-effects");
    let run = generate_phase(&harness, &["generate", "--apply", "--output=text"]);
    assert_eq!(run.code, 0i32);
    assert_eq!(run.effects.changes, 1);
    assert_eq!(run.effects.applied, 1);
    assert_eq!(run.effects.not_applied, 0);
    assert!(run.effects.touched(), "{:?}", run.effects);
}

#[test]
fn generate_launch_failure_and_signal_end_the_phase_as_host() {
    let mut launch_failed = Harness::new("generate-phase-launchfail");
    launch_failed.io_error = true;
    let mut signalled = Harness::new("generate-phase-signalled");
    signalled.signalled = true;
    for harness in [launch_failed, signalled] {
        let run = generate_phase(&harness, &["generate", "--output=text"]);
        assert_eq!(run.code, 1i32);
        assert_eq!(run.kind, PhaseKind::Host);
    }
}

#[test]
fn generate_interrupted_without_manifest_ends_the_phase_as_cancelled() {
    let mut harness = Harness::new("generate-phase-interrupted");
    harness.generate_code = Some(8i32);
    let run = generate_phase(&harness, &["generate", "--output=text"]);
    assert_eq!(run.kind, PhaseKind::Cancelled);
}

#[test]
fn generate_apply_phase_with_no_changes_is_untouched() {
    let mut harness = Harness::generate_witness("xyz\n", "generate-phase-untouched");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let run = generate_phase(&harness, &["generate", "--apply", "--output=text"]);
    assert_eq!(run.code, 0i32);
    assert_eq!(run.kind, PhaseKind::Clean);
    assert_eq!(run.effects, PhaseEffects::default());
    assert!(!run.effects.touched());
}

#[test]
fn generate_apply_writes_after_default_check_reports_drift() {
    let witness = || {
        intended_witness(
            "check",
            true,
            &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
            "",
        )
    };
    let mut harness = Harness::new("generate-apply-after-check");
    harness.write_source("rust/tests/fixtures/hello/BUILD.bazel", "xyz\n");
    harness.intended = Some(witness());
    let (code, _, _) = harness.run(&["generate", "--output=text"]);
    assert_eq!(code, 1i32);
    harness.intended = Some(intended_witness(
        "default",
        true,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        "",
    ));
    let (code_2, out, err) = harness.run(&["generate", "--apply", "--output=text"]);
    assert_eq!(code_2, 0i32, "{out}{err}");
    assert_eq!(generated_files(&out), [("Modified", HELLO)], "{out}");
}
