use super::{MANIFEST, MANIFEST_DIGEST, clean_runner, error_event, json_events, notices, run_with};
use crate::audit_live_tests::{AuditRunner, Reported, reported};
use crate::test_support::Harness;
use dx_adopt::dependency_sets::Ecosystem;
use dx_audit::AuditFamily;
use dx_audit::exception::ExceptionProblem;
use dx_error::code::ErrorCode;

fn hubless(name: &str) -> Harness {
    let harness = Harness::new(&format!("audit-no-hubs-{name}"));
    harness.write_source("MODULE.bazel", "module(name = \"rules_demo\")\n");
    harness.write_source("MODULE.bazel.lock", "{}\n");
    harness
}

fn use_files(harness: &Harness, labels: &str) {
    harness.write_source(
        "MODULE.bazel",
        &format!("module(name = \"rules_demo\")\ntool.locks({labels})\n"),
    );
}

fn use_file(harness: &Harness, path: &str) {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    use_files(harness, &format!("file = \"//{dir}:{name}\""));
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
            event["path"].as_str().expect("path"),
            event.get("line").and_then(serde_json::Value::as_u64),
        );
        assert_eq!(found, place, "{family}: {out}");
    }
}

fn assert_not_checked(harness: &Harness, note: &str) {
    for family in ["security", "license"] {
        let (code, out) = audit(harness, &clean_runner(), &[family, "//..."]);
        assert_eq!(code, 0i32, "{family} {note}: {out}");
        assert_eq!(
            notices(&out),
            [(
                "audit_not_checked".to_owned(),
                format!("no findings; not checked: {note}")
            )],
            "{family}: {out}"
        );
    }
}

const DECLARES: &str = "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}";

fn add_by_hand(lock: &str) -> String {
    format!(
        "add an npm set for {lock} to MODULE.bazel, see https://devhusdk.github.io/rules_dx/docs/cli/commands/dependency-sets.html"
    )
}

fn assert_broken(harness: &Harness, path: &str, problem: &str) {
    for family in ["security", "license"] {
        let (code, out) = audit(harness, &clean_runner(), &[family, "//..."]);
        let (name, message) = error_event(&out);
        assert_eq!(
            (code, name.as_str()),
            (1i32, ErrorCode::AuditFailed.name()),
            "{family}: {out}"
        );
        assert!(
            message.contains(path) && message.contains(problem),
            "{family}: {message}"
        );
    }
}

fn assert_clean(harness: &Harness, case: &str) {
    for family in [AuditFamily::Security, AuditFamily::License] {
        let (code, out) = audit(harness, &clean_runner(), &[family.as_str(), "//..."]);
        assert_eq!(reported(code, &out), Reported::clean(family), "{case}");
    }
}

#[test]
fn a_lock_file_without_a_hub_is_an_error_when_module_bazel_uses_it() {
    for (lock, owner) in [
        ("Cargo.lock", "cargo"),
        ("uv.lock", "uv"),
        ("pnpm-lock.yaml", "npm"),
        ("pubspec.lock", "pub"),
        ("Gemfile.lock", "ruby"),
        ("mix.lock", "hex"),
        ("nuget.lock.json", "nuget"),
        ("app.opam.locked", "opam"),
        ("rebar.lock", "hex"),
        ("pdm.lock", "pypi"),
        ("bun.lock", "npm"),
        ("bun.lockb", "npm"),
        ("npm-shrinkwrap.json", "npm"),
        ("package-lock.json", "npm"),
        ("yarn.lock", "npm"),
        ("gradle.lockfile", "maven"),
    ] {
        let harness = hubless("state");
        let path = format!("app/{lock}");
        harness.write_source(&path, "");
        let step = match lock {
            "pnpm-lock.yaml" => Some(""),
            "bun.lock" | "bun.lockb" => Some("run `pnpm install --lockfile-only` in app, then "),
            "npm-shrinkwrap.json" | "package-lock.json" | "yarn.lock" => {
                Some("run `pnpm import` in app, then ")
            }
            _ => None,
        }
        .map_or_else(String::new, |step| {
            format!(
                "; to check {path}, {step}{}",
                add_by_hand("app/pnpm-lock.yaml")
            )
        });
        assert_not_checked(
            &harness,
            &format!("not used by MODULE.bazel: {path} ({owner}){step}"),
        );
        use_file(&harness, &path);
        assert_uncovered(&harness, &path);
    }
}

#[test]
fn the_step_names_the_first_npm_file_of_several() {
    let harness = hubless("npm-several");
    harness.write_source("package.json", DECLARES);
    harness.write_source("Cargo.lock", "");
    harness.write_source("apps/web/package.json", DECLARES);
    harness.write_source("apps/web/yarn.lock", "");
    let list = "not used by MODULE.bazel: Cargo.lock (cargo), apps/web/yarn.lock (npm), package.json (npm), apps/web/package.json (npm)";
    let step = "run `pnpm import` in apps/web, then run `dx generate --apply`";
    assert_not_checked(
        &harness,
        &format!("{list}; to check apps/web/yarn.lock, {step}"),
    );
    use_file(&harness, "apps/web/yarn.lock");
    let (_, out) = audit(&harness, &clean_runner(), &["security"]);
    assert_eq!(
        error_event(&out).1,
        format!(
            "no dependency set covers the lock file apps/web/yarn.lock (npm); to check it, {step}"
        )
    );
}

#[test]
fn the_npm_step_fits_the_pnpm_workspace_around_the_folder() {
    let generate = "run `dx generate --apply`";
    for (workspace, files, step) in [
        (
            "",
            &["package-lock.json"][..],
            "run `pnpm import` in the workspace root, then run `dx generate --apply`".to_owned(),
        ),
        ("", &["web/pnpm-lock.yaml"], generate.to_owned()),
        (
            "packages: [\".\"]\n",
            &["web/yarn.lock"],
            format!("run `pnpm import --ignore-workspace` in web, then {generate}"),
        ),
        (
            "packages: [\".\"]\n",
            &["web/bun.lock"],
            format!(
                "run `pnpm install --lockfile-only --ignore-workspace` in web, then {generate}"
            ),
        ),
        (
            "packages: [\"web\"]\n",
            &["web/yarn.lock"],
            format!("run `pnpm install --lockfile-only` in the workspace root, then {generate}"),
        ),
        (
            "packages: [\"web\"]\n",
            &["yarn.lock", "web/yarn.lock"],
            format!("run `pnpm import` in the workspace root, then {generate}"),
        ),
        (
            "",
            &["fixtures/web/pnpm-lock.yaml"],
            add_by_hand("fixtures/web/pnpm-lock.yaml"),
        ),
    ] {
        let harness = hubless("npm-steps");
        for file in files {
            harness.write_source(file, "");
        }
        for folder in ["", "web/", "fixtures/web/"] {
            harness.write_source(&format!("{folder}package.json"), DECLARES);
        }
        if !workspace.is_empty() {
            harness.write_source("pnpm-workspace.yaml", workspace);
        }
        let (code, out) = audit(&harness, &clean_runner(), &["security"]);
        assert_eq!(code, 0i32, "{out}");
        let message = notices(&out)[0].1.clone();
        let end = format!("; to check {}, {step}", files[0]);
        assert!(message.ends_with(&end), "{files:?}: {message}");
    }
}

#[test]
fn every_label_of_the_own_repository_counts_as_use() {
    let lock = Ecosystem::Cargo.lockfile();
    let path = format!("app/{lock}");
    for labels in [
        format!("\"//app:{lock}\""),
        format!("files = [\"@//app:{lock}\"]"),
        format!("files = [\"@@//app:{lock}\"]"),
        format!("files = {{\"@rules_demo//app:{lock}\": \"linux\"}}"),
        format!("files = {{\"linux\": [\"//app:{lock}\"]}}"),
        format!("file = \"{path}\""),
        format!("files = {{\"{path}\": \"linux\"}}"),
    ] {
        let harness = hubless("label");
        harness.write_source(&path, "");
        use_files(&harness, &labels);
        assert_uncovered(&harness, &path);
    }
    let harness = hubless("other-label");
    harness.write_source(&path, "");
    use_files(&harness, &format!("file = \"@other//app:{lock}\""));
    assert_not_checked(
        &harness,
        &format!("not used by MODULE.bazel: {path} (cargo)"),
    );
}

#[test]
fn a_bare_name_of_a_root_file_counts_as_use() {
    let harness = hubless("bare");
    harness.write_source("requirements.txt", "requests==2.32.0\n");
    use_files(&harness, "requirements_lock = \"requirements.txt\"");
    assert_uncovered(&harness, "requirements.txt");
}

#[test]
fn a_plain_string_that_names_no_file_is_not_a_use() {
    let harness = hubless("plain-string");
    let lock = Ecosystem::Cargo.lockfile();
    harness.write_source(&format!("app/{lock}"), "");
    use_files(
        &harness,
        &format!("name = \"app\", version = \"1.2.3\", dropped = [\"{lock}\"]"),
    );
    assert_not_checked(
        &harness,
        &format!("not used by MODULE.bazel: app/{lock} (cargo)"),
    );
}

#[test]
fn a_file_that_an_included_module_file_uses_is_an_error() {
    let harness = hubless("include");
    harness.write_source("requirements.txt", "requests==2.32.0\n");
    harness.write_source(
        "MODULE.bazel",
        "module(name = \"rules_demo\")\ninclude(\"//bazel:python.MODULE.bazel\")\n",
    );
    harness.write_source("bazel/BUILD.bazel", "");
    harness.write_source(
        "bazel/python.MODULE.bazel",
        "pip = use_extension(\"@rules_python//python/extensions:pip.bzl\", \"pip\")\npip.parse(hub_name = \"pypi\", python_version = \"3.12\", requirements_lock = \"@rules_demo//:requirements.txt\")\n",
    );
    assert_uncovered(&harness, "requirements.txt");
}

#[test]
fn a_used_file_that_is_missing_is_an_error() {
    let harness = hubless("missing");
    let path = format!("app/{}", Ecosystem::Cargo.lockfile());
    use_file(&harness, &path);
    assert_broken(&harness, &path, "no such file");
}

#[test]
fn a_used_terraform_lock_is_named_and_must_be_current() {
    let harness = hubless("terraform");
    let lock = "infra/terraform.lock.json";
    harness.write_source("infra/main.tf", MANIFEST);
    harness.write_source("infra/extra.tf.json", MANIFEST);
    harness.write_source(".terraform.lock.hcl", "");
    harness.write_source(
        lock,
        &serde_json::json!({
            "schema": 1,
            "ecosystem": "terraform",
            "inputs": {"main.tf": MANIFEST_DIGEST, "extra.tf.json": MANIFEST_DIGEST},
            "packages": [{
                "name": "null",
                "version": "3.2.4",
                "archives": [{"urls": ["https://example.com/a.zip"], "sha256": MANIFEST_DIGEST}],
            }],
        })
        .to_string(),
    );
    assert_not_checked(
        &harness,
        &format!("not used by MODULE.bazel: .terraform.lock.hcl (terraform), {lock} (terraform)"),
    );
    use_file(&harness, lock);
    assert_not_checked(
        &harness,
        "terraform, 1 package; not used by MODULE.bazel: .terraform.lock.hcl (terraform)",
    );
    harness.write_source("infra/extra.tf.json", "{}");
    assert_broken(&harness, lock, "is stale");
    harness.write_source(lock, "{");
    assert_broken(&harness, lock, "");
}

#[test]
fn a_used_file_of_an_ecosystem_without_advisories_is_named() {
    let harness = hubless("dub-state");
    harness.write_source("d/dub.selections.json", "");
    use_file(&harness, "d/dub.selections.json");
    assert_not_checked(&harness, "no dependency set: d/dub.selections.json (dub)");
}

#[test]
fn a_ruby_fixture_that_module_bazel_does_not_use_is_not_checked() {
    let harness = hubless("native-gem");
    harness.write_source("tests/native_gem/Gemfile", "gem \"rack\"\n");
    harness.write_source("tests/native_gem/Gemfile.lock", "GEM\n");
    assert_not_checked(
        &harness,
        "not used by MODULE.bazel: tests/native_gem/Gemfile.lock (ruby), tests/native_gem/Gemfile (ruby)",
    );
}

#[test]
fn text_output_lists_five_unused_files_and_verbose_lists_all() {
    let harness = hubless("many");
    let lock = Ecosystem::Cargo.lockfile();
    for dir in ["a", "b", "c", "d", "e/deep", "f"] {
        harness.write_source(&format!("{dir}/{lock}"), "");
    }
    harness.write_source("requirements.txt", "requests==2.32.0\n");
    let shown = format!(
        "no findings; not checked: not used by MODULE.bazel: a/{lock} (cargo), b/{lock} (cargo), c/{lock} (cargo), d/{lock} (cargo), f/{lock} (cargo)"
    );
    for family in ["security", "license"] {
        let run = |argv: &[&str]| run_with(argv, &clean_runner(), &harness);
        let (code, out, err) = run(&[family]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(
            out.contains(&format!("{shown} and 2 more (-v lists all)\n")),
            "{out}"
        );
        assert!(
            out.contains("1 partly checked, 0 failed") && !out.contains("clean"),
            "{out}"
        );
        let (_, all, _) = run(&[family, "-v"]);
        assert!(
            all.contains(&format!(
                "{shown}, e/deep/{lock} (cargo), requirements.txt (pypi)\n"
            )),
            "{all}"
        );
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
                "{maven}maven.from_toml(name = \"jars\", libs_versions_toml = \"//:gradle/libs.versions.toml\")\n"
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
fn a_used_manifest_is_an_error_only_when_it_declares_dependencies() {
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
            "gradle/libs.versions.toml",
            "[libraries]\nguava = \"com.google.guava:guava:33.4.0-jre\"\n",
            true,
        ),
        (
            "gradle/libs.versions.toml",
            "[versions]\nkotlin = \"2.0.0\"\n",
            false,
        ),
        (
            "mix.exs",
            "defmodule A do\n  use Mix.Project\n  def project, do: [app: :a, deps: deps()]\n  defp deps, do: [{:cowboy, \"2.12.0\"}]\nend\n",
            true,
        ),
        (
            "mix.exs",
            "defmodule A do\n  use Mix.Project\n  def project, do: [app: :a, deps: deps()]\n  defp deps, do: []\nend\n",
            false,
        ),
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
            "Directory.Packages.props",
            "<Project><ItemGroup><PackageVersion Include=\"Foo\" Version=\"1.0.0\" /></ItemGroup></Project>\n",
            true,
        ),
        (
            "Directory.Packages.props",
            "<Project><ItemGroup><!-- <PackageVersion Include=\"Foo\" Version=\"1.0.0\" /> --></ItemGroup></Project>\n",
            false,
        ),
        (
            "PSGallery.requirements.psd1",
            "@{\n    # Exact versions are locked.\n    Pester = '5.7.1'\n}\n",
            true,
        ),
        (
            "PSGallery.requirements.psd1",
            "@{\n    # Pester = '5.7.1'\n}\n",
            false,
        ),
        (
            "requirements.yml",
            "roles:\n  - name: geerlingguy.nginx\n",
            true,
        ),
        ("requirements.yml", "- src: geerlingguy.nginx\n", true),
        ("requirements.yml", "roles: []\ncollections: []\n", false),
        (
            "demo.cabal",
            "name: demo\nlibrary\n  build-depends: base >=4, aeson\n",
            true,
        ),
        (
            "demo.cabal",
            "name: demo\nlibrary\n  build-depends: base >=4, containers, text, unix, Win32, Cabal-syntax\n",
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
        ("vcpkg.json", "{\"dependencies\": [\"fmt\"]}", true),
        (
            "vcpkg.json",
            "{\"features\": {\"gui\": {\"dependencies\": [\"sdl2\"]}}}",
            true,
        ),
        (
            "vcpkg.json",
            "{\"name\": \"x\", \"dependencies\": []}",
            false,
        ),
    ] {
        let harness = hubless("manifest");
        let path = format!("app/{manifest}");
        harness.write_source(&path, text);
        if declares {
            let (code, out) = audit(&harness, &clean_runner(), &["security", "//..."]);
            assert_eq!(code, 0i32, "{path}: {out}");
            assert!(
                notices(&out)[0].1.starts_with(&format!(
                    "no findings; not checked: not used by MODULE.bazel: {path} ("
                )),
                "{out}"
            );
        } else {
            assert_clean(&harness, text);
        }
        use_file(&harness, &path);
        let without_advisories = [
            ("main.bicep", "bicep"),
            ("PSGallery.requirements.psd1", "powershell"),
            ("requirements.yml", "ansible"),
            ("vcpkg.json", "vcpkg"),
        ]
        .into_iter()
        .find(|&(name, _)| name == manifest);
        match without_advisories {
            _ if !declares => assert_clean(&harness, text),
            Some((_, owner)) => {
                assert_not_checked(&harness, &format!("no dependency set: {path} ({owner})"));
            }
            None => assert_uncovered(&harness, &path),
        }
    }
}

#[test]
fn a_used_manifest_dx_cannot_parse_is_an_error_at_its_line() {
    let harness = hubless("unparsable");
    harness.write_source("app/package.json", "{\n");
    assert_not_checked(
        &harness,
        "not used by MODULE.bazel: app/package.json (npm); to check app/package.json, fix this first: read app/package.json: EOF while parsing an object at line 2 column 0",
    );
    use_file(&harness, "app/package.json");
    assert_uncovered_at(&harness, "app/package.json", ("app/package.json", Some(2)));
}

#[test]
fn a_vcpkg_manifest_of_the_wrong_shape_is_named() {
    let harness = hubless("vcpkg-shape");
    harness.write_source("app/vcpkg.json", "{\"dependencies\": {\"fmt\": \"1\"}}");
    assert_not_checked(&harness, "not used by MODULE.bazel: app/vcpkg.json (vcpkg)");
}

#[cfg(unix)]
#[test]
fn a_used_link_to_a_lock_is_an_error() {
    use std::os::unix::fs::symlink;
    let lock = Ecosystem::Cargo.lockfile();
    let harness = hubless("linked");
    harness.write_source("locks/rust.txt", "");
    symlink("locks/rust.txt", harness.workspace.join(lock)).expect("link");
    assert_not_checked(
        &harness,
        &format!("not used by MODULE.bazel: {lock} (cargo)"),
    );
    use_file(&harness, lock);
    assert_uncovered(&harness, lock);
}

#[test]
fn a_used_file_in_an_excluded_folder_is_judged_like_any_other() {
    let harness = hubless("excluded-used");
    harness.write_source("examples/BUILD.bazel", "# dx:exclude\n");
    let path = format!("examples/{}", Ecosystem::Cargo.lockfile());
    use_file(&harness, &path);
    assert_broken(&harness, &path, "no such file");
    harness.write_source(&path, "");
    assert_uncovered(&harness, &path);
}

#[test]
fn unused_excluded_and_ignored_files_are_not_named() {
    let lock = Ecosystem::Cargo.lockfile();
    let excluded = hubless("excluded");
    excluded.write_source("examples/BUILD.bazel", "# dx:exclude\n");
    excluded.write_source(&format!("examples/{lock}"), "");
    assert_clean(&excluded, "excluded");

    let ignored = hubless("ignored");
    let path = format!("out/{lock}");
    ignored.write_source(&path, "");
    let ignore = || {
        for _ in 0i32..4i32 {
            ignored.query.script_git(0, "out/\0");
        }
    };
    ignore();
    assert_clean(&ignored, "ignored");
    ignore();
    use_file(&ignored, &path);
    assert_uncovered(&ignored, &path);
}

#[test]
fn unused_files_of_a_nested_module_are_named_once() {
    let lock = format!("e2e/app/{}", Ecosystem::Cargo.lockfile());
    for marker in ["MODULE.bazel", "REPO.bazel", "WORKSPACE", "WORKSPACE.bazel"] {
        let harness = hubless("nested-module");
        harness.write_source(&lock, "");
        harness.write_source("e2e/requirements.txt", "requests==2.32.0\n");
        harness.write_source("e2e/inner/MODULE.bazel", "");
        harness.write_source("e2e/inner/requirements.txt", "requests==2.32.0\n");
        harness.write_source(&format!("e2e/{marker}"), "");
        assert_not_checked(
            &harness,
            "not used by MODULE.bazel: e2e (its own module, run dx there)",
        );
        use_file(&harness, &lock);
        assert_uncovered(&harness, &lock);
    }
}

#[test]
fn a_package_exception_that_matches_nothing_fails_a_whole_run() {
    let harness = hubless("stale");
    harness.write_source(
        "security.toml",
        "[[exception]]\nset = \"web\"\npackage = \"p\"\nsource = \"https://host/o/p\"\nreason = \"Reviewed.\"\nexpires = \"2999-01-01\"\n",
    );
    assert_stale(&harness, "web:p:https://host/o/p");
}

fn assert_stale(harness: &Harness, target: &str) {
    let (code, out) = audit(harness, &clean_runner(), &["security", "//..."]);
    let (name, message) = error_event(&out);
    assert_eq!(
        (code, name.as_str()),
        (1i32, ErrorCode::AuditFailed.name()),
        "{target}: {out}"
    );
    let problem = ExceptionProblem::PackageObsolete {
        target: target.to_owned(),
    };
    assert!(
        message.contains(&problem.to_string()),
        "{target}: {message}"
    );
}

#[test]
fn a_broken_security_toml_fails_the_run() {
    let harness = hubless("broken-policy");
    harness.write_source("security.toml", "[[exception]\n");
    let (code, out) = audit(&harness, &clean_runner(), &["security", "//..."]);
    let (name, message) = error_event(&out);
    assert_eq!(
        (code, name.as_str()),
        (1i32, ErrorCode::AuditFailed.name()),
        "{out}"
    );
    assert!(message.contains("security.toml"), "{message}");
}

#[test]
fn accept_takes_no_file() {
    let harness = hubless("accept");
    let lock = Ecosystem::Cargo.lockfile();
    harness.write_source(lock, "");
    use_file(&harness, lock);
    let argv = [
        "security",
        "--accept",
        &format!("package:{lock}"),
        "--reason",
        "Reviewed.",
        "--expires",
        "2999-01-01",
    ];
    let (code, out) = audit(&harness, &clean_runner(), &argv);
    assert_eq!(code, 2i32, "{out}");
    assert!(!harness.workspace.join("security.toml").exists());
}

#[test]
fn a_scope_in_a_workspace_without_sets_is_never_clean() {
    let harness = hubless("scope");
    for family in ["security", "license"] {
        let (code, out) = audit(&harness, &clean_runner(), &[family, "crates"]);
        let (name, message) = error_event(&out);
        assert_eq!(
            (code, name.as_str()),
            (2i32, ErrorCode::InvalidArguments.name()),
            "{family}: {out}"
        );
        assert!(message.starts_with("no dependency sets: "), "{message}");
        let (target_code, target_out) = audit(&harness, &clean_runner(), &[family, "//app:app"]);
        assert_eq!(target_code, 0i32, "{family}: {target_out}");
        assert_eq!(
            notices(&target_out),
            [(
                "audit_not_checked".to_owned(),
                "no findings; not checked: targets that use no lock file of a dependency set: //app:app"
                    .to_owned()
            )],
            "{family}: {target_out}"
        );
    }
}
