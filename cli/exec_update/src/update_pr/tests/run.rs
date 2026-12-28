use crate::patch_drop;
use crate::patch_drop::PatchDrops;
use crate::test_env;
use crate::test_env::Released;
use crate::test_env::{Content, GraphRules, HUBS, TestEnv, UNUSABLE_MANIFESTS};
use crate::update_outdated::tests::DirFetch;
use crate::update_pr::Advisories;
use crate::update_pr::pull_request::Progress;
use crate::update_pr::pull_request::apply_updates;
use crate::update_pr::report::report_end;
use crate::update_pr::run;
use crate::update_pr::tests::fixtures::Fixture;
use crate::update_pr::tests::fixtures::fixture_at;
use crate::update_pr::tests::fixtures::manifest_of;
use crate::update_pr::tests::fixtures::publish_main;
use alloc::collections::BTreeMap;
use dx_adopt::dependency_sets::{self, Ecosystem};
use dx_adopt::lock_hubs;
use dx_audit::advisory;
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::Env;
use dx_plan::args;
use dx_plan::args::{Command, Invocation};
use dx_process::Runner;
use dx_process::root_lock::ROOT_LOCK;
use dx_testing::cli;
use dx_update::discover::Candidate;
use dx_update::discover::Findings;
use dx_update::discover::Registry;
use dx_update::pins;
use dx_update::pr::Item;
use dx_update::pr::plan;
use std::fs;

const SERDE_LOCK: &str = "[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n";

fn run_crates_with_open_pr(index: Option<&str>, json: bool) -> (i32, String, String, Fixture) {
    let harness = TestEnv::new("update-pr-run");
    let root = &harness.workspace;
    fs::write(
        root.join("MODULE.bazel"),
        format!(
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//:{}\", cargo_toml = \"//:{}\")\nuse_repo(crate, \"crates\")\n",
            Ecosystem::Cargo.lockfile(),
            manifest_of(Ecosystem::Cargo)
        ),
    )
    .expect("module");
    fs::write(
        root.join(manifest_of(Ecosystem::Cargo)),
        "[dependencies]\nserde = \"1\"\n",
    )
    .expect("manifest");
    fs::write(root.join(Ecosystem::Cargo.lockfile()), SERDE_LOCK).expect("lock");
    let registry = harness.temp.join("registry");
    let dir = registry.join("index.crates.io/se/rd");
    fs::create_dir_all(&dir).expect("mkdir");
    if let Some(index_next) = index {
        fs::write(dir.join("serde"), index_next).expect("index");
    }
    let origin = harness.temp.join("origin.git");
    publish_main(root, &origin);
    let fx = fixture_at(
        root.clone(),
        origin,
        "[{\"number\":5,\"headRefName\":\"dx-update/crates\"}]",
        None,
    );
    let mut words = vec!["update".to_owned(), "--pr".to_owned()];
    if json {
        words.push("--output=json".to_owned());
    }
    let inv = args::parse(&words).expect("parse");
    let runner = TestEnv::runner();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(
        &inv,
        harness.env(&runner, &mut out, &mut err),
        &DirFetch(registry),
        &fx.tools,
        &test_env::dispatch,
    );
    let out_next = String::from_utf8_lossy(&out).into_owned();
    let err_next = String::from_utf8_lossy(&err).into_owned();
    (code, out_next, err_next, fx)
}

#[test]
fn run_with_dir_registries_closes_stale_when_current() {
    let (code, out, err, fx) =
        run_crates_with_open_pr(Some("{\"vers\":\"1.0.0\",\"yanked\":false}\n"), false);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("closed #5"), "{out}");
    assert_eq!(fx.closed(), [5]);
}

#[test]
fn a_failed_lookup_keeps_the_open_pull_request() {
    let (code, out, err, fx) = run_crates_with_open_pr(None, false);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("update_pr_lookup_failed: crates:serde"),
        "{err}"
    );
    assert_eq!(cli::next_steps(&err).len(), 1usize, "{err}");
    assert_eq!(fx.listed(), ["main"]);
    assert!(fx.closed().is_empty(), "{:?}", fx.calls());
}

#[test]
fn a_policy_skip_keeps_the_open_pull_request() {
    let (code, out, err, fx) = run_crates_with_open_pr(
        Some("{\"vers\":\"1.0.0\",\"yanked\":false}\n{\"vers\":\"2.0.0\",\"yanked\":false}\n"),
        false,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("skipped crates:serde"), "{out}");
    assert_eq!(fx.listed(), ["main"]);
    assert!(fx.closed().is_empty(), "{:?}", fx.calls());
}

#[test]
fn a_scope_updates_only_the_sets_its_targets_use() {
    let harness = TestEnv::new("update-pr-scope");
    harness.cargo_set(
        &Content::Bytes(b"[dependencies]\nserde = \"1\"\n"),
        SERDE_LOCK,
    );
    let registry = harness.temp.join("registry");
    dx_test_scratch::write_file(
        &registry,
        "index.crates.io/se/rd/serde",
        "{\"vers\":\"1.0.0\",\"yanked\":false}\n{\"vers\":\"2.0.0\",\"yanked\":false}\n",
    );
    publish(&harness);
    let graph = GraphRules {
        rules: &[("//app:app", &["@dx_crates//:serde"]), ("//docs:site", &[])],
    };
    for (scope, is_used) in [("//app:app", true), ("//docs:site", false)] {
        let fx = fixture_at(
            harness.workspace.clone(),
            harness.temp.join("origin.git"),
            "[]",
            None,
        );
        let inv = args::parse(&cli::strings(&["update", "--pr", scope])).expect("parse");
        let runner = TestEnv::runner();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let env = Env {
            query_runner: &graph,
            ..harness.env(&runner, &mut out, &mut err)
        };
        let code = run(
            &inv,
            env,
            &DirFetch(registry.clone()),
            &fx.tools,
            &test_env::dispatch,
        );
        let stdout = String::from_utf8_lossy(&out);
        let context = format!("{scope}: {stdout}{}", String::from_utf8_lossy(&err));
        assert_eq!(code, 0i32, "{context}");
        assert_eq!(
            stdout.contains("skipped dx_crates:serde"),
            is_used,
            "{context}"
        );
        assert_eq!(stdout.contains("not checked: "), !is_used, "{context}");
    }
}

fn failed_branches(err: &str) -> Vec<&str> {
    let prefix = format!("dx: {}: ", ErrorCode::UpdatePrFailed.name());
    let mut branches: Vec<&str> = err
        .lines()
        .filter_map(|line| line.strip_prefix(&prefix)?.split_once(": "))
        .map(|(branch, _)| branch)
        .filter(|branch| branch.starts_with("dx-update/"))
        .collect();
    branches.sort_unstable();
    branches
}

fn run_pr_with(files: &[(&str, &str)], mirror: &[(&str, &str)]) -> (i32, String, String) {
    run_pr_at(&published(files, mirror), &[])
}

fn published(files: &[(&str, &str)], mirror: &[(&str, &str)]) -> TestEnv {
    let harness = TestEnv::new("update-pr-all");
    let root = &harness.workspace;
    for name_row in files {
        let (ref name, ref text) = *name_row;
        let path = root.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }
    let registry = harness.temp.join("registry");
    for name_row in mirror {
        let (ref name, ref text) = *name_row;
        let path = registry.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }
    publish(&harness);
    harness
}

fn publish(harness: &TestEnv) {
    publish_main(&harness.workspace, &harness.temp.join("origin.git"));
}

fn run_pr_in(harness: &TestEnv, selectors: &[&str]) -> (i32, String, String) {
    publish(harness);
    run_pr_at(harness, selectors)
}

fn run_pr_at(harness: &TestEnv, selectors: &[&str]) -> (i32, String, String) {
    run_pr_steps(harness, selectors, &TestEnv::runner(), &test_env::dispatch)
}

fn run_pr_steps(
    harness: &TestEnv,
    selectors: &[&str],
    runner: &dyn Runner,
    dispatch: &dyn Fn(&Invocation, Env<'_>) -> i32,
) -> (i32, String, String) {
    let fx = fixture_at(
        harness.workspace.clone(),
        harness.temp.join("origin.git"),
        "[]",
        None,
    );
    let words: Vec<String> = ["update", "--pr"]
        .iter()
        .chain(selectors)
        .map(|word| (*word).to_owned())
        .collect();
    let inv = args::parse(&words).expect("parse");
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(
        &inv,
        harness.env(runner, &mut out, &mut err),
        &DirFetch(harness.temp.join("registry")),
        &fx.tools,
        dispatch,
    );
    let out_owned = String::from_utf8_lossy(&out).into_owned();
    let err_owned = String::from_utf8_lossy(&err).into_owned();
    (code, out_owned, err_owned)
}

#[test]
fn an_archive_dx_cannot_follow_is_named_in_text_and_json() {
    let package = "pins:lua/pins.json#lib";
    let files = [
        ("lua/lang.json", r#"{"pins": ["pins.json"]}"#),
        (
            "lua/pins.json",
            r#"{"archives": {"lib": {"urls": ["https://example.com/lib-1.0.0.zip"], "version": "1.0.0"}}}"#,
        ),
    ];
    let harness = published(&files, &[]);
    let (code, out, err) = run_pr_at(&harness, &["pins"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let line = format!("{package}: unknown (none of its urls is on GitHub)\n");
    assert!(out.contains(&line), "{out}");

    let (json_code, json, json_err) = run_pr_at(&harness, &["pins", "--output=json"]);
    assert_eq!(json_code, 0i32, "{json}{json_err}");
    let named = json
        .lines()
        .map(|event| serde_json::from_str::<serde_json::Value>(event).expect("json"))
        .any(|event| {
            let text = event.to_string();
            text.contains(NoticeCode::UpdateOutdatedUnknown.name())
                && text.contains(package)
                && text.contains("on GitHub")
        });
    assert!(named, "{json}");
}

#[test]
fn a_manifest_dx_cannot_read_is_an_infrastructure_failure_for_every_hub() {
    for hub in HUBS {
        let harness = TestEnv::new("update-pr-unreadable");
        harness.hub_set(hub, &Content::Directory);
        let (code, out, err) = run_pr_in(&harness, &[]);
        assert_eq!(
            code,
            dx_error::EXIT_INFRA,
            "{:?}: {out}{err}",
            hub.ecosystem
        );
    }
    let harness = TestEnv::new("update-pr-unreadable-parent");
    harness.uv_set_below_a_directory_manifest();
    let (code, out, err) = run_pr_in(&harness, &[]);
    assert_eq!(code, dx_error::EXIT_INFRA, "parent: {out}{err}");
}

#[test]
fn a_cargo_manifest_dx_cannot_use_exits_by_cause() {
    for (name, manifest, expected) in UNUSABLE_MANIFESTS {
        let harness = TestEnv::new("update-pr-cargo");
        harness.cargo_set(&manifest, "version = 4\n");
        let (code, out, err) = run_pr_in(&harness, &[]);
        assert_eq!(code, expected, "{name}: {out}{err}");
    }
}

#[derive(Clone, Copy)]
enum Child {
    Bazel(i32),
    Dx(i32),
    Program(i32),
}

#[test]
fn a_failed_check_exits_1_unless_dx_itself_could_not_run_it() {
    let checks: [(&str, Child, i32); 6] = [
        (
            "Bazel's code for failed tests",
            Child::Bazel(3),
            dx_error::EXIT_FAILURE,
        ),
        (
            "Bazel's code for a failed build",
            Child::Bazel(1),
            dx_error::EXIT_FAILURE,
        ),
        (
            "Bazel's code for a broken host",
            Child::Bazel(36),
            dx_error::EXIT_INFRA,
        ),
        (
            "a program's own code",
            Child::Program(36),
            dx_error::EXIT_FAILURE,
        ),
        (
            "a host failure in dx",
            Child::Dx(dx_error::EXIT_INFRA),
            dx_error::EXIT_INFRA,
        ),
        ("a passing check", Child::Bazel(0), 0),
    ];
    let harness = published(
        &[(
            "MODULE.bazel",
            "bazel_dep(name = \"rules_x\", version = \"1.0.0\")\n",
        )],
        &[(
            "bcr.bazel.build/modules/rules_x/metadata.json",
            "{\"versions\":[\"1.0.0\",\"1.1.0\"]}",
        )],
    );
    for (name, child, expected) in checks {
        let (Child::Bazel(exit) | Child::Dx(exit) | Child::Program(exit)) = child;
        let (code, out, err) = run_pr_steps(
            &harness,
            &["bazel:rules_x"],
            &Released::new("", exit),
            &|invocation, env| {
                if invocation.command != Command::Check {
                    dx_test_scratch::write_file(env.workspace, "MODULE.bazel", "\n");
                    return 0;
                }
                let status = match child {
                    Child::Dx(code) => return code,
                    Child::Bazel(_) => env.runner.run(&[], env.workspace, &[]).expect("bazel"),
                    Child::Program(_) => env
                        .runner
                        .run_app(&[], env.workspace, &[], None, &[])
                        .expect("program")
                        .expect("not withdrawn"),
                };
                status.code.expect("code")
            },
        );
        assert_eq!(code, expected, "{name}: {out}{err}");
    }
}

#[test]
fn run_covers_workflow_pins_and_bazelversion() {
    let release = "{\"tag_name\":\"v4.1.0\"}";
    let (_, out, err) = run_pr_with(
        &[
            (
                ".github/workflows/ci.yml",
                "jobs:\n  a:\n    steps:\n      - uses: o/r@v4.0.0\n",
            ),
            (".bazelversion", "7.0.0\n"),
        ],
        &[
            ("api.github.com/repos/o/r/releases/latest", release),
            (
                "api.github.com/repos/bazelbuild/bazel/releases/latest",
                "{\"tag_name\":\"7.1.0\"}",
            ),
        ],
    );
    assert_eq!(
        failed_branches(&err),
        ["dx-update/bazel", "dx-update/github-actions"],
        "{out}{err}"
    );
}

#[test]
fn run_opens_module_pull_requests_only_for_named_modules() {
    let module = "bazel_dep(name = \"rules_x\", version = \"1.0.0\")\nbazel_dep(name = \"rules_y\", version = \"1.0.0\")\n";
    let metadata = "{\"versions\":[\"1.0.0\",\"1.1.0\"]}";
    let branches: [(&[&str], &[&str]); 4] = [
        (&[], &[]),
        (&["bazel:rules_x"], &["dx-update/bazel--rules_x"]),
        (
            &["bazel:rules_x", "bazel:rules_y"],
            &["dx-update/bazel--rules_x", "dx-update/bazel--rules_y"],
        ),
        (&["bazel"], &["dx-update/bazel"]),
    ];
    let harness = published(
        &[("MODULE.bazel", module)],
        &[
            ("bcr.bazel.build/modules/rules_x/metadata.json", metadata),
            ("bcr.bazel.build/modules/rules_y/metadata.json", metadata),
        ],
    );
    for (selectors, expected) in branches {
        let (_, out, err) = run_pr_at(&harness, selectors);
        assert_eq!(failed_branches(&err), expected, "{selectors:?} {out}{err}");
    }
}

#[test]
fn run_covers_container_digests() {
    let digest = |digit: &str| format!("sha256:{}", digit.repeat(64));
    let module = format!(
        "oci.pull(name = \"base\", image = \"gcr.io/o/base\", digest = \"{}\")\n",
        digest("1")
    );
    let (_, out, err) = run_pr_with(
        &[("MODULE.bazel", module.as_str())],
        &[("gcr.io/v2/o/base/manifests/latest", &digest("2"))],
    );
    assert_eq!(
        failed_branches(&err),
        ["dx-update/containers"],
        "{out}{err}"
    );
}

#[test]
fn a_module_bump_refreshes_its_lock_and_the_generated_files_before_the_check() {
    use crate::patch_drop::tests::module_candidate;
    let dir = dx_test_scratch::tempdir("dx-exec-update-test-module-lock-");
    let groups = plan(
        &[Item {
            candidate: module_candidate("rules_x", "1.1.0"),
            registry: Registry::Bcr,
            untagged: false,
        }],
        &[],
    );
    let apply = || {
        let mut seen: Vec<String> = Vec::new();
        let mut step = |words: &[String]| -> Result<(), DxError> {
            seen.push(words.join(" "));
            Ok(())
        };
        let applied = apply_updates(
            dir.path(),
            &|_| Ok(String::new()),
            &groups[0],
            &PatchDrops::default(),
            &mut step,
            &mut Progress::new(&|_| {}),
        );
        assert_eq!(applied, Ok(groups[0].clone()));
        seen
    };
    let widen = "update bazel:rules_x 1.1.0 --apply";
    assert_eq!(apply(), [widen, "check"]);
    fs::write(dir.path().join(ROOT_LOCK), "{}\n").expect("lock");
    assert_eq!(apply(), [widen, "lock --apply", "check"]);
    dx_test_scratch::write_file(dir.path(), pins::GENERATED_BUILD, "");
    let generated = format!("run {}", pins::GENERATED_TARGET);
    assert_eq!(apply(), [widen, "lock --apply", &generated, "check"]);
}

#[test]
fn run_groups_go_sets() {
    let go_mod = manifest_of(Ecosystem::Go);
    let module = format!(
        "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//:{go_mod}\")\n"
    );
    let (code, out, err) = run_pr_with(
        &[
            ("MODULE.bazel", module.as_str()),
            (
                go_mod,
                "module m\n\ngo 1.22\n\nrequire example.com/x v1.0.0\n",
            ),
        ],
        &[
            ("proxy.golang.org/example.com/x/@v/list", "v1.0.0\nv1.1.0\n"),
            ("proxy.golang.org/example.com/x/@v/v1.1.0.info", "{}"),
        ],
    );
    let _: i32 = code;
    assert_eq!(failed_branches(&err), ["dx-update/go"], "{out}{err}");
}

#[test]
fn run_plans_ruby_sets() {
    let gemfile = manifest_of(Ecosystem::Ruby);
    let gemfile_lock = dependency_sets::gemfile_lock().expect("gemfile lock");
    let hub_lock = lock_hubs::lock_of("ruby").expect("ruby lock");
    let module = format!(
        "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"gems\", lock = \"//:{hub_lock}\")\n"
    );
    let (code, out, err) = run_pr_with(
        &[
            ("MODULE.bazel", module.as_str()),
            (gemfile, "gem 'rake', '1.0'\n"),
            (
                gemfile_lock,
                "GEM\n  remote: https://rubygems.org/\n  specs:\n    rake (1.0)\n",
            ),
        ],
        &[(
            "rubygems.org/api/v1/versions/rake.json",
            "[{\"number\":\"1.5\",\"prerelease\":false}]",
        )],
    );
    let _: i32 = code;
    assert!(!out.contains("skipped gems:rake"), "{out}");
    assert_eq!(failed_branches(&err), ["dx-update/gems"], "{out}{err}");
}

#[test]
fn run_skips_a_set_dx_cannot_edit() {
    let manifest = manifest_of(Ecosystem::Terraform);
    let lock = lock_hubs::lock_of("terraform").expect("terraform lock");
    let module = format!(
        "terraform = use_extension(\"@rules_dx//terraform:extensions.bzl\", \"terraform\")\nterraform.lock(name = \"tf\", lock = \"//:{lock}\")\n"
    );
    let (code, out, err) = run_pr_with(
        &[
            ("MODULE.bazel", module.as_str()),
            (manifest, ""),
            (
                lock,
                r#"{"packages": [{"name": "registry.terraform.io/hashicorp/null", "version": "3.0.0"}]}"#,
            ),
        ],
        &[(
            "registry.terraform.io/v1/providers/hashicorp/null/versions",
            r#"{"versions": [{"version": "3.2.0"}]}"#,
        )],
    );
    assert_eq!(code, 0i32, "{out}{err}");
    let line =
        "skipped tf:registry.terraform.io/hashicorp/null 3.0.0 -> 3.2.0: dx cannot edit this set\n";
    assert!(out.contains(line), "{out}{err}");
}

#[test]
fn a_patched_module_drops_its_released_patches_before_the_other_steps() {
    use crate::patch_drop::tests::{MODULE_TEXT, RELEASED, module_candidate, patched_workspace};
    let dir = patched_workspace(MODULE_TEXT);
    let root = dir.path();
    let bumped = module_candidate("m", "1.1.0");
    let runner = Released::new(RELEASED, 0);
    let (drops, _) = patch_drop::find(&runner, &[], root, root, &[&bumped]);
    let groups = plan(
        &[Item {
            candidate: bumped,
            registry: Registry::Bcr,
            untagged: false,
        }],
        &[],
    );
    let mut seen: Vec<String> = Vec::new();
    let mut step = |words: &[String]| -> Result<(), DxError> {
        assert!(!root.join("patches/m/a.patch").exists(), "{words:?}");
        seen.push(words.join(" "));
        Ok(())
    };
    let applied = apply_updates(
        root,
        &|_| Ok(String::new()),
        &groups[0],
        &drops,
        &mut step,
        &mut Progress::new(&|_| {}),
    );
    assert_eq!(applied, Ok(groups[0].clone()));
    assert_eq!(seen, ["update bazel:m 1.1.0 --apply", "check"]);
    assert!(
        !fs::read_to_string(root.join("MODULE.bazel"))
            .expect("module")
            .contains("a.patch")
    );
}

#[test]
fn an_update_that_fixes_an_advisory_is_urgent() {
    let harness = TestEnv::new("update-pr-advisory");
    let mirror = harness.temp.join("mirror");
    let publish = |family: &str, body: &[u8]| {
        let url = advisory::advisory_source(family).expect("source");
        let rel = url.strip_prefix("https://").expect("https source");
        dx_testing::write(&mirror.join(rel), body);
    };
    let entry = r#"{"id":"RUSTSEC-1","modified":"2020-01-01T00:00:00Z","affected":[{"package":{"ecosystem":"crates.io","name":"serde"},"ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"1.0.200"}]}]}]}"#;
    let mut zip = dx_archive::ZipWriter::new();
    zip.add_file("RUSTSEC-1.json", entry.as_bytes(), 0o644)
        .expect("add");
    publish("cargo", &zip.finish().expect("zip"));
    publish("npm", b"not a zip");
    let ecosystems = BTreeMap::from([
        ("cargo".to_owned(), Ecosystem::Cargo),
        ("npm".to_owned(), Ecosystem::Npm),
        ("docker".to_owned(), Ecosystem::Bazel),
    ]);
    let mut advisories = Advisories {
        workspace: &harness.workspace,
        source: advisory::file_url(&mirror),
        ecosystems: &ecosystems,
        loaded: BTreeMap::new(),
        found: Findings::default(),
    };
    let candidate = |set: &str, current: &str, latest: &str| Candidate {
        set: set.into(),
        package: "serde".into(),
        current: current.into(),
        latest: latest.into(),
        published: Some("2026-01-14".into()),
        prerelease: false,
        repo: None,
        tags: None,
    };
    assert!(advisories.fixed(&candidate("cargo", "1.0.100", "1.0.200")));
    assert!(!advisories.fixed(&candidate("cargo", "1.0.100", "1.0.150")));
    assert!(!advisories.fixed(&candidate("docker", "1.0.100", "1.0.200")));
    assert!(!advisories.fixed(&candidate("other", "1.0.100", "1.0.200")));
    assert_eq!(advisories.found.errors.len(), 0);
    assert!(!advisories.fixed(&candidate("npm", "1.0.100", "1.0.200")));
    assert!(!advisories.fixed(&candidate("npm", "1.0.100", "1.0.200")));
    assert_eq!(
        advisories.found.errors.len(),
        1,
        "{:?}",
        advisories.found.errors
    );
    assert_eq!(advisories.found.errors[0].set, "npm");
}

#[test]
fn nothing_outdated_prints_one_line() {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let exit = report_end(&mut out, &mut err, &[], &Findings::default(), false);
    assert_eq!(exit, 0i32);
    assert_eq!(String::from_utf8_lossy(&out), "nothing is outdated\n");
    assert_eq!(String::from_utf8_lossy(&err), "");
}

#[test]
fn a_run_that_found_something_but_published_nothing_does_not_claim_all_is_current() {
    let unknown = dx_update::discover::LookupError {
        location: None,
        package: "left-pad".to_owned(),
        reason: "no version list".to_owned(),
        set: "npm".to_owned(),
    };
    for found in [
        Findings {
            errors: vec![unknown.clone()],
            ..Findings::default()
        },
        Findings {
            unknown: vec![unknown],
            ..Findings::default()
        },
    ] {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let exit = report_end(&mut out, &mut err, &[], &found, false);
        assert_eq!(exit, i32::from(!found.errors.is_empty()));
        assert_eq!(String::from_utf8_lossy(&out), "no update to publish\n");
    }
}
