use super::test_support::{Harness, event, event_kinds, events_of_kind, json_events};
use alloc::collections::BTreeMap;
use core::cell::RefCell;
use dx_exec_core::common::{CODE_FROZEN_LOCKED, CODE_UPDATE_WIDEN_FAILED};
use dx_plan::args;
use dx_update::backend;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

const HELLO_CARGO: &str = "rust/tests/fixtures/hello/Cargo.toml";
const CONSUMER_MODULE: &str = "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi\", pyproject = \"//apps/frontend:pyproject.toml\", lock = \"//apps/frontend:uv.lock\")\n";
const CONSUMER_PYPROJECT: &str = r#"
[project]
name = "frontend"
version = "0.1.0"
requires-python = ">=3.9"
dependencies = ["anyio>=4"]
"#;
const PINNED_MODULE: &str = "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"gems\", lock = \"//apps/rb:ruby.lock.json\")\n";
const COMPOSER_MODULE: &str = "composer = use_extension(\"@rules_dx//php:extensions.bzl\", \"composer\")\ncomposer.lock(name = \"vendor\", lock = \"//apps/php:composer.lock.json\")\n";
const COMPOSER_JSON: &str = "{\n    \"require\": {\n        \"psr/log\": \"^1.1\"\n    }\n}\n";
const CPANFILE: &str = "requires 'Text::CSV', '== 2.06';\n";
const CARGO_A: &str =
    "[package]\nname = \"a\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1\"\n";
const CARGO_B: &str =
    "[package]\nname = \"b\"\nversion = \"0.1.0\"\n\n[dependencies]\nanyhow = \"1\"\n";
const CARGO_MEMBER_C: &str = "[workspace]\nmembers = [\"c\"]\n";
const CARGO_SET_MODULE: &str = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//rs/a:Cargo.lock\", cargo_toml = \"//rs/a:Cargo.toml\")\ncrate.from_cargo(name = \"tools\", cargo_lock = \"//rs/b:Cargo.lock\", cargo_toml = \"//rs/b:Cargo.toml\")\nuse_repo(crate, \"crates\", \"tools\")\n";
const MAVEN_MODULE: &str = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(\n    name = \"maven\",\n    artifacts = [\"junit:junit:4.13.2\"],\n    lock_file = \"//third_party:maven_install.json\",\n)\nmaven.install(\n    name = \"other\",\n    artifacts = [\"junit:junit:4.12\"],\n)\nuse_repo(maven, \"maven\", \"other\")\n";
const NPM_MODULE: &str = "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"web\", pnpm_lock = \"//web:pnpm-lock.yaml\")\nnpm.npm_translate_lock(name = \"jobs\", pnpm_lock = \"//jobs:pnpm-lock.yaml\")\n";
const NPM_PACKAGE: &str =
    "{\n  \"name\": \"app\",\n  \"dependencies\": {\n    \"left-pad\": \"1.0.0\"\n  }\n}\n";
const NPM_LOCK: &str = "lockfileVersion: '9.0'\n";
const PAKET_DEPS: &str =
    "source https://api.nuget.org/v3/index.json\nnuget Newtonsoft.Json 12.0.1\n";
const GO_MOD: &str = "module example.com/m\n\ngo 1.22\n\nrequire github.com/google/go-cmp v0.6.0\n";
const GO_SUM: &str = "github.com/google/go-cmp v0.6.0 h1:abc=\n";
const GO_FILES: [(&str, &str); 4] = [
    (
        "MODULE.bazel",
        "bazel_dep(name = \"rules_go\", version = \"0.50.1\")\ngo_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//third_party/go:go.mod\")\n",
    ),
    ("third_party/go/go.mod", GO_MOD),
    ("third_party/go/go.sum", GO_SUM),
    ("tools/go.mod", GO_MOD),
];
const GO_UPDATE: [&str; 5] = [
    "update",
    "go:github.com/google/go-cmp",
    "v0.7.0",
    "--apply",
    "--verbose",
];
const SPLIT_MODULE: &str = "# floor: equals tested\nbazel_dep(name = \"rules_cc\", version = \"0.2.21\")\nsingle_version_override(\n    module_name = \"rules_cc\",\n    version = \"0.2.21\",\n)\n";
const GHA_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CARGO_TREE: [(&str, &str); 3] = [
    ("cli/a/Cargo.toml", "[dependencies]\nanyhow = \"1\"\n"),
    ("cli/b/Cargo.toml", "[dependencies]\nserde = \"1\"\n"),
    (
        "rust/tests/fixtures/hello/Cargo.toml",
        "[dev-dependencies]\nanyhow = { version = \"1.0\" }\n",
    ),
];

type Launch = (Vec<String>, PathBuf, Vec<(String, String)>);

struct GoRunner {
    code: Option<i32>,
    launches: RefCell<Vec<Launch>>,
    scratch: RefCell<Option<PathBuf>>,
    writes: Vec<(&'static str, String)>,
}

impl GoRunner {
    fn new(code: Option<i32>, writes: &[(&'static str, &str)]) -> Self {
        Self {
            code,
            launches: RefCell::default(),
            scratch: RefCell::default(),
            writes: writes
                .iter()
                .map(|entry| (entry.0, entry.1.to_owned()))
                .collect(),
        }
    }
}

impl dx_process::Runner for GoRunner {
    fn run(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        self.launches.borrow_mut().push((
            argv.to_vec(),
            cwd.to_path_buf(),
            env.iter()
                .map(|pair| (pair.0.to_owned(), pair.1.to_owned()))
                .collect(),
        ));
        let at = argv.iter().position(|arg| arg == "-C").expect("-C");
        let out = PathBuf::from(&argv[at + 1]);
        for entry in &self.writes {
            dx_atomic_fs::write_atomic(&out.join(entry.0), entry.1.as_bytes())?;
        }
        *self.scratch.borrow_mut() = out.parent().map(Path::to_path_buf);
        Ok(dx_process::ChildStatus::new(self.code, None))
    }
}

fn cargo_module(dir: &str) -> String {
    format!(
        "bazel_dep(name = \"rules_rs\", version = \"0.2.6\")\n\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(\n    name = \"dx_crates\",\n    cargo_lock = \"//{dir}:Cargo.lock\",\n    cargo_toml = \"//{dir}:Cargo.toml\",\n)\n"
    )
}

/// One manifest is the workspace root; several become members of a root virtual manifest.
fn seed_cargo(harness: &Harness, manifests: &[(&str, &str)]) {
    if let [(path, _)] = *manifests {
        let dir = path.strip_suffix("/Cargo.toml").expect("member manifest");
        harness.write_source("MODULE.bazel", &cargo_module(dir));
    } else {
        let members = manifests
            .iter()
            .map(|entry| {
                format!(
                    "\"{}\"",
                    entry.0.strip_suffix("/Cargo.toml").expect("member")
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        harness.write_source("MODULE.bazel", &cargo_module(""));
        harness.write_source(
            "Cargo.toml",
            &format!("[workspace]\nmembers = [{members}]\n"),
        );
    }
    for entry in manifests {
        harness.write_source(entry.0, entry.1);
    }
}

fn seed(harness: &Harness, path: &str, text: &str) {
    if path.ends_with("Cargo.toml") {
        seed_cargo(harness, &[(path, text)]);
    } else {
        harness.write_source(path, text);
    }
}

#[test]
fn consumer_configured_uv_set_needs_a_package_and_widens_pyproject() {
    let harness = Harness::new("update-consumer");
    harness.write_source("MODULE.bazel", CONSUMER_MODULE);
    harness.write_source("apps/frontend/pyproject.toml", CONSUMER_PYPROJECT);
    let (code, _, err) = harness.run(&["update", "pypi-frontend", "4.1.0", "--apply"]);
    assert_ne!(code, 0i32, "{err}");
    assert!(
        err.contains("update needs one package, not a whole set"),
        "{err}"
    );
    assert_eq!(
        fs::read(harness.workspace.join("apps/frontend/pyproject.toml")).expect("manifest"),
        CONSUMER_PYPROJECT.as_bytes()
    );
    assert!(harness.seen_env.borrow().is_empty());
    let (code_18, _, err_17) = harness.run(&[
        "update",
        "pypi-frontend:anyio",
        "4.1.0",
        "--apply",
        "--offline",
    ]);
    assert_eq!(code_18, 1i32, "{err_17}");
    assert!(err_17.contains("without network"), "{err_17}");
    assert_eq!(
        fs::read(harness.workspace.join("apps/frontend/pyproject.toml")).expect("manifest"),
        CONSUMER_PYPROJECT.as_bytes()
    );
}

#[test]
fn consumer_ruby_set_refuses_an_unversioned_gem_without_mutation() {
    let harness = Harness::new("update-consumer-pinned");
    harness.write_source("MODULE.bazel", PINNED_MODULE);
    let files = [
        (
            "apps/rb/Gemfile",
            "source \"https://rubygems.org\"\ngem \"rack\"\n",
        ),
        ("apps/rb/Gemfile.lock", "GEM\n  specs:\n    rack (3.0.0)\n"),
    ];
    for (rel, text) in files {
        harness.write_source(rel, text);
    }
    let (code, _, err) = harness.run(&["update", "gems:rack", "1.0", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("the gem line needs exactly one literal version requirement"),
        "{err}"
    );
    for (rel, text) in files {
        assert_eq!(
            fs::read(harness.workspace.join(rel)).expect("unchanged"),
            text.as_bytes(),
            "{rel}"
        );
    }
    assert!(harness.seen_env.borrow().is_empty());
}

fn seed_composer_set(harness: &Harness) {
    harness.write_source("MODULE.bazel", COMPOSER_MODULE);
    harness.write_source("apps/php/composer.json", COMPOSER_JSON);
    harness.write_source("apps/php/composer.lock", "{\"packages\":[]}\n");
    harness.write_source("apps/php/composer.lock.json", "{}\n");
}

#[test]
fn consumer_composer_set_refuses_an_undeclared_package_without_mutation() {
    let harness = Harness::new("update-consumer-composer-undeclared");
    seed_composer_set(&harness);
    let (code, _, err) = harness.run(&["update", "vendor:acme/other", "1.0.0", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert_unchanged(&harness, &[("apps/php/composer.json", COMPOSER_JSON)]);
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn consumer_composer_set_widens_the_constraint_and_refreshes() {
    let harness = Harness::new("update-consumer-composer");
    seed_composer_set(&harness);
    let (code, out, err) = harness.run(&["update", "vendor:psr/log", "3.0.2", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        read(&harness, "apps/php/composer.json"),
        COMPOSER_JSON.replace("^1.1", "^3.0.2")
    );
    assert!(!harness.build_argv.borrow().is_empty());
}

fn cpan_registry() -> &'static dx_families::Hub {
    dx_families::hub("cpan").expect("setup.hubs entry cpan")
}

fn cpan_manifest() -> String {
    format!("pl/{}", cpan_registry().manifest)
}

fn seed_cpan_set(harness: &Harness) {
    let hub = cpan_registry();
    let tag = hub.tag.as_ref().expect("cpan tag");
    let lock = hub.lock.as_ref().expect("cpan lock");
    let state = hub.state.as_ref().expect("cpan state");
    harness.write_source(
        "MODULE.bazel",
        &format!(
            "cpan = use_extension(\"{}\", \"{}\")\ncpan.{tag}(name = \"cpan_deps\", lock = \"//pl:{lock}\")\n",
            hub.extension, hub.ecosystem
        ),
    );
    harness.write_source(&cpan_manifest(), CPANFILE);
    harness.write_source(
        &format!("pl/{state}"),
        "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  Text-CSV-2.06\n",
    );
    harness.write_source(
        &format!("pl/{lock}"),
        "{\"schema\":1,\"ecosystem\":\"cpan\",\"inputs\":{},\"packages\":[{\"name\":\"Text-CSV\",\"version\":\"2.06\",\"archives\":[{\"urls\":[\"https://cpan.metacpan.org/authors/id/I/IS/ISHIGAKI/Text-CSV-2.06.tar.gz\"],\"sha256\":\"0000000000000000000000000000000000000000000000000000000000000000\",\"strip_prefix\":\"Text-CSV-2.06\"}],\"deps\":[],\"provides\":[\"Text::CSV\"]}]}\n",
    );
}

#[test]
fn consumer_cpan_set_widens_the_cpanfile_and_refreshes() {
    let harness = Harness::new("update-consumer-cpan");
    seed_cpan_set(&harness);
    let (code, out, err) = harness.run(&["update", "cpan_deps:Text::CSV", "2.07", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        read(&harness, &cpan_manifest()),
        CPANFILE.replace("2.06", "2.07")
    );
    let runs = harness.build_argv.borrow();
    assert_eq!(runs.len(), 2, "{runs:?}");
    assert!(
        runs[0]
            .iter()
            .any(|arg| arg == "@rules_dx//perl/private/tools:carton"),
        "{:?}",
        runs[0]
    );
    assert!(
        runs[1]
            .iter()
            .any(|arg| arg == "@rules_dx//perl/private/tools/lock"),
        "{:?}",
        runs[1]
    );
}

#[test]
fn consumer_cpan_set_refusals_write_nothing_and_launch_nothing() {
    let harness = Harness::new("update-consumer-cpan-refuse");
    seed_cpan_set(&harness);
    let (code, _, err) = harness.run(&["update", "cpan_deps:Other::Mod", "1.0", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    let (code_17, _, err_16) = harness.run(&[
        "update",
        "cpan_deps:Text::CSV",
        "2.07",
        "--apply",
        "--frozen",
    ]);
    assert_eq!(code_17, 1i32, "{err_16}");
    assert_unchanged(&harness, &[(&cpan_manifest(), CPANFILE)]);
    assert!(harness.build_argv.borrow().is_empty());
}

fn seed_cargo_set(harness: &Harness) {
    harness.write_source("MODULE.bazel", CARGO_SET_MODULE);
    harness.write_source("rs/a/Cargo.toml", CARGO_A);
    harness.write_source("rs/b/Cargo.toml", CARGO_B);
    harness.write_source("rs/a/Cargo.lock", "version = 4\n");
    harness.write_source("rs/b/Cargo.lock", "version = 4\n");
}

fn assert_unchanged(harness: &Harness, files: &[(&str, &str)]) {
    for entry in files {
        assert_eq!(
            fs::read(harness.workspace.join(entry.0)).expect("unchanged"),
            entry.1.as_bytes(),
            "{}",
            entry.0
        );
    }
}

#[test]
fn consumer_cargo_set_widens_its_manifest_only_and_repins_the_workspace() {
    let harness = Harness::new("update-consumer-cargo");
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&["update", "crates:serde", "2.0.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("widened crates:serde to 2.0.0 in rs/a/Cargo.toml"),
        "{out}"
    );
    assert!(
        out.contains("refreshed crates via `dx update crates`"),
        "{out}"
    );
    assert_eq!(
        read(&harness, "rs/a/Cargo.toml"),
        CARGO_A.replace("\"1\"", "\"2.0.0\"")
    );
    assert_eq!(read(&harness, "rs/b/Cargo.toml"), CARGO_B);
    let runs = harness.build_argv.borrow();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(
        runs[0].contains(&backend::cargo_label("rules_dx")),
        "{:?}",
        runs[0]
    );
    assert!(
        runs[0].ends_with(&[
            "update".to_owned(),
            "--manifest-path".to_owned(),
            harness
                .workspace
                .join("rs/a/Cargo.toml")
                .to_string_lossy()
                .into_owned(),
        ]),
        "{:?}",
        runs[0]
    );
    assert_eq!(*harness.seen_env.borrow(), vec![Vec::new()]);
    assert_eq!(*harness.seen_cwd.borrow(), vec![harness.workspace.clone()]);
}

#[test]
fn consumer_cargo_set_over_two_directories_widens_every_declaring_manifest_and_repins_once() {
    let harness = Harness::new("update-consumer-cargo-multi");
    seed_cargo_set(&harness);
    let root = format!("{CARGO_A}\n{CARGO_MEMBER_C}");
    harness.write_source("rs/a/Cargo.toml", &root);
    harness.write_source("rs/a/c/Cargo.toml", CARGO_A);
    let (code, out, err) = harness.run(&["update", "crates:serde", "2.0.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        read(&harness, "rs/a/Cargo.toml"),
        root.replace("\"1\"", "\"2.0.0\"")
    );
    assert_eq!(
        read(&harness, "rs/a/c/Cargo.toml"),
        CARGO_A.replace("\"1\"", "\"2.0.0\"")
    );
    assert_eq!(read(&harness, "rs/b/Cargo.toml"), CARGO_B);
    assert_eq!(harness.build_argv.borrow().len(), 1);
}

#[test]
fn consumer_cargo_set_missing_requirement_is_added_to_the_first_manifest_and_repins() {
    let harness = Harness::new("update-consumer-cargo-missing");
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&["update", "crates:anyhow", "2.0.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("added crates:anyhow at 2.0.0 to rs/a/Cargo.toml"),
        "{out}"
    );
    assert!(read(&harness, "rs/a/Cargo.toml").contains("anyhow = \"2.0.0\""));
    assert_unchanged(&harness, &[("rs/b/Cargo.toml", CARGO_B)]);
    assert_eq!(harness.build_argv.borrow().len(), 1);
}

#[test]
fn consumer_cargo_set_widens_only_the_manifests_that_declare_the_crate() {
    let harness = Harness::new("update-consumer-cargo-partial");
    seed_cargo_set(&harness);
    let root = format!("{CARGO_A}\n{CARGO_MEMBER_C}");
    harness.write_source("rs/a/Cargo.toml", &root);
    harness.write_source("rs/a/c/Cargo.toml", CARGO_B);
    let (code, out, err) = harness.run(&["update", "crates:serde", "2.0.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        read(&harness, "rs/a/Cargo.toml"),
        root.replace("\"1\"", "\"2.0.0\"")
    );
    assert_unchanged(
        &harness,
        &[("rs/b/Cargo.toml", CARGO_B), ("rs/a/c/Cargo.toml", CARGO_B)],
    );
    assert_eq!(harness.build_argv.borrow().len(), 1);
}

#[test]
fn consumer_cargo_set_refusals_write_nothing_and_launch_nothing() {
    let harness = Harness::new("update-consumer-cargo-refuse");
    seed_cargo_set(&harness);
    let files = [
        ("rs/a/Cargo.toml", CARGO_A),
        ("rs/b/Cargo.toml", CARGO_B),
        ("rs/a/Cargo.lock", "version = 4\n"),
        ("rs/b/Cargo.lock", "version = 4\n"),
    ];
    let (code, _, err) = harness.run(&["update", "crates:serde", "2.0.0", "--offline", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
    let (code_16, _, err_15) =
        harness.run(&["update", "crates:serde", "2.0.0", "--frozen", "--apply"]);
    assert_eq!(code_16, 1i32, "{err_15}");
    assert!(err_15.contains("frozen_locked"), "{err_15}");
    let (code_15, _, err_14) = harness.run(&["update", "crates", "2.0.0", "--apply"]);
    assert_eq!(code_15, 2i32, "{err_14}");
    let (code_14, _, err_13) = harness.run(&[
        "update",
        "crates:serde",
        "2.0.0",
        "--floor",
        "--reason",
        "x",
        "--apply",
    ]);
    assert_ne!(code_14, 0i32, "{err_13}");
    assert_unchanged(&harness, &files);
    harness.write_source(
        "MODULE.bazel",
        &CARGO_SET_MODULE.replace("//rs/a:Cargo.lock", "//rs/a:other.lock"),
    );
    let (code_13, _, err_12) = harness.run(&["update", "crates:serde", "2.0.0", "--apply"]);
    assert_eq!(code_13, 1i32, "{err_12}");
    assert!(err_12.contains("no widen performed"), "{err_12}");
    assert_unchanged(&harness, &files);
    assert!(harness.build_argv.borrow().is_empty());
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn consumer_cargo_set_offline_json_fails_before_widening() {
    let harness = Harness::new("update-consumer-cargo-offline-json");
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&[
        "update",
        "crates:serde",
        "2.0.0",
        "--offline",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("no widen performed"), "{err}");
    assert_eq!(read(&harness, "rs/a/Cargo.toml"), CARGO_A);
    assert!(harness.seen_env.borrow().is_empty());
    let events = json_events(&out);
    let errors = events_of_kind(&events, "error");
    assert_eq!(errors[0]["code"], serde_json::json!("offline_required"));
    let finished = events.last().expect("finished");
    assert_eq!(finished["exit_code"], 1i32);
    assert_eq!(finished["results_complete"], false);
}

#[test]
fn file_only_updates_work_offline_with_json_reports() {
    for (selector, version, path, before, after) in [
        (
            "bazel:.bazelversion",
            "9.3.0",
            ".bazelversion",
            "9.2.0\n",
            "9.3.0\n",
        ),
        (
            "github-actions:actions/checkout",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            ".github/workflows/ci.yml",
            "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@v1\n",
            "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        ),
    ] {
        let harness = Harness::new("update-file-offline");
        harness.write_source(path, before);
        let (code, out, err) = harness.run(&[
            "update",
            selector,
            version,
            "--offline",
            "--output=json",
            "--apply",
        ]);
        assert_eq!(code, 0i32, "{selector}: {out}{err}");
        assert_eq!(read(&harness, path), after);
        assert!(harness.seen_env.borrow().is_empty());
        let events = json_events(&out);
        let notices = events_of_kind(&events, "notice");
        assert!(
            notices.iter().any(|n| n["code"] == "update_widened"),
            "{out}"
        );
        assert_eq!(events.last().expect("finished")["exit_code"], 0i32);
    }
}

#[test]
fn consumer_cargo_set_refresh_failure_keeps_the_widen_and_check_reports_drift() {
    let mut harness = Harness::new("update-consumer-cargo-fail");
    harness.bazel_code = 3i32;
    seed_cargo_set(&harness);
    let (code, _, err) = harness.run(&["update", "crates:serde", "2.0.0"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("update drift"), "{err}");
    assert_unchanged(&harness, &[("rs/a/Cargo.toml", CARGO_A)]);
    assert!(harness.build_argv.borrow().is_empty());
    let (code_12, _, err_11) = harness.run(&["update", "crates:serde", "2.0.0", "--apply"]);
    assert_eq!(code_12, 1i32, "{err_11}");
    assert!(read(&harness, "rs/a/Cargo.toml").contains("2.0.0"));
    assert_eq!(read(&harness, "rs/b/Cargo.toml"), CARGO_B);
}

#[test]
fn consumer_cargo_set_launch_failure_keeps_the_widen() {
    let mut harness = Harness::new("update-consumer-cargo-launch-fail");
    harness.io_error = true;
    seed_cargo_set(&harness);
    let (code, _, err) = harness.run(&["update", "crates:serde", "2.0.0", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("update_failed"), "{err}");
    assert!(err.contains("widen kept"), "{err}");
    assert!(read(&harness, "rs/a/Cargo.toml").contains("2.0.0"));
    assert_eq!(read(&harness, "rs/b/Cargo.toml"), CARGO_B);
}

#[test]
fn consumer_cargo_set_signalled_refresh_keeps_the_widen() {
    let mut harness = Harness::new("update-consumer-cargo-signalled");
    harness.signalled = true;
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&[
        "update",
        "crates:serde",
        "2.0.0",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("signal"), "{err}");
    assert!(out.contains("update_widened"), "{out}");
    assert!(read(&harness, "rs/a/Cargo.toml").contains("2.0.0"));
}

#[test]
fn consumer_cargo_set_json_reports_widen_then_refresh() {
    let harness = Harness::new("update-consumer-cargo-json");
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&[
        "update",
        "crates:serde",
        "2.0.0",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let kinds = event_kinds(&events);
    assert_eq!(kinds[0], "command_started");
    assert_eq!(kinds[kinds.len() - 1], "command_finished");
    let notices = events_of_kind(&events, "notice");
    assert_eq!(notices.len(), 2, "{out}");
    assert_eq!(notices[0]["code"], serde_json::json!("update_widened"));
    assert_eq!(notices[1]["code"], serde_json::json!("update_set_success"));
    assert_eq!(err, "", "{err}");
}

#[test]
fn consumer_cargo_set_json_refresh_failure_reports_widen_then_error() {
    let mut harness = Harness::new("update-consumer-cargo-json-fail");
    harness.bazel_code = 2i32;
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&[
        "update",
        "crates:serde",
        "2.0.0",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("update_failed"), "{err}");
    let kinds_owned = event_kinds(&json_events(&out)).join(",");
    assert!(kinds_owned.contains("notice"), "{out}");
    assert!(kinds_owned.contains("error"), "{out}");
}

fn seed_maven_set(harness: &Harness) {
    harness.write_source("MODULE.bazel", MAVEN_MODULE);
    harness.write_source("third_party/maven_install.json", "{}\n");
}

#[test]
fn consumer_maven_set_edits_only_its_own_install_and_repins() {
    let harness = Harness::new("update-consumer-maven");
    seed_maven_set(&harness);
    let (code, out, err) = harness.run(&["update", "maven:junit:junit", "4.13.3", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("refreshed maven via `dx update maven`"),
        "{out}"
    );
    assert_eq!(
        read(&harness, "MODULE.bazel"),
        MAVEN_MODULE.replace("junit:junit:4.13.2", "junit:junit:4.13.3")
    );
    let runs = harness.build_argv.borrow();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(runs[0].iter().any(|arg| arg == "run"), "{:?}", runs[0]);
    assert!(
        runs[0].iter().any(|arg| arg == "@maven//:pin"),
        "{:?}",
        runs[0]
    );
    assert_eq!(*harness.seen_env.borrow(), vec![backend::maven_env(true)]);
}

#[test]
fn consumer_maven_set_refusals_write_nothing_and_launch_nothing() {
    let harness = Harness::new("update-consumer-maven-refuse");
    seed_maven_set(&harness);
    let files = [
        ("MODULE.bazel", MAVEN_MODULE),
        ("third_party/maven_install.json", "{}\n"),
    ];
    for (flag, want) in [
        ("--offline", "offline_required"),
        ("--frozen", "frozen_locked"),
    ] {
        let (code, _, err) =
            harness.run(&["update", "maven:junit:junit", "4.13.3", flag, "--apply"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains(want), "{err}");
    }
    assert_unchanged(&harness, &files);
    let module = MAVEN_MODULE.replace("//third_party:maven_install.json", "//:other.json");
    harness.write_source("MODULE.bazel", &module);
    let (code, _, err) = harness.run(&["update", "maven:junit:junit", "4.13.3", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("no widen performed"), "{err}");
    assert_unchanged(&harness, &[("MODULE.bazel", &module), files[1]]);
    assert!(harness.build_argv.borrow().is_empty());
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn consumer_maven_set_refresh_failure_keeps_the_widen() {
    let mut harness = Harness::new("update-consumer-maven-fail");
    harness.bazel_code = 3i32;
    seed_maven_set(&harness);
    let (code, _, err) = harness.run(&["update", "maven:junit:junit", "4.13.3", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("update_failed"), "{err}");
    assert!(read(&harness, "MODULE.bazel").contains("junit:junit:4.13.3"));
    assert_eq!(read(&harness, "third_party/maven_install.json"), "{}\n");
}

#[test]
fn consumer_maven_set_json_reports_widen_then_refresh() {
    let harness = Harness::new("update-consumer-maven-json");
    seed_maven_set(&harness);
    let (code, out, err) = harness.run(&[
        "update",
        "maven:junit:junit",
        "4.13.3",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let notices = events_of_kind(&events, "notice");
    assert_eq!(notices.len(), 2, "{out}");
    assert_eq!(notices[0]["code"], serde_json::json!("update_widened"));
    assert_eq!(notices[1]["code"], serde_json::json!("update_set_success"));
}

fn seed_npm_set(harness: &Harness, web_package: &str) {
    harness.write_source("MODULE.bazel", NPM_MODULE);
    harness.write_source("web/package.json", web_package);
    harness.write_source("jobs/package.json", NPM_PACKAGE);
    for dir in ["web", "jobs"] {
        harness.write_source(&format!("{dir}/pnpm-lock.yaml"), NPM_LOCK);
    }
}

#[test]
fn consumer_npm_set_widens_one_package_and_chains_a_selective_refresh() {
    let harness = Harness::new("update-consumer-npm");
    seed_npm_set(&harness, NPM_PACKAGE);
    let (code, out, err) = harness.run(&["update", "web:left-pad", "1.3.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("refreshed web:left-pad via `dx update web:left-pad`"),
        "{out}"
    );
    assert_eq!(
        read(&harness, "web/package.json"),
        NPM_PACKAGE.replace("1.0.0", "1.3.0")
    );
    assert_unchanged(
        &harness,
        &[
            ("jobs/package.json", NPM_PACKAGE),
            ("jobs/pnpm-lock.yaml", NPM_LOCK),
        ],
    );
    let runs = harness.build_argv.borrow();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(runs[0].iter().any(|arg| arg == "left-pad"), "{:?}", runs[0]);
}

#[test]
fn consumer_npm_set_minified_manifest_changes_only_the_dependency() {
    let harness = Harness::new("update-consumer-npm-minified");
    let minified = "{\"name\":\"app\",\"dependencies\":{\"left-pad\":\"1.0.0\",\"zod\":\"3.0.0\"}}";
    seed_npm_set(&harness, minified);
    let (code, out, err) = harness.run(&["update", "web:left-pad", "1.3.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        read(&harness, "web/package.json"),
        minified.replace("\"left-pad\":\"1.0.0\"", "\"left-pad\":\"1.3.0\"")
    );
}

#[test]
fn consumer_npm_set_refresh_failure_keeps_the_widen() {
    let mut harness = Harness::new("update-consumer-npm-fail");
    harness.bazel_code = 3i32;
    seed_npm_set(&harness, NPM_PACKAGE);
    let (code, _, err) = harness.run(&["update", "web:left-pad", "1.3.0", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("update_failed"), "{err}");
    assert!(read(&harness, "web/package.json").contains("1.3.0"));
    assert_eq!(read(&harness, "web/pnpm-lock.yaml"), NPM_LOCK);
}

#[test]
fn consumer_nuget_set_edits_paket_dependencies_only_and_names_the_follow_up() {
    let harness = Harness::new("update-consumer-nuget");
    harness.write_source(
        "MODULE.bazel",
        "nuget = use_extension(\"//csharp:extensions.bzl\", \"nuget\")\nnuget.lock(name = \"nuget\", lock = \"//dotnet:nuget.lock.json\")\n",
    );
    let files = [("dotnet/paket.lock", "NUGET\n")];
    harness.write_source("dotnet/paket.dependencies", PAKET_DEPS);
    for (rel, text) in files {
        harness.write_source(rel, text);
    }
    let (code, _, err) = harness.run(&[
        "update",
        "nuget:Newtonsoft.Json",
        "13.0.3",
        "--frozen",
        "--apply",
    ]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("frozen_locked"), "{err}");
    assert_unchanged(&harness, &[("dotnet/paket.dependencies", PAKET_DEPS)]);
    let (code_11, out, err_10) = harness.run(&[
        "update",
        "nuget:Newtonsoft.Json",
        "13.0.3",
        "--offline",
        "--apply",
    ]);
    assert_eq!(code_11, 0i32, "{out}{err_10}");
    assert!(
        out.contains("run `paket update` in dotnet, then `dx update nuget`"),
        "{out}"
    );
    assert!(!out.contains("refreshed"), "{out}");
    assert_eq!(
        read(&harness, "dotnet/paket.dependencies"),
        PAKET_DEPS.replace("12.0.1", "13.0.3")
    );
    assert_unchanged(&harness, &files);
    assert!(harness.build_argv.borrow().is_empty());
    assert!(harness.seen_env.borrow().is_empty());
}

fn go_harness(name: &str) -> Harness {
    let harness = Harness::new(name);
    for (rel, text) in GO_FILES {
        harness.write_source(rel, text);
    }
    harness
}

fn run_go(harness: &Harness, runner: &GoRunner, words: &[&str]) -> (i32, String, String) {
    let words_2: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
    let invocation = args::parse(&words_2).expect("parse");
    harness.execute_with(&invocation, runner)
}

#[test]
fn consumer_go_set_widens_require_and_refreshes_go_sum_in_a_scratch_dir() {
    let harness = go_harness("update-consumer-go");
    let runner = GoRunner::new(
        Some(0i32),
        &[
            ("go.sum", "new sums\n"),
            ("go.mod", &GO_MOD.replace("v0.6.0", "v0.7.0")),
        ],
    );
    let (code, out, err) = run_go(&harness, &runner, &GO_UPDATE);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("refreshed go via `dx update go`"), "{out}");
    assert_eq!(
        read(&harness, "third_party/go/go.mod"),
        GO_MOD.replace("v0.6.0", "v0.7.0")
    );
    assert_eq!(read(&harness, "third_party/go/go.sum"), "new sums\n");
    assert_unchanged(&harness, &[("tools/go.mod", GO_MOD), GO_FILES[0]]);
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    let launch = &launches[0];
    let argv = &launch.0;
    let cwd = &launch.1;
    let env = &launch.2;
    let at = argv.iter().position(|arg| arg == "-C").expect("-C");
    assert!(
        argv[..at]
            .iter()
            .any(|arg| arg == "@rules_dx//go/private/tools:go"),
        "{argv:?}"
    );
    assert_eq!(argv[at + 2..], ["mod", "download", "all"], "{argv:?}");
    let out_dir = PathBuf::from(&argv[at + 1]);
    assert!(out_dir.ends_with("out"));
    assert!(!out_dir.starts_with(&harness.workspace));
    assert_eq!(cwd, &harness.workspace);
    let env_2: BTreeMap<&str, &str> = env
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    assert_eq!(env_2["GOENV"], "off");
    assert_eq!(env_2["GOWORK"], "off");
    assert_eq!(env_2["GOTOOLCHAIN"], "local");
    let scratch = out_dir.parent().expect("scratch");
    for key in ["GOMODCACHE", "GOPATH", "GOCACHE"] {
        assert!(Path::new(env_2[key]).starts_with(scratch), "{key}");
    }
    assert!(!scratch.exists(), "scratch must be removed");
}

#[test]
fn consumer_go_set_json_reports_the_refresh() {
    let harness = go_harness("update-consumer-go-json");
    let runner = GoRunner::new(
        Some(0i32),
        &[
            ("go.sum", "new sums\n"),
            ("go.mod", &GO_MOD.replace("v0.6.0", "v0.7.0")),
        ],
    );
    let (code, out, err) = run_go(
        &harness,
        &runner,
        &[
            "update",
            "go:github.com/google/go-cmp",
            "v0.7.0",
            "--apply",
            "--output=json",
        ],
    );
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let kinds = event_kinds(&events);
    assert_eq!(
        kinds,
        ["command_started", "notice", "notice", "command_finished"],
        "{out}"
    );
    assert_eq!(read(&harness, "third_party/go/go.sum"), "new sums\n");
}

#[test]
fn consumer_go_set_refusals_write_nothing_and_launch_nothing() {
    for (name, flag, want) in [
        ("frozen", "--frozen", "frozen_locked"),
        ("offline", "--offline", "offline_required"),
    ] {
        let harness = go_harness(&format!("update-consumer-go-refuse-{name}"));
        let runner = GoRunner::new(Some(0i32), &[("go.sum", "new sums\n")]);
        let words = [
            "update",
            "go:github.com/google/go-cmp",
            "v0.7.0",
            "--apply",
            flag,
        ];
        let (code, out, err) = run_go(&harness, &runner, &words);
        assert_eq!(code, 1i32, "{name}: {out}{err}");
        assert!(format!("{out}{err}").contains(want), "{name}: {out}{err}");
        assert_unchanged(&harness, &GO_FILES);
        assert!(runner.launches.borrow().is_empty(), "{name}");
    }
}

#[test]
fn consumer_go_set_failed_refresh_keeps_the_widen_and_go_sum() {
    for (name, code, writes, want) in [
        (
            "exit",
            Some(1i32),
            vec![("go.sum", "new sums\n")],
            "updater exited 1",
        ),
        (
            "mod",
            Some(0i32),
            vec![("go.sum", "new sums\n"), ("go.mod", "module changed\n")],
            "go changed go.mod",
        ),
    ] {
        let harness = go_harness(&format!("update-consumer-go-fail-{name}"));
        let runner = GoRunner::new(code, &writes);
        let (status, out, err) = run_go(&harness, &runner, &GO_UPDATE);
        assert_eq!(status, 1i32, "{name}: {out}{err}");
        assert!(err.contains(want), "{name}: {err}");
        assert!(
            err.contains("widen kept in third_party/go/go.mod")
                && err.contains("`go mod tidy` in third_party/go, then `dx update go`"),
            "{name}: {err}"
        );
        assert!(!format!("{out}{err}").contains("and refreshed"), "{name}");
        assert_eq!(
            read(&harness, "third_party/go/go.mod"),
            GO_MOD.replace("v0.6.0", "v0.7.0")
        );
        assert_unchanged(
            &harness,
            &[("third_party/go/go.sum", GO_SUM), ("tools/go.mod", GO_MOD)],
        );
        let scratch = runner.scratch.borrow().clone().expect("launched");
        assert!(!scratch.exists(), "{name}: scratch must be removed");
    }
}

#[test]
fn consumer_go_set_json_reports_a_failed_refresh() {
    let harness = go_harness("update-consumer-go-json-fail");
    let runner = GoRunner::new(Some(1i32), &[]);
    let (code, out, _) = run_go(
        &harness,
        &runner,
        &[
            "update",
            "go:github.com/google/go-cmp",
            "v0.7.0",
            "--apply",
            "--output=json",
        ],
    );
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(
        event_kinds(&json_events(&out)),
        ["command_started", "notice", "error", "command_finished"],
        "{out}"
    );
    assert_unchanged(&harness, &[("third_party/go/go.sum", GO_SUM)]);
}

#[test]
fn undeclared_set_selectors_exit_two_and_list_valid_names() {
    let harness = Harness::new("update-consumer-builtin");
    harness.write_source("MODULE.bazel", CONSUMER_MODULE);
    let (code, _, err) = harness.run(&["update", "cargo:anyhow", "1.2.3", "--apply"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(
        err.contains("expected pypi-frontend, bazel, containers, github-actions"),
        "{err}"
    );
}

#[test]
fn unknown_set_without_module_bazel_writes_nothing() {
    let harness = Harness::new("update-unknown-no-module");
    harness.write_source("package.json", "{}\n");
    let (code, _, err) = harness.run(&["update", "npm:react", "1.0.0", "--apply"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("unknown dependency set \"npm\""), "{err}");
    assert_eq!(read(&harness, "package.json"), "{}\n");
}

#[test]
fn unreadable_and_non_utf8_manifests_fail_without_refresh() {
    for json in [false, true] {
        for invalid_utf8 in [false, true] {
            let harness = Harness::new("update-unreadable");
            if invalid_utf8 {
                dx_atomic_fs::write_atomic(&harness.workspace.join(".bazelversion"), &[0xffu8])
                    .expect("invalid bytes");
            }
            let output = if json {
                "--output=json"
            } else {
                "--output=text"
            };
            let (code, out, err) =
                harness.run(&["update", "bazel:.bazelversion", "9.3.0", output, "--apply"]);
            assert_eq!(code, 1i32, "{out}{err}");
            assert!(err.contains(if invalid_utf8 {
                "not valid UTF-8"
            } else {
                "cannot read"
            }));
            assert!(harness.seen_env.borrow().is_empty());
            if json {
                let events: Vec<serde_json::Value> = out
                    .lines()
                    .map(|line| serde_json::from_str(line).expect("event"))
                    .collect();
                assert_eq!(events[1]["code"], CODE_UPDATE_WIDEN_FAILED);
                assert_eq!(events.last().expect("finished")["exit_code"], 1i32);
            }
        }
    }
}

#[test]
fn unreadable_bazelversion_is_infra() {
    let harness = Harness::new("update-bazelversion-dir");
    fs::create_dir_all(harness.workspace.join(".bazelversion")).expect("directory");
    let (code, out, err) = harness.run(&[
        "update",
        "bazel:.bazelversion",
        "9.3.0",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 3i32, "{out}{err}");
    let events: Vec<serde_json::Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).expect("event"))
        .collect();
    assert_eq!(events.last().expect("finished")["exit_code"], 3i32);
}

#[test]
fn frozen_widen_needed_fails_before_any_manifest_write() {
    {
        let (selector, version, path, before) = (
            "dx_crates:demo",
            "1.2.3",
            HELLO_CARGO,
            "[dependencies]\ndemo = \"1\"\n",
        );
        let harness = Harness::new("update-frozen-widen");
        seed(&harness, path, before);
        let (code, out, err) = harness.run(&[
            "update",
            selector,
            version,
            "--frozen",
            "--output=json",
            "--apply",
        ]);
        assert_eq!(code, 1i32, "{selector}: {out}{err}");
        assert!(
            err.contains(&format!("dx: {CODE_FROZEN_LOCKED}: ")),
            "{selector}: {err}"
        );
        assert!(
            err.contains("no manifest changes performed"),
            "{selector}: {err}"
        );
        assert!(
            !err.contains("offline_required"),
            "{selector}: frozen stays independent: {err}"
        );
        assert_eq!(
            fs::read_to_string(harness.workspace.join(path)).expect("manifest"),
            before,
            "{selector}: frozen must not widen"
        );
        assert!(
            harness.seen_env.borrow().is_empty(),
            "{selector}: frozen launches nothing"
        );
        let events = json_events(&out);
        assert_eq!(event(&events, "error")["code"], CODE_FROZEN_LOCKED);
        let finished = events.last().expect("finished");
        assert_eq!(finished["event"], "command_finished");
        assert_eq!(finished["exit_code"], 1i32);
        assert_eq!(finished["results_complete"], false);
    }
}

#[test]
fn dry_run_rejects_bad_selector_and_version() {
    let harness = Harness::new("update-dryrun-bad-selector");
    let (code, _, err) = harness.run(&["update", "crates", "1.2.3"]);
    assert_eq!(code, 2i32, "{err}");
    let harness_2 = Harness::new("update-dryrun-bad-version");
    let (code_10, _, err_9) = harness_2.run(&["update", "dx_crates:anyhow", "nope!!!"]);
    assert_eq!(code_10, 2i32, "{err_9}");
}

#[test]
fn go_update_leaves_a_malformed_go_mod_unchanged() {
    let harness = Harness::new("update-go-malformed");
    let before = "module example.com/root\nrequire (\n\texample.com/demo v1.2.0 // v1.0.0\n";
    harness.write_source("third_party/go/go.mod", before);
    let (code, out, err) = harness.run(&[
        "update",
        "go:example.com/demo",
        "1.3.0",
        "--offline",
        "--apply",
    ]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert_eq!(
        fs::read_to_string(harness.workspace.join("third_party/go/go.mod")).expect("read"),
        before
    );
}

#[test]
fn live_bazel_file_only_has_no_refresh_launch() {
    let harness = Harness::new("update-live-bazel-fileonly");
    harness.write_source(".bazelversion", "9.2.0\n");
    let (code, out, err) = harness.run(&["update", "bazel:.bazelversion", "9.3.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("widened bazel:.bazelversion to 9.3.0"),
        "{out}"
    );
    assert!(out.contains("flag-diff"), "{out}");
    assert!(!out.contains("automatically"), "{out}");
    assert!(err.is_empty(), "{err}");
    assert!(
        harness.seen_env.borrow().is_empty(),
        "file-only chains nothing"
    );
}

#[test]
fn live_bazel_module_edits_one_literal_version_atomically() {
    let harness = Harness::new("update-live-bazel-module");
    let before = "module(name = 'demo')\n\n# bazel_dep(name = \"rules_cc\", version = \"0.0.1\")\nNOTE = \"bazel_dep(name = 'rules_cc', version = '0.0.2')\"\nbazel_dep(\n    version = '0.2.21',  # ) \" (\n    name = 'rules_cc',\n    repo_name = \"cc\",\n)\nbazel_dep(name = \"rules_rust\", version = V)\n";
    let after = before.replace("'0.2.21'", "'0.2.22'");
    harness.write_source("MODULE.bazel", before);
    let read = || fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
    let (code, _, err) = harness.run(&["update", "bazel:rules_cc", "0.2.22"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("update drift"), "{err}");
    assert_eq!(read(), before, "check must not write");
    let (code_9, out, err_8) = harness.run(&["update", "bazel:rules_cc", "0.2.22", "--apply"]);
    assert_eq!(code_9, 0i32, "{out}{err_8}");
    assert!(out.contains("widened bazel:rules_cc to 0.2.22"), "{out}");
    assert_eq!(read(), after);
    let (code_8, out_5, err_7) = harness.run(&["update", "bazel:rules_cc", "0.2.22", "--apply"]);
    assert_eq!(code_8, 0i32, "{out_5}{err_7}");
    assert_eq!(read(), after, "second run is a no-op");
    {
        let (selector, reason) = (
            "bazel:rules_rust",
            "bazel_dep \"rules_rust\" at line 10 has a computed version",
        );
        let (code_7, _, err_6) = harness.run(&["update", selector, "1.0.0", "--apply"]);
        assert_eq!(code_7, 1i32, "{err_6}");
        assert!(err_6.contains(reason), "{err_6}");
        assert_eq!(read(), after, "{selector} must not write");
    }
    harness.write_source(
        "MODULE.bazel",
        "bazel_dep(name = 'rules_cc', version = '0.2.21'\n",
    );
    let (code_6, _, err_5) = harness.run(&["update", "bazel:rules_cc", "0.2.22", "--apply"]);
    assert_eq!(code_6, 2i32, "{err_5}");
    assert!(
        err_5.contains("MODULE.bazel does not parse at line"),
        "{err_5}"
    );
    assert_eq!(read(), "bazel_dep(name = 'rules_cc', version = '0.2.21'\n");
}

#[test]
fn live_bazel_update_moves_the_floor_and_the_tested_override_together() {
    let harness = Harness::new("update-live-bazel-floor");
    harness.write_source("MODULE.bazel", SPLIT_MODULE);
    let read = || fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
    let (code, out, err) = harness.run(&["update", "bazel:rules_cc", "0.2.22", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(read(), SPLIT_MODULE.replace("0.2.21", "0.2.22"));
}

fn gha_commit_json() -> String {
    format!("{{\"sha\": \"{GHA_SHA}\", \"commit\": {{\"message\": \"v5\"}}}}")
}

fn gha_tag_offline_is_refused() {
    let harness = Harness::new("update-live-gha-tag");
    harness.write_source(
        ".github/workflows/ci.yml",
        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7\n",
    );
    let (code, _, err) = harness.run(&[
        "update",
        "github-actions:actions/checkout",
        "v5",
        "--offline",
        "--apply",
    ]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
}

fn gha_tag_resolves_and_widens_every_workflow() {
    let sha = GHA_SHA;
    let commit_json = gha_commit_json();
    let mut harness = Harness::new("update-live-gha-resolved");
    harness.write_source(
        ".github/workflows/ci.yml",
        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7\n      - uses: actions/cache@bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb # v6\n",
    );
    harness.write_source(
        ".github/workflows/reusable.yaml",
        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb # v6\n",
    );
    harness.write_source("commit.json", &commit_json);
    harness.edit_commit_json = Some(harness.workspace.join("commit.json").display().to_string());
    let (code, out, err) = harness.run(&[
        "update",
        "github-actions:actions/checkout",
        "v5",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(err, "", "{err}");
    let widened =
        fs::read_to_string(harness.workspace.join(".github/workflows/ci.yml")).expect("workflow");
    assert!(
        widened.contains(&format!("actions/checkout@{sha}")),
        "{widened}"
    );
    assert!(widened.contains("actions/cache@bbbb"), "{widened}");
    assert!(
        widened.contains(&format!("actions/checkout@{sha} # v5")),
        "{widened}"
    );
    let widened_yaml =
        fs::read_to_string(harness.workspace.join(".github/workflows/reusable.yaml"))
            .expect("workflow");
    assert!(
        widened_yaml.contains(&format!("actions/checkout@{sha}")),
        "{widened_yaml}"
    );
    let events = json_events(&out);
    assert!(
        events.iter().any(|event| event["code"] == "update_widened"),
        "{out}"
    );
    assert_eq!(events.last().expect("finished")["exit_code"], 0i32);
}

fn gha_tag_already_current_is_no_change() {
    let sha = GHA_SHA;
    let commit_json = gha_commit_json();
    let mut harness = Harness::new("update-live-gha-nochange");
    harness.write_source(
        ".github/workflows/ci.yml",
        &format!("jobs:\n  b:\n    steps:\n      - uses: actions/checkout@{sha} # v5\n"),
    );
    harness.write_source("commit.json", &commit_json);
    harness.edit_commit_json = Some(harness.workspace.join("commit.json").display().to_string());
    let (code, out, err) = harness.run(&[
        "update",
        "github-actions:actions/checkout",
        "v5",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(err, "", "{err}");
    assert_eq!(
        fs::read_to_string(harness.workspace.join(".github/workflows/ci.yml")).expect("workflow"),
        format!("jobs:\n  b:\n    steps:\n      - uses: actions/checkout@{sha} # v5\n")
    );
    let events = json_events(&out);
    assert!(
        events
            .iter()
            .any(|event| event["code"] == "update_no_change"),
        "{out}"
    );
    assert_eq!(events.last().expect("finished")["exit_code"], 0i32);

    let (code_5, out_4, err_4) =
        harness.run(&["update", "github-actions:actions/checkout", "v5", "--apply"]);
    assert_eq!(code_5, 0i32, "{out_4}{err_4}");
    assert!(out_4.contains("no-change"), "{out_4}");
    assert!(err_4.is_empty(), "{err_4}");
}

fn gha_tag_failed_lookup_does_not_widen() {
    for (name, body) in [
        ("missing-file", None),
        ("invalid-json", Some("not json")),
        ("upstream-error", Some("{\"message\": \"Not Found\"}")),
        ("missing-sha", Some("{\"commit\": {}}")),
        ("invalid-sha", Some("{\"sha\": \"v5\"}")),
    ] {
        let mut harness = Harness::new(&format!("update-live-gha-fail-{name}"));
        harness.write_source(
            ".github/workflows/ci.yml",
            "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7\n",
        );
        match body {
            Some(body_inner) => {
                harness.write_source("commit.json", body_inner);
                harness.edit_commit_json =
                    Some(harness.workspace.join("commit.json").display().to_string());
            }
            None => {
                harness.edit_commit_json =
                    Some(harness.workspace.join("absent.json").display().to_string());
            }
        }
        let (code, out, err) =
            harness.run(&["update", "github-actions:actions/checkout", "v5", "--apply"]);
        assert_eq!(code, 1i32, "{name}: {out}{err}");
        assert!(err.contains("update_widen_failed"), "{name}: {err}");
        assert_eq!(
            fs::read_to_string(harness.workspace.join(".github/workflows/ci.yml"))
                .expect("workflow"),
            "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7\n",
            "{name}: failed lookup must not widen"
        );
    }
}

#[test]
fn live_github_tag_resolution_matrix() {
    gha_tag_offline_is_refused();
    gha_tag_resolves_and_widens_every_workflow();
    gha_tag_already_current_is_no_change();
    gha_tag_failed_lookup_does_not_widen();
}

#[test]
fn live_github_actions_widens_every_workflow_that_pins_the_action() {
    let harness = Harness::new("update-live-gha-every");
    let sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    for name in ["ci.yml", "reusable.yaml"] {
        harness.write_source(
            &format!(".github/workflows/{name}"),
            "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7\n      - uses: actions/cache@bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb # v6\n",
        );
    }
    harness.write_source(
        ".github/workflows/update.yml",
        "jobs:\n  b:\n    steps:\n      - uses: bazel-contrib/setup-bazel@c5acdfb288317d0b5c0bbd7a396a3dc868bb0f86 # v0.19.0\n",
    );
    harness.write_source(".github/workflows/README.md", "not a workflow\n");
    let (code, out, err) =
        harness.run(&["update", "github-actions:actions/checkout", sha, "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(err.is_empty(), "{err}");
    assert!(
        out.contains(
            "widened github-actions:actions/checkout to aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa in \
             .github/workflows/ci.yml, .github/workflows/reusable.yaml"
        ),
        "{out}"
    );
    for name in ["ci.yml", "reusable.yaml"] {
        let widened =
            fs::read_to_string(harness.workspace.join(format!(".github/workflows/{name}")))
                .expect("workflow");
        assert!(
            widened.contains(&format!("actions/checkout@{sha} # v7")),
            "{widened}"
        );
        assert!(widened.contains("actions/cache@bbbb"), "{widened}");
    }
    let untouched = fs::read_to_string(harness.workspace.join(".github/workflows/update.yml"))
        .expect("workflow");
    assert!(untouched.contains("setup-bazel"), "{untouched}");
}

#[test]
fn live_github_actions_fails_closed_and_writes_no_workflow() {
    let sha = "cccccccccccccccccccccccccccccccccccccccc";
    let cases = [
        (
            "ambiguous",
            vec![(
                "ci.yml",
                vec![
                    "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@1111111111111111111111111111111111111111\n",
                    "      - uses: actions/checkout@2222222222222222222222222222222222222222\n",
                ],
            )],
            "ambiguous requirement",
        ),
        (
            "unpinned",
            vec![(
                "ci.yml",
                vec![
                    "jobs:\n  b:\n    steps:\n      - uses: bazel-contrib/setup-bazel@cccccccccccccccccccccccccccccccccccccccc # v0.19.0\n",
                ],
            )],
            "no declared requirement",
        ),
        (
            "malformed",
            vec![
                (
                    "a.yml",
                    vec![
                        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@1111111111111111111111111111111111111111\n",
                    ],
                ),
                ("b.yml", vec!["jobs: [\n"]),
            ],
            "not valid YAML",
        ),
        (
            "aliased",
            vec![
                (
                    "a.yml",
                    vec![
                        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@1111111111111111111111111111111111111111\n",
                    ],
                ),
                (
                    "b.yml",
                    vec!["x: &s\n  - uses: actions/checkout@v1\njobs:\n  b:\n    steps: *s\n"],
                ),
            ],
            "aliases or merge keys",
        ),
        (
            "no-workflows",
            vec![("README.md", vec!["not a workflow\n"])],
            "no declared requirement",
        ),
    ];
    for (name, workflows, expected) in cases {
        let harness = Harness::new(&format!("update-live-gha-{name}"));
        for workflow in &workflows {
            harness.write_source(
                &format!(".github/workflows/{}", workflow.0),
                &workflow.1.concat(),
            );
        }
        let (code, _, err) =
            harness.run(&["update", "github-actions:actions/checkout", sha, "--apply"]);
        assert_eq!(code, 1i32, "{name}: {err}");
        assert!(err.contains("update_widen_failed"), "{name}: {err}");
        assert!(err.contains(expected), "{name}: {err}");
        assert!(err.contains(".github/workflows"), "{name}: {err}");
        for workflow in &workflows {
            let text = fs::read_to_string(
                harness
                    .workspace
                    .join(format!(".github/workflows/{}", workflow.0)),
            )
            .expect("workflow");
            assert_eq!(&text, &workflow.1.concat(), "{name} must widen nothing");
        }
    }
    let missing = Harness::new("update-live-gha-missing-dir");
    missing.write_source(".bazelversion", "9.2.0\n");
    let (code, _, err) =
        missing.run(&["update", "github-actions:actions/checkout", sha, "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("cannot list .github/workflows"), "{err}");
}

#[test]
fn live_json_emits_planned_or_widened_and_finished() {
    let harness = Harness::new("update-live-json");
    harness.write_source(".bazelversion", "9.2.0\n");
    let (code, out, err) = harness.run(&[
        "update",
        "bazel:.bazelversion",
        "9.3.0",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let kinds = event_kinds(&events);
    assert_eq!(kinds[0], "command_started");
    assert_eq!(kinds[kinds.len() - 1], "command_finished");
    assert!(kinds.contains(&"notice"));
    assert_eq!(
        events.last().expect("finished")["exit_code"],
        serde_json::json!(0i32)
    );
    assert_eq!(err, "", "{err}");
    assert_eq!(
        fs::read_to_string(harness.workspace.join(".bazelversion")).expect("read"),
        "9.3.0\n"
    );
}

fn current_pins() -> Vec<(&'static str, &'static str, &'static str, String)> {
    vec![
        (
            "bazel:rules_cc",
            "0.2.22",
            "MODULE.bazel",
            "bazel_dep(name = \"rules_cc\", version = \"0.2.22\")\n".to_owned(),
        ),
        (
            "dx_crates:anyhow",
            "1.2.3",
            HELLO_CARGO,
            "[dependencies]\nanyhow = \"1.2.3\"\n".to_owned(),
        ),
        (
            "github-actions:actions/checkout",
            GHA_SHA,
            ".github/workflows/ci.yml",
            format!("jobs:\n  b:\n    steps:\n      - uses: actions/checkout@{GHA_SHA} # v5\n"),
        ),
    ]
}

#[test]
fn unchanged_version_reports_no_change_for_every_set() {
    for (selector, version, path, text) in current_pins() {
        let harness = Harness::new("update-no-change-every-set");
        seed(&harness, path, &text);
        let (code, out, err) = harness.run(&["update", selector, version, "--apply"]);
        assert_eq!(code, 0i32, "{selector}: {out}{err}");
        assert!(out.contains("no-change"), "{selector}: {out}");
        assert!(err.is_empty(), "{selector}: {err}");
        let (code_4, out_3, err_3) =
            harness.run(&["update", selector, version, "--output=json", "--apply"]);
        assert_eq!(code_4, 0i32, "{selector}: {out_3}{err_3}");
        let events = json_events(&out_3);
        assert_eq!(
            event(&events, "notice")["code"],
            "update_no_change",
            "{out_3}"
        );
        assert_eq!(events.last().expect("finished")["exit_code"], 0i32);
        assert_eq!(
            fs::read_to_string(harness.workspace.join(path)).expect("manifest"),
            text,
            "{selector}: no-change writes nothing"
        );
        assert!(
            harness.seen_env.borrow().is_empty(),
            "{selector}: no-change refreshes nothing"
        );
    }
}

#[test]
fn unchanged_version_check_reports_no_change_like_apply() {
    for (selector, version, path, text) in current_pins() {
        let harness = Harness::new("update-no-change-check");
        seed(&harness, path, &text);
        let (code, out, err) = harness.run(&["update", selector, version]);
        assert_eq!(code, 0i32, "{selector}: {out}{err}");
        assert!(out.contains("no-change"), "{selector}: {out}");
        assert!(err.is_empty(), "{selector}: {err}");
        let (code_3, out_2, err_2) = harness.run(&["update", selector, version, "--output=json"]);
        assert_eq!(code_3, 0i32, "{selector}: {out_2}{err_2}");
        let events = json_events(&out_2);
        assert_eq!(
            event(&events, "notice")["code"],
            "update_no_change",
            "{out_2}"
        );
        assert_eq!(events.last().expect("finished")["exit_code"], 0i32);
        assert!(
            harness.seen_env.borrow().is_empty(),
            "{selector}: check refreshes nothing"
        );
    }
}

#[test]
fn unchanged_version_under_frozen_and_offline_exits_zero() {
    for flag in ["--frozen", "--offline"] {
        for (selector, version, path, text) in current_pins() {
            let harness = Harness::new("update-no-change-gated");
            seed(&harness, path, &text);
            let (code, out, err) = harness.run(&[
                "update",
                selector,
                version,
                flag,
                "--output=json",
                "--apply",
            ]);
            assert_eq!(code, 0i32, "{selector} {flag}: {out}{err}");
            let events = json_events(&out);
            assert_eq!(
                event(&events, "notice")["code"],
                "update_no_change",
                "{out}"
            );
            assert_eq!(
                fs::read_to_string(harness.workspace.join(path)).expect("manifest"),
                text
            );
            assert!(harness.seen_env.borrow().is_empty(), "{selector} {flag}");
        }
    }
}

#[test]
fn github_actions_writes_only_changed_workflows() {
    let harness = Harness::new("update-gha-only-changed");
    let pinned =
        format!("jobs:\n  b:\n    steps:\n      - uses: actions/checkout@{GHA_SHA} # v5\n");
    harness.write_source(
        ".github/workflows/a.yml",
        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v4\n",
    );
    harness.write_source(".github/workflows/b.yml", &pinned);
    let (code, out, err) = harness.run(&[
        "update",
        "github-actions:actions/checkout",
        GHA_SHA,
        "--apply",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains(&format!(
            "widened github-actions:actions/checkout to {GHA_SHA} in .github/workflows/a.yml"
        )),
        "{out}"
    );
    assert!(!out.contains("b.yml"), "{out}");
    assert!(
        fs::read_to_string(harness.workspace.join(".github/workflows/a.yml"))
            .expect("workflow")
            .contains(GHA_SHA)
    );
    assert_eq!(
        fs::read_to_string(harness.workspace.join(".github/workflows/b.yml")).expect("workflow"),
        pinned
    );
}

fn read(harness: &Harness, path: &str) -> String {
    fs::read_to_string(harness.workspace.join(path)).expect("manifest")
}

#[test]
fn cargo_check_mode_reports_drift_across_manifests() {
    let harness = Harness::new("update-cargo-check-manifests");
    seed_cargo(&harness, &CARGO_TREE);
    let (code, _, err) = harness.run(&["update", "dx_crates:anyhow", "1.2.3"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains(
            "needs widening to 1.2.3 in cli/a/Cargo.toml, rust/tests/fixtures/hello/Cargo.toml"
        ),
        "{err}"
    );
    for (path, text) in CARGO_TREE {
        assert_eq!(read(&harness, path), text, "check must not write {path}");
    }
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn cargo_without_a_declared_hub_is_an_unknown_set() {
    let harness = Harness::new("update-cargo-no-module");
    harness.write_source(HELLO_CARGO, "[dependencies]\nanyhow = \"1\"\n");
    let (code, _, err) = harness.run(&["update", "dx_crates:anyhow", "1.2.3", "--apply"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(
        err.contains("unknown dependency set \"dx_crates\""),
        "{err}"
    );
    assert_eq!(
        read(&harness, HELLO_CARGO),
        "[dependencies]\nanyhow = \"1\"\n"
    );
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn cargo_path_dependency_in_one_manifest_fails_closed_writing_nothing() {
    let harness = Harness::new("update-cargo-path-dep");
    let tree = [
        CARGO_TREE[0],
        (
            "cli/b/Cargo.toml",
            "[dependencies]\nanyhow = { path = \"../anyhow\" }\n",
        ),
    ];
    seed_cargo(&harness, &tree);
    let (code, _, err) = harness.run(&["update", "dx_crates:anyhow", "1.2.3", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("unsupported manifest shape in cli/b/Cargo.toml"),
        "{err}"
    );
    for (path, text) in tree {
        assert_eq!(read(&harness, path), text, "{path}");
    }
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn default_check_json_reports_drift_without_writing() {
    let harness = Harness::new("update-default-json");
    harness.write_source(".bazelversion", "9.2.0\n");
    let (code, out, err) =
        harness.run(&["update", "bazel:.bazelversion", "9.3.0", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("update_widen_failed"), "{err}");
    assert_eq!(
        fs::read_to_string(harness.workspace.join(".bazelversion")).expect("read"),
        "9.2.0\n",
        "check must not write"
    );
    let events = json_events(&out);
    assert_eq!(event(&events, "error")["code"], CODE_UPDATE_WIDEN_FAILED);
    assert_eq!(
        events.last().expect("finished")["exit_code"],
        serde_json::json!(1i32)
    );
    let (code_2, _, _) = harness.run(&[
        "update",
        "bazel:.bazelversion",
        "9.3.0",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code_2, 0i32);
    assert_eq!(
        fs::read_to_string(harness.workspace.join(".bazelversion")).expect("read"),
        "9.3.0\n"
    );
}
