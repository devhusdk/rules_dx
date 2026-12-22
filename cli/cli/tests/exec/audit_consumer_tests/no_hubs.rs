use super::{clean_runner, error_event, json_events, run_with};
use crate::audit_live_tests::{AuditRunner, Reported, reported};
use crate::test_support::Harness;
use dx_adopt::dependency_sets::Ecosystem;
use dx_audit::AuditFamily;
use dx_error::code::ErrorCode;

fn hubless(name: &str) -> Harness {
    let harness = Harness::new(&format!("audit-no-hubs-{name}"));
    harness.write_source("MODULE.bazel", "module(name = \"rules_demo\")\n");
    harness.write_source("MODULE.bazel.lock", "{}\n");
    harness.write_source("dx.toml", "");
    harness
}

fn audit(harness: &Harness, runner: &AuditRunner, argv: &[&str]) -> (i32, String) {
    let mut words = argv.to_vec();
    words.push("--output=json");
    let (code, out, _err) = run_with(&words, runner, harness);
    (code, out)
}

#[test]
fn a_whole_workspace_with_nothing_to_audit_is_clean() {
    let harness = hubless("clean");
    for family in [AuditFamily::Security, AuditFamily::License] {
        for scope in [&[][..], &["//..."][..]] {
            let argv = [&[family.as_str()][..], scope].concat();
            let (code, out) = audit(&harness, &clean_runner(), &argv);
            assert_eq!(reported(code, &out), Reported::clean(family), "{argv:?}");
        }
    }
}

#[test]
fn secrets_are_still_reported() {
    let sarif = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"gitleaks"}},"results":[{"ruleId":"aws-key","message":{"text":"leak"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"src/app.py"}}}]}]}]}"#;
    let (code, out) = audit(
        &hubless("secrets"),
        &AuditRunner::with_sarif(Some(1i32), sarif),
        &["security", "//..."],
    );
    let found = reported(code, &out);
    assert_eq!(
        (found.exit, found.diagnostics.len()),
        (1i32, 1usize),
        "{out}"
    );
}

#[test]
fn a_lock_file_without_a_hub_is_an_error() {
    let locks = [
        Ecosystem::Cargo,
        Ecosystem::Uv,
        Ecosystem::Npm,
        Ecosystem::Pub,
    ];
    for ecosystem in locks {
        let harness = hubless(ecosystem.name());
        let lock = format!("app/{}", ecosystem.lockfile());
        harness.write_source(&lock, "");
        assert_uncovered(&harness, &lock);
    }
}

fn assert_uncovered(harness: &Harness, path: &str) {
    assert_uncovered_at(harness, path, (path, None));
}

fn assert_uncovered_at(harness: &Harness, named: &str, place: (&str, Option<u64>)) {
    for family in ["security", "license"] {
        let (code, out) = audit(harness, &clean_runner(), &[family, "//..."]);
        assert_eq!(code, 2i32, "{family} {named}: {out}");
        let (name, message) = error_event(&out);
        assert_eq!(name, ErrorCode::InvalidArguments.name(), "{family}: {out}");
        assert!(message.contains(named), "{family} {named}: {message}");
        let event = json_events(&out)
            .into_iter()
            .find(|event| event["event"] == "error")
            .expect("error event");
        let found = (
            event["file"].as_str().expect("file"),
            event.get("line").and_then(serde_json::Value::as_u64),
        );
        assert_eq!(found, place, "{family}: {out}");
    }
}

fn assert_clean(harness: &Harness, case: &str) {
    for family in [AuditFamily::Security, AuditFamily::License] {
        let (code, out) = audit(harness, &clean_runner(), &[family.as_str(), "//..."]);
        assert_eq!(reported(code, &out), Reported::clean(family), "{case}");
    }
}

#[test]
fn a_lock_file_of_any_package_manager_is_an_error() {
    for lock in [
        "Gemfile.lock",
        "mix.lock",
        "paket.lock",
        "app.opam.locked",
        "rebar.lock",
        "pdm.lock",
        "bun.lock",
        "npm-shrinkwrap.json",
        "gradle.lockfile",
    ] {
        let harness = hubless("state");
        harness.write_source(&format!("app/{lock}"), "");
        assert_uncovered(&harness, &format!("app/{lock}"));
    }
}

#[test]
fn a_hub_without_a_lock_is_an_error() {
    let maven = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n";
    let cargo = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\n";
    let npm = "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n";
    let cases = [
        (
            format!(
                "{maven}maven.install(name = \"jars\", artifacts = [\"junit:junit:4.13.2\"])\n"
            ),
            Some(("jars", 2)),
        ),
        (
            format!("{maven}maven.install(name = \"jars\", artifacts = JARS)\n"),
            Some(("jars", 2)),
        ),
        (
            format!(
                "{maven}maven.install(name = \"jars\")\nmaven.artifact(name = \"jars\", group = \"junit\", artifact = \"junit\", version = \"4.13.2\")\n"
            ),
            Some(("jars", 3)),
        ),
        (
            format!(
                "{maven}maven.from_toml(name = \"jars\", libs_versions_toml = \"//:libs.versions.toml\")\n"
            ),
            Some(("jars", 2)),
        ),
        (format!("{maven}maven.install(name = \"jars\")\n"), None),
        (
            format!("{cargo}crate.from_cargo(name = \"crates\", cargo_toml = \"//:Cargo.toml\")\n"),
            Some(("crates", 2)),
        ),
        (
            format!("{npm}npm.npm_translate_lock(name = \"modules\")\n"),
            Some(("modules", 2)),
        ),
    ];
    for (module, hub) in cases {
        let harness = hubless("unlocked");
        harness.write_source("MODULE.bazel", &module);
        let (_code, out) = audit(&harness, &clean_runner(), &["license", "//..."]);
        assert!(!out.contains("declares no hubs"), "{module}: {out}");
        match hub {
            Some((name, line)) => assert_uncovered_at(&harness, name, ("MODULE.bazel", Some(line))),
            None => assert_clean(&harness, &module),
        }
    }
}

#[test]
fn a_manifest_is_an_error_only_when_it_declares_dependencies() {
    for (manifest, text, declares) in [
        ("requirements.txt", "# pinned\nrequests==2.32.0\n", true),
        ("requirements-dev.txt", "pytest\n", true),
        ("requirements.txt", "# nothing yet\n\n", false),
        (
            "package.json",
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            true,
        ),
        (
            "package.json",
            "{\"devDependencies\": {\"left-pad\": \"1.3.0\"}}",
            true,
        ),
        ("package.json", "{\"name\": \"x\", \"prettier\": {}}", false),
        (
            "pyproject.toml",
            "[project]\nname = \"x\"\ndependencies = [\"requests\"]\n",
            true,
        ),
        (
            "pyproject.toml",
            "[dependency-groups]\ndev = [\"pytest\"]\n",
            true,
        ),
        ("pyproject.toml", "[tool.ruff]\nline-length = 100\n", false),
        ("Cargo.toml", "[dependencies]\nserde = \"1\"\n", true),
        (
            "Cargo.toml",
            "[package.metadata.cargo-machete]\nignored = [\"serde\"]\n[dependencies]\nserde = \"1\"\n",
            true,
        ),
        ("Cargo.toml", "[package]\nname = \"x\"\n", false),
        (
            "go.mod",
            "module x\n\nrequire golang.org/x/text v0.14.0\n",
            true,
        ),
        ("go.mod", "module x\n", false),
        (
            "libs.versions.toml",
            "[libraries]\nguava = \"com.google.guava:guava:33.4.0-jre\"\n",
            true,
        ),
        (
            "libs.versions.toml",
            "[versions]\nkotlin = \"2.0.0\"\n",
            false,
        ),
        ("rebar.config", "{deps, [{cowboy, \"2.12.0\"}]}.\n", true),
        ("rebar.config", "{erl_opts, [debug_info]}.\n", false),
        (
            "main.bicep",
            "module storage 'br:example.com/storage:1.0.0' = {}\n",
            true,
        ),
        (
            "main.bicep",
            "// module old 'br:example.com/old:1'\nmodule local 'local.bicep' = {}\n",
            false,
        ),
        (
            "paket.dependencies",
            "source https://api.nuget.org/v3/index.json\nnuget Foo\n",
            true,
        ),
        ("paket.dependencies", "nuget Foo // optional\n", true),
        (
            "requirements.yml",
            "roles:\n  - name: geerlingguy.nginx\n",
            true,
        ),
        ("requirements.yml", "- src: geerlingguy.nginx\n", true),
        ("requirements.yml", "roles: []\ncollections: []\n", false),
        (
            "demo.cabal",
            "name: demo\nlibrary\n  build-depends: base >=4, text\n",
            true,
        ),
        (
            "demo.cabal",
            "name: demo\nlibrary\n  build-depends: base >=4\n",
            false,
        ),
        (
            "Cargo.toml",
            "[dependencies]\nlocal = { path = \"../local\" }\nshared = { workspace = true }\n",
            false,
        ),
        (
            "Cargo.toml",
            "[workspace.dependencies]\nserde = \"1\"\n",
            true,
        ),
        (
            "Cargo.toml",
            "[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n",
            true,
        ),
        (
            "package.json",
            "{\"dependencies\": {\"local\": \"workspace:*\"}}",
            false,
        ),
    ] {
        let harness = hubless("manifest");
        let path = format!("app/{manifest}");
        harness.write_source(&path, text);
        if declares {
            assert_uncovered(&harness, &path);
        } else {
            assert_clean(&harness, text);
        }
    }
}

#[test]
fn a_manifest_dx_cannot_parse_is_an_error_at_its_line() {
    let harness = hubless("unparsable");
    harness.write_source("app/package.json", "{\n");
    assert_uncovered_at(&harness, "app/package.json", ("app/package.json", Some(2)));
}

#[cfg(unix)]
#[test]
fn a_lock_dx_cannot_reach_directly_is_an_error() {
    use std::os::unix::fs::symlink;
    let lock = Ecosystem::Cargo.lockfile();

    let linked = hubless("linked");
    linked.write_source("locks/rust.txt", "");
    symlink("locks/rust.txt", linked.workspace.join(lock)).expect("link");
    assert_uncovered(&linked, lock);

    let nested = hubless("nested");
    nested.write_source(&format!("tools/bazel-helper/{lock}"), "");
    assert_uncovered(&nested, &format!("tools/bazel-helper/{lock}"));
}

#[test]
fn excluded_and_ignored_files_are_not_audited() {
    let lock = Ecosystem::Cargo.lockfile();
    let excluded = hubless("excluded");
    excluded.write_source("dx.toml", "[scope]\nexclude = [\"//examples/...\"]\n");
    excluded.write_source(&format!("examples/app/{lock}"), "");
    assert_clean(&excluded, "excluded");
    excluded.write_source(&format!("app/{lock}"), "");
    assert_uncovered(&excluded, &format!("app/{lock}"));

    let ignored = hubless("ignored");
    ignored.write_source(&format!("out/{lock}"), "");
    ignored.write_source(
        "security.toml",
        &format!(
            "[[uncovered]]\nset = \"out/{lock}\"\nreason = \"Generated.\"\nexpires = \"2999-01-01\"\n"
        ),
    );
    for _ in 0i32..4i32 {
        ignored.query.script_git(0, "out/\0");
    }
    assert_clean(&ignored, "ignored");
}

#[test]
fn a_named_scope_is_an_error() {
    let harness = hubless("scope");
    for family in ["security", "license"] {
        let (code, out) = audit(&harness, &clean_runner(), &[family, "//app/..."]);
        assert_eq!(
            (code, error_event(&out).0.as_str()),
            (2i32, ErrorCode::InvalidArguments.name()),
            "{family}: {out}"
        );
    }
}
