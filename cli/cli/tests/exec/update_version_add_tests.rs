use super::test_support::Harness;
use dx_error::code::ErrorCode;
use dx_plan::args;
use dx_testing::cli;
use std::fs;
use std::io::ErrorKind;

const CARGO_PATH: &str = "rust/tests/fixtures/hello/Cargo.toml";
const CARGO_HUB: &str = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"dx_crates\", cargo_lock = \"//rust/tests/fixtures/hello:Cargo.lock\", cargo_toml = \"//rust/tests/fixtures/hello:Cargo.toml\")\n";
const CARGO_A: &str =
    "[package]\nname = \"a\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1\"\n";
const CARGO_B: &str =
    "[package]\nname = \"b\"\nversion = \"0.1.0\"\n\n[dependencies]\nanyhow = \"1\"\n";
const CARGO_SET_MODULE: &str = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//rs/a:Cargo.lock\", cargo_toml = \"//rs/a:Cargo.toml\")\ncrate.from_cargo(name = \"tools\", cargo_lock = \"//rs/b:Cargo.lock\", cargo_toml = \"//rs/b:Cargo.toml\")\nuse_repo(crate, \"crates\", \"tools\")\n";
const MAVEN_MODULE: &str = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.from_toml(name = \"maven_tools\", libs_versions_toml = \"//third_party:gradle/libs.versions.toml\")\nmaven.install(\n    name = \"maven_tools\",\n    lock_file = \"//third_party:maven_install.json\",\n)\nuse_repo(maven, \"maven_tools\")\n";
const MAVEN_CATALOG: &str =
    "[libraries]\njunit = { module = \"junit:junit\", version = \"4.12\" }\n";
const MAVEN_LOCK: &str = "{\"__INPUT_ARTIFACTS_HASH\":1,\"__RESOLVED_ARTIFACTS_HASH\":2}\n";
const PACKAGES_PROPS: &str = "<Project>\n  <ItemGroup>\n    <PackageVersion Include=\"Newtonsoft.Json\" Version=\"12.0.1\" />\n  </ItemGroup>\n</Project>\n";
const NPM_SET_MODULE: &str = "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"web\", pnpm_lock = \"//web:pnpm-lock.yaml\")\nnpm.npm_translate_lock(name = \"jobs\", pnpm_lock = \"//jobs:pnpm-lock.yaml\")\n";
const PACKAGE_JSON: &str = "{\n  \"name\": \"app\",\n  \"version\": \"1.0.0\"\n}\n";

fn seed(harness: &Harness, path: &str, text: &str) {
    harness.write_source(path, text);
    if path == CARGO_PATH {
        harness.write_source("MODULE.bazel", CARGO_HUB);
    }
}

fn read(harness: &Harness, path: &str) -> String {
    fs::read_to_string(harness.workspace.join(path)).expect("manifest")
}

#[test]
fn check_mode_reports_pending_add_without_writing() {
    let harness = Harness::new("update-add-check");
    let before = "[dependencies]\nanyhow = \"1\"\n";
    seed(&harness, CARGO_PATH, before);
    let (code, out, err) = harness.run(&["add", "dx_crates:serde", "1.0.200"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        err,
        format!(
            "dx: package_edit_failed: add pending: dx_crates:serde 1.0.200 is not declared in {CARGO_PATH}\n{}\nnext: run `dx add dx_crates:serde 1.0.200 --apply`.\n",
            ErrorCode::PackageEditFailed.explanation()
        )
    );
    assert_eq!(read(&harness, CARGO_PATH), before);
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn unsupported_selectors_do_not_write() {
    let mut harness = Harness::new("update-add-unsupported");
    harness.write_source(".bazelversion", "9.2.0\n");
    harness.write_source(
        "commit.json",
        "{\"sha\": \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\", \"commit\": {\"message\": \"v4\"}}",
    );
    harness.edit_commit_json = Some(harness.workspace.join("commit.json").display().to_string());
    let (code, _, err) =
        harness.run(&["update", "github-actions:actions/checkout", "v4", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    let (code_5, _, err_5) = harness.run(&["update", "bazel", "1.2.3", "--apply"]);
    assert_eq!(code_5, 2i32, "{err_5}");
    assert_eq!(
        err_5.lines().next(),
        Some(
            "dx: give one package, not a whole set: \"bazel\" selects the set; use `bazel:<package>`"
        ),
        "{err_5}"
    );
    assert_eq!(read(&harness, ".bazelversion"), "9.2.0\n");
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn configured_uv_set_adds_a_requirement_before_the_refresh() {
    let harness = Harness::new("update-add-consumer-uv");
    harness.write_source(
        "MODULE.bazel",
        "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi\", pyproject = \"//apps/frontend:pyproject.toml\", lock = \"//apps/frontend:uv.lock\")\n",
    );
    let pyproject = "[project]\nname = \"frontend\"\nversion = \"0.1.0\"\n";
    harness.write_source("apps/frontend/pyproject.toml", pyproject);
    let (code, _, err) = harness.run(&["add", "pypi-frontend:anyio", "4.1.0", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(
        read(&harness, "apps/frontend/pyproject.toml"),
        format!("{pyproject}dependencies = [\"anyio>=4.1.0\"]\n"),
        "{err}"
    );
}

#[test]
fn json_add_exits_with_the_stdout_code_when_the_start_event_cannot_land() {
    let harness = Harness::new("update-add-start-broken");
    seed(&harness, CARGO_PATH, "[dependencies]\nanyhow = \"1\"\n");
    let parsed = args::parse(&cli::strings(&[
        "add",
        "dx_crates:serde",
        "1.0.200",
        "--apply",
        "--output=json",
    ]))
    .expect("parse");
    let inv = args::apply_here(&parsed, &harness.workspace, &harness.cwd).expect("workspace");
    let runner = harness.runner();
    let mut err = Vec::new();
    assert_eq!(
        harness.run_streams(
            &inv,
            &runner,
            &mut dx_test_scratch::FailingWriter(ErrorKind::BrokenPipe),
            &mut err
        ),
        dx_process::broken_pipe_code()
    );
    assert_eq!(
        read(&harness, CARGO_PATH),
        "[dependencies]\nanyhow = \"1\"\n"
    );
}

#[cfg(unix)]
#[test]
fn apply_refuses_a_manifest_linking_outside_the_workspace() {
    let harness = Harness::new("update-add-link-out");
    harness.write_source("MODULE.bazel", CARGO_HUB);
    let before = "[dependencies]\nanyhow = \"1\"\n";
    let outside = harness
        .workspace
        .parent()
        .expect("parent")
        .join("outside-add.toml");
    fs::write(&outside, before).expect("outside");
    let at = harness.workspace.join(CARGO_PATH);
    fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
    std::os::unix::fs::symlink(&outside, &at).expect("link");
    let (code, out, err) = harness.run(&["add", "dx_crates:serde", "1.0.200", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let message = format!(
        "cannot refresh dx_crates:serde: dependency set \"dx_crates\" path {CARGO_PATH} leaves the workspace (declared in MODULE.bazel) (no add performed)"
    );
    assert_eq!(
        cli::stderr_diagnostics(&err),
        vec![("package_edit_failed", message.as_str())]
    );
    assert_eq!(cli::next_steps(&err).len(), 1usize, "{err}");
    assert_eq!(fs::read_to_string(&outside).expect("outside"), before);
}

fn seed_cargo_set(harness: &Harness) {
    harness.write_source("MODULE.bazel", CARGO_SET_MODULE);
    harness.write_source("rs/a/Cargo.toml", CARGO_A);
    harness.write_source("rs/b/Cargo.toml", CARGO_B);
    harness.write_source("rs/a/Cargo.lock", "version = 4\n");
    harness.write_source("rs/b/Cargo.lock", "version = 4\n");
}

fn assert_unchanged(harness: &Harness, files: &[(&str, &str)]) {
    for &(rel, text) in files {
        assert_eq!(read(harness, rel), text, "{rel}");
    }
}

#[test]
fn configured_cargo_set_adds_to_its_own_manifest_and_repins() {
    let harness = Harness::new("update-add-consumer-cargo");
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&["add", "crates:anyhow", "1.0.0"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        err,
        format!(
            "dx: package_edit_failed: add pending: crates:anyhow 1.0.0 is not declared in rs/a/Cargo.toml\n{}\nnext: run `dx add crates:anyhow 1.0.0 --apply`.\n",
            ErrorCode::PackageEditFailed.explanation()
        )
    );
    assert_unchanged(
        &harness,
        &[("rs/a/Cargo.toml", CARGO_A), ("rs/b/Cargo.toml", CARGO_B)],
    );
    assert!(harness.build_argv.borrow().is_empty());
    let (code_4, out_3, err_4) = harness.run(&["add", "crates:anyhow", "1.0.0", "--apply"]);
    assert_eq!(code_4, 0i32, "{out_3}{err_4}");
    assert_eq!(
        out_3,
        "added crates:anyhow at 1.0.0 to rs/a/Cargo.toml and refreshed crates via `cargo update --workspace` automatically (resolver-owned)\n"
    );
    assert_eq!(
        read(&harness, "rs/a/Cargo.toml"),
        CARGO_A.replace("[dependencies]\n", "[dependencies]\nanyhow = \"1.0.0\"\n")
    );
    assert_unchanged(
        &harness,
        &[
            ("rs/b/Cargo.toml", CARGO_B),
            ("rs/a/Cargo.lock", "version = 4\n"),
            ("rs/b/Cargo.lock", "version = 4\n"),
        ],
    );
    assert_eq!(harness.build_argv.borrow().len(), 1);
    let (code_3, _, err_3) = harness.run(&["add", "crates:serde", "--apply"]);
    assert_eq!(code_3, 1i32, "{err_3}");
    assert!(err_3.contains("already"), "{err_3}");
}

#[test]
fn configured_cargo_set_add_refusals_write_nothing_and_launch_nothing() {
    let harness = Harness::new("update-add-consumer-cargo-refuse");
    seed_cargo_set(&harness);
    let files = [("rs/a/Cargo.toml", CARGO_A), ("rs/b/Cargo.toml", CARGO_B)];
    let (code, _, err) = harness.run(&["add", "crates:anyhow", "1.0.0", "--offline", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert_unchanged(&harness, &files);
    assert!(harness.build_argv.borrow().is_empty());
}

#[test]
fn configured_maven_set_adds_to_its_own_catalog_only() {
    let harness = Harness::new("update-add-consumer-maven");
    harness.write_source("MODULE.bazel", MAVEN_MODULE);
    harness.write_source("third_party/gradle/libs.versions.toml", MAVEN_CATALOG);
    harness.write_source("third_party/maven_install.json", MAVEN_LOCK);
    let (code, out, err) =
        harness.run(&["add", "maven_tools:com.example:demo", "1.2.3", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        read(&harness, "third_party/gradle/libs.versions.toml"),
        MAVEN_CATALOG.replace(
            "junit =",
            "demo = { module = \"com.example:demo\", version = \"1.2.3\" }\njunit ="
        )
    );
    assert_unchanged(
        &harness,
        &[
            ("MODULE.bazel", MAVEN_MODULE),
            ("third_party/maven_install.json", MAVEN_LOCK),
        ],
    );
    let runs = harness.build_argv.borrow();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(
        runs[0].iter().any(|arg| arg == "@maven_tools//:pin"),
        "{:?}",
        runs[0]
    );
}

fn seed_nuget_set(harness: &Harness) {
    harness.write_source(
        "MODULE.bazel",
        "nuget = use_extension(\"//csharp:extensions.bzl\", \"nuget\")\nnuget.lock(name = \"nuget\", lock = \"//dotnet:nuget.lock.json\")\n",
    );
    harness.write_source("dotnet/Directory.Packages.props", PACKAGES_PROPS);
    harness.write_source("dotnet/nuget.lock.json", "{}\n");
}

#[test]
fn configured_nuget_set_adds_and_refreshes_its_lock() {
    let harness = Harness::new("update-add-consumer-nuget");
    seed_nuget_set(&harness);
    let (code, out, err) = harness.run(&["add", "nuget:Serilog", "3.0.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        out,
        "added nuget:Serilog at 3.0.0 to dotnet/Directory.Packages.props and refreshed nuget via `dx update --apply nuget` automatically (resolver-owned)\n"
    );
    assert_eq!(
        read(&harness, "dotnet/Directory.Packages.props"),
        PACKAGES_PROPS.replace(
            "  </ItemGroup>\n",
            "    <PackageVersion Include=\"Serilog\" Version=\"3.0.0\" />\n  </ItemGroup>\n"
        )
    );
    assert_eq!(harness.build_argv.borrow().len(), 1);
}

#[test]
fn configured_nuget_set_add_refuses_offline_and_writes_nothing() {
    let harness = Harness::new("update-add-consumer-nuget-offline");
    seed_nuget_set(&harness);
    let (code, _, err) = harness.run(&["add", "nuget:Serilog", "3.0.0", "--offline", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert_unchanged(
        &harness,
        &[
            ("dotnet/Directory.Packages.props", PACKAGES_PROPS),
            ("dotnet/nuget.lock.json", "{}\n"),
        ],
    );
    assert!(harness.build_argv.borrow().is_empty());
}

#[test]
fn configured_npm_set_adds_to_its_own_package_json() {
    let harness = Harness::new("update-add-consumer-npm");
    harness.write_source("MODULE.bazel", NPM_SET_MODULE);
    for dir in ["web", "jobs"] {
        harness.write_source(&format!("{dir}/package.json"), PACKAGE_JSON);
        harness.write_source(&format!("{dir}/pnpm-lock.yaml"), "lockfileVersion: '9.0'\n");
    }
    let (code, out, err) = harness.run(&["add", "web:left-pad", "1.3.0"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        err,
        format!(
            "dx: package_edit_failed: add pending: web:left-pad 1.3.0 is not declared in web/package.json\n{}\nnext: run `dx add web:left-pad 1.3.0 --apply`.\n",
            ErrorCode::PackageEditFailed.explanation()
        )
    );
    assert_unchanged(&harness, &[("web/package.json", PACKAGE_JSON)]);
    let (code_2, out_2, err_2) = harness.run(&["add", "web:left-pad", "1.3.0", "--apply"]);
    assert_eq!(code_2, 0i32, "{out_2}{err_2}");
    assert_eq!(
        read(&harness, "web/package.json"),
        "{\n  \"name\": \"app\",\n  \"version\": \"1.0.0\",\n  \"dependencies\": {\n    \"left-pad\": \"1.3.0\"\n  }\n}\n"
    );
    assert_unchanged(
        &harness,
        &[
            ("jobs/package.json", PACKAGE_JSON),
            ("jobs/pnpm-lock.yaml", "lockfileVersion: '9.0'\n"),
            ("web/pnpm-lock.yaml", "lockfileVersion: '9.0'\n"),
        ],
    );
    let runs = harness.build_argv.borrow();
    assert_eq!(runs.len(), 1, "{runs:?}");
    let web = harness.workspace.join("web").display().to_string();
    let pnpm = runs[0]
        .iter()
        .position(|arg| arg == "@rules_dx//javascript/private/tools/pnpm:pnpm")
        .unwrap_or_else(|| panic!("{:?}", runs[0]));
    assert_eq!(
        runs[0][pnpm..],
        [
            "@rules_dx//javascript/private/tools/pnpm:pnpm",
            "--",
            "--node_options=--use-system-ca",
            "--dir",
            web.as_str(),
            "update",
            "left-pad",
            "--lockfile-only",
            "--no-save"
        ]
    );
}

#[test]
fn configured_go_set_add_check_names_its_go_mod() {
    let harness = Harness::new("update-add-consumer-go");
    let go_mod = "module example.com/m\n\ngo 1.22\n\nrequire github.com/google/go-cmp v0.6.0\n";
    harness.write_source("third_party/go/go.mod", go_mod);
    harness.write_source(
        "MODULE.bazel",
        "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//third_party/go:go.mod\")\n",
    );
    let (code, _, err) = harness.run(&["add", "go:github.com/pkg/errors", "0.9.1"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(
        err,
        format!(
            "dx: package_edit_failed: add pending: go:github.com/pkg/errors 0.9.1 is not declared in third_party/go/go.mod\n{}\nnext: run `dx add go:github.com/pkg/errors 0.9.1 --apply`.\n",
            ErrorCode::PackageEditFailed.explanation()
        )
    );
    assert_unchanged(&harness, &[("third_party/go/go.mod", go_mod)]);
}

#[test]
fn configured_ruby_set_adds_a_gem_line() {
    let harness = Harness::new("update-add-consumer-unsupported");
    harness.write_source(
        "MODULE.bazel",
        "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"other\", lock = \"//:ruby.lock.json\")\n",
    );
    harness.write_source("Gemfile", "source \"https://rubygems.org\"\n");
    let (code, _, err) = harness.run(&["add", "other:thing", "1.0.0", "--apply"]);
    assert_eq!(code, 0i32, "{err}");
    assert_eq!(
        read(&harness, "Gemfile"),
        "source \"https://rubygems.org\"\ngem \"thing\", \"~> 1.0\"\n"
    );
}

#[test]
fn a_set_adds_to_the_group_it_is_given() {
    for (group, table) in [
        ("dev", "\n[dev-dependencies]\nanyhow = \"1.0.0\"\n"),
        ("build", "\n[build-dependencies]\nanyhow = \"1.0.0\"\n"),
    ] {
        let harness = Harness::new("add-group");
        seed_cargo_set(&harness);
        let flag = format!("--group={group}");
        let (code, _, err) = harness.run(&["add", "crates:anyhow", "1.0.0", &flag]);
        assert_eq!(code, 1i32, "{err}");
        assert_eq!(
            cli::next_steps(&err),
            [format!(
                "run `dx add crates:anyhow 1.0.0 --group={group} --apply`."
            )]
        );
        let (applied, _, applied_err) =
            harness.run(&["add", "crates:anyhow", "1.0.0", &flag, "--apply"]);
        assert_eq!(applied, 0i32, "{applied_err}");
        assert_eq!(
            read(&harness, "rs/a/Cargo.toml"),
            format!("{CARGO_A}{table}")
        );
    }
    let harness = Harness::new("add-group-unknown");
    seed_cargo_set(&harness);
    let (code, _, err) = harness.run(&["add", "crates:anyhow", "1.0.0", "--group=nope", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("nope"), "{err}");
    assert_unchanged(&harness, &[("rs/a/Cargo.toml", CARGO_A)]);
}

#[test]
fn add_without_a_version_needs_the_network_and_an_undeclared_package() {
    let harness = Harness::new("add-latest-offline");
    seed_cargo_set(&harness);
    let (code, _, err) = harness.run(&["add", "crates:anyhow", "--offline"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(cli::stderr_diagnostics(&err)[0].0, "offline_required");
    let (declared, _, declared_err) = harness.run(&["add", "crates:serde", "--offline"]);
    assert_eq!(declared, 1i32, "{declared_err}");
    assert!(declared_err.contains("already"), "{declared_err}");
    let (unknown, _, unknown_err) = harness.run(&["add", "nope:serde"]);
    assert_eq!(unknown, 2i32, "{unknown_err}");
    assert!(unknown_err.contains("crates"), "{unknown_err}");
    assert_unchanged(&harness, &[("rs/a/Cargo.toml", CARGO_A)]);
}

#[test]
fn add_of_an_image_without_a_digest_asks_for_one() {
    let harness = Harness::new("add-image-digest");
    let (code, _, err) = harness.run(&["add", "containers:alpine", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(
        err.lines().next(),
        Some(
            "dx: package_edit_failed: failed to add containers:alpine: give a digest: `dx add containers:alpine sha256:<digest>`"
        ),
        "{err}"
    );
}

#[test]
fn update_of_an_undeclared_package_names_dx_add() {
    let harness = Harness::new("update-undeclared");
    seed_cargo_set(&harness);
    for flags in [&[][..], &["--apply"][..]] {
        let argv = [&["update", "crates:anyhow", "1.0.0"][..], flags].concat();
        let (code, _, err) = harness.run(&argv);
        assert_eq!(code, 1i32, "{err}");
        assert_eq!(cli::stderr_diagnostics(&err)[0].0, "update_widen_failed");
        assert_eq!(
            cli::next_steps(&err),
            ["run `dx add crates:anyhow 1.0.0 --apply`."]
        );
    }
    assert_unchanged(&harness, &[("rs/a/Cargo.toml", CARGO_A)]);
}

#[test]
fn remove_takes_the_package_out_of_the_manifest_and_refreshes_the_whole_set() {
    let harness = Harness::new("remove");
    seed_cargo_set(&harness);
    let (code, _, err) = harness.run(&["remove", "crates:serde"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(
        err,
        format!(
            "dx: package_edit_failed: remove pending: crates:serde is declared in rs/a/Cargo.toml\n{}\nnext: run `dx remove crates:serde --apply`.\n",
            ErrorCode::PackageEditFailed.explanation()
        )
    );
    assert_unchanged(&harness, &[("rs/a/Cargo.toml", CARGO_A)]);
    let (applied, out, applied_err) = harness.run(&["remove", "crates:serde", "--apply"]);
    assert_eq!(applied, 0i32, "{applied_err}");
    assert_eq!(
        out,
        "removed crates:serde from rs/a/Cargo.toml and refreshed crates via `cargo update --workspace` automatically (resolver-owned)\n"
    );
    assert!(!read(&harness, "rs/a/Cargo.toml").contains("serde"));
    assert_unchanged(&harness, &[("rs/b/Cargo.toml", CARGO_B)]);
    assert_eq!(harness.build_argv.borrow().len(), 1);
    let (absent, _, absent_err) = harness.run(&["remove", "crates:serde", "--apply"]);
    assert_eq!(absent, 1i32, "{absent_err}");
    assert_eq!(
        cli::stderr_diagnostics(&absent_err),
        [(
            "package_edit_failed",
            "failed to remove crates:serde: rs/a/Cargo.toml does not declare it"
        )]
    );
}

#[test]
fn an_npm_add_in_a_member_folder_edits_the_member() {
    let mut harness = Harness::new("update-add-npm-member");
    harness.write_source("MODULE.bazel", NPM_SET_MODULE);
    for dir in ["web", "web/ui", "jobs"] {
        harness.write_source(&format!("{dir}/package.json"), PACKAGE_JSON);
    }
    for dir in ["web", "jobs"] {
        harness.write_source(&format!("{dir}/pnpm-lock.yaml"), "lockfileVersion: '9.0'\n");
    }
    harness.write_source("web/pnpm-workspace.yaml", "packages: [ui]\n");
    harness.cwd = harness.workspace.join("web/ui");
    let (code, out, err) = harness.run(&["add", "web:left-pad", "1.3.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(read(&harness, "web/ui/package.json").contains("\"left-pad\": \"1.3.0\""));
    assert_unchanged(&harness, &[("web/package.json", PACKAGE_JSON)]);
}
