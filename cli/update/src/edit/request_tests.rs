use super::cargo::cargo_set_version;
use super::*;
use crate::edit::gha;
use crate::edit::gha::GhaResolveError;
use crate::edit::gha::UsesKind;

const MAVEN_HEAD: &str =
    "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n";

const SPLIT_DEP: &str = "# floor: equals tested\nbazel_dep(name = \"rules_cc\", version = \"0.2.0\")\nsingle_version_override(\n    module_name = \"rules_cc\",\n    patches = [\"//patches/rules_cc:fix.patch\"],\n    version = \"0.2.5\",\n)\n";

const CPANFILE: &str =
    "requires 'Text::CSV', '== 2.00';\nrequires 'Moo', '>= 2.003';\nrequires 'Path::Tiny';\n";

const COMPOSER_JSON: &str = "{\n    \"require\": {\n        \"php\": \"^8.2\",\n        \"psr/log\": \"^1.1\"\n    },\n    \"require-dev\": {\n        \"phpunit/phpunit\": \"~10.0.1\"\n    }\n}\n";

const PUBSPEC: &str = "name: app
dependencies:
  http: ^1.2.0
  path: \">=1.8.0 <2.0.0\"
  yaml: 3.1.0  # pinned
  flutter:
    sdk: flutter
dev_dependencies:
  lints: ^4.0.0
dependency_overrides:
  http: ^0.13.0
";

const OCI_MODULE: &str = "oci.pull(
    name = \"distroless_static\",
    digest = \"sha256:1111111111111111111111111111111111111111111111111111111111111111\",
    image = \"gcr.io/distroless/static-debian12\",
)
oci.pull(
    name = \"distroless_cc\",
    digest = \"sha256:1111111111111111111111111111111111111111111111111111111111111111\",
    image = \"gcr.io/distroless/cc-debian12\",
)
";

const CABAL: &str = "name: app
library
  build-depends:
      base >=4.18 && <4.21
    , safe ==0.3.21 -- pinned
    , aeson ^>=2.2.0.0
    , containers ==0.6.*
    , text
executable tool
  build-depends: split ==0.2.5, base
";

const PACKAGE_SWIFT: &str = "// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: \"app\",
    dependencies: [
        .package(url: \"https://github.com/apple/swift-argument-parser\", from: \"1.2.0\"),
        .package(url: \"https://github.com/vapor/vapor.git\", exact: \"4.0.0\"),
        .package(url: \"https://github.com/apple/swift-log\", branch: \"main\"),
        .package(url: \"https://github.com/apple/swift-nio\", revision: \"abc\"),
    ],
    targets: []
)
";

const OPAM: &str = r#"opam-version: "2.0"
depends: [
  "ocaml" {>= "4.14"}
  "astring" {>= "0.8.5"}
  "cmdliner" {>= "1.1.0" & with-test}
  "alcotest" {with-test & = "1.7.0" & os = "linux"}
  "dune"
  "fmt" {>= "0.8" & < "1.0"}
]
build: ["dune" "build"]
"#;

const JULIA_PROJECT: &str = "name = \"app\"

[deps]
JSON = \"682c06a0\"
Preferences = \"21216c6a\"
Tables = \"bd369af6\"
Dates = \"ade2ca70\"

[compat]
Preferences = \"=1.5.0\" # pinned
Tables = \"1.2\"
Dates = \"1.0, 2\"
julia = \"1.10\"
";

fn maven_module(artifacts: &str) -> String {
    format!("{MAVEN_HEAD}maven.install(\n    artifacts = [\n{artifacts}    ],\n)\n")
}

#[test]
fn cargo_table_variants_preserve_comments_and_reject_nonregistry_shapes() {
    let update = UpdateRequest::parse_grammar("cargo:demo", "2.0.0").expect("request");
    for table in [
        "workspace.dependencies",
        "target.'cfg(unix)'.dependencies",
        "target.'cfg(unix)'.dev-dependencies",
        "target.'cfg(unix)'.build-dependencies",
        "patch.crates-io",
    ] {
        let source = format!("[{table}]\ndemo = \"1.0.0\" # pinned\n");
        assert_eq!(
            update.plan_edit(&source).expect("edit"),
            source.replace("1.0.0", "2.0.0")
        );
    }
    for body in [
        "git = 'https://example.com/demo'",
        "path = '../demo'",
        "workspace = true",
        "version = 1",
        "features = []",
    ] {
        let source = format!("[dependencies.demo]\n{body}\n");
        assert!(
            matches!(
                update.plan_edit(&source),
                Err(EditError::UnsupportedManifest {
                    manifest: _,
                    reason: _
                })
            ),
            "{body}"
        );
    }
    for source in ["[dependencies]\ndemo = 1\n", "[dependencies]\ndemo = {}\n"] {
        assert!(matches!(
            update.plan_edit(source),
            Err(EditError::UnsupportedManifest {
                manifest: _,
                reason: _
            })
        ));
    }
    let tag = WidenVersion::GitTag("v2".to_owned());
    assert!(matches!(
        plan_cargo_toml("rust/tests/fixtures/hello/Cargo.toml", "", "demo", &tag),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
    let mut doc: toml_edit::DocumentMut =
        "[dependencies]\nnumber = 1\ninline = {}\n[dependencies.table]\nfeatures = []\n"
            .parse()
            .expect("doc");
    let table = doc["dependencies"].as_table_mut().expect("deps");
    for package in ["missing", "number", "inline", "table"] {
        assert!(!cargo_set_version(table, package, "2.0.0"));
    }
}

#[test]
fn hand_built_requests_reject_wrong_version_kinds() {
    let tag = WidenVersion::GitTag("v2".to_owned());
    for set in [
        UpdateSet::Bazel,
        UpdateSet::Npm,
        UpdateSet::Go,
        UpdateSet::Maven,
        UpdateSet::NuGet,
    ] {
        let request = UpdateRequest {
            set,
            package: "demo".to_owned(),
            version: tag.clone(),
            selector: "demo".to_owned(),
            raw_version: "v2".to_owned(),
            manifest: None,
            configured: None,
            resolved_tag: None,
            resolved_pins: None,
        };
        assert!(matches!(
            request.plan_edit(""),
            Err(EditError::UnsupportedManifest {
                manifest: _,
                reason: _
            })
        ));
    }
    assert!(matches!(
        plan_bazelversion("1.0.0", &tag),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
    let semver = WidenVersion::Semver("2.0.0".parse().expect("version"));
    assert!(matches!(
        plan_github_workflow("", "actions/checkout", &semver, None),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
}

#[test]
fn package_validation_rejects_invalid_ecosystem_identities() {
    for (set, packages) in [
        (UpdateSet::Bazel, vec!["bad!", ""]),
        (
            UpdateSet::Npm,
            vec![
                "",
                "a:b",
                "a b",
                "@scope",
                "@/name",
                "@scope/",
                "@scope/bad!",
                "a/b",
                "bad!",
            ],
        ),
        (
            UpdateSet::Go,
            vec!["", "a:b", "a b", "/a", "a/", "a//b", "a!b"],
        ),
        (
            UpdateSet::GithubActions,
            vec![
                "owner",
                "/repo",
                "owner/",
                "owner/a/b",
                "owner/a b",
                "a b/repo",
                "bad!/repo",
                "owner/bad!",
            ],
        ),
        (UpdateSet::Maven, vec!["bad!:artifact", "group:bad!"]),
        (UpdateSet::NuGet, vec!["bad!", ""]),
    ] {
        for package in packages {
            assert!(
                matches!(
                    validate_package(set, package),
                    Err(EditError::InvalidPackage {
                        set: _,
                        package: _,
                        reason: _
                    })
                ),
                "{}:{package}",
                set.name()
            );
        }
    }
    assert!(is_target_shape("unknown:a/b").expect("hubs"));
    assert!(is_target_shape("//x").expect("hubs"));
    assert!(is_target_shape("@r//:t").expect("hubs"));
    assert!(!is_target_shape("cargo:anyhow").expect("hubs"));
}

#[test]
fn widen_rejects_missing_ambiguous_and_malformed_requirements() {
    for (selector, missing, duplicate, malformed) in [
        (
            "bazel:demo",
            "module(name = \"root\")\n",
            "bazel_dep(name = \"demo\", version = \"1.0.0\")\nbazel_dep(name = \"demo\", version = \"1.1.0\")\n",
            "bazel_dep(name = \"demo\")\n",
        ),
        (
            "npm:demo",
            "{\"other\": \"1.0.0\"}\n",
            "{\n\"dependencies\": {\n\"demo\": \"1.0.0\"\n},\n\"devDependencies\": {\n\"demo\": \"1.1.0\"\n}\n}\n",
            "{\n\"dependencies\": {\n\"demo\": 1\n}\n}\n",
        ),
        (
            "go:example.com/demo",
            "module example.com/root\n",
            "module example.com/root\nrequire example.com/demo v1.0.0\nrequire example.com/demo v1.1.0\n",
            "module example.com/root\nrequire example.com/demo\n",
        ),
        (
            "maven:org.example:demo",
            "maven.install(artifacts = [])\n",
            "SKIP",
            "SKIP",
        ),
        (
            "nuget:Demo",
            "source https://example.com\n",
            "nuget Demo 1.0.0\nnuget Demo 1.1.0\n",
            "nuget Demo\n",
        ),
    ] {
        let update = UpdateRequest::parse_grammar(selector, "2.0.0").expect("request");
        let (duplicate_owned, malformed_owned) = if duplicate == "SKIP" {
            (
                maven_module("\"org.example:demo:1.0.0\",\n\"org.example:demo:1.1.0\",\n"),
                maven_module("\"org.example:demo:\",\n"),
            )
        } else {
            (duplicate.to_owned(), malformed.to_owned())
        };
        let (duplicate_text, malformed_text) = (duplicate_owned.as_str(), malformed_owned.as_str());
        assert!(
            matches!(
                update.plan_edit(missing),
                Err(EditError::NotFound {
                    manifest: _,
                    package: _
                })
            ),
            "{selector}"
        );
        assert!(
            matches!(
                update.plan_edit(duplicate_text),
                Err(EditError::Ambiguous {
                    count: 2,
                    manifest: _,
                    package: _
                })
            ),
            "{selector}"
        );
        assert!(
            matches!(
                update.plan_edit(malformed_text),
                Err(EditError::UnsupportedManifest {
                    manifest: _,
                    reason: _
                })
            ),
            "{selector}"
        );
    }
    let update = UpdateRequest::parse_grammar("npm:demo", "2.0.0").expect("npm");
    assert!(matches!(
        update.plan_edit("not json"),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
    assert!(matches!(
        update.plan_edit("{\"other\": \"demo\"}"),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    let update_2 = UpdateRequest::parse("bazel:.bazelversion", "2.0.0").expect("bazel");
    assert!(matches!(
        update_2.plan_edit(" \n"),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
}

#[test]
fn widen_preserves_comments_crlf_and_package_boundaries() {
    for (selector, input, expected) in [
        (
            "go:example.com/demo",
            "module example.com/root\n// example.com/demo v9.0.0\nrequire (\n example.com/demo-extra v1.0.0\n example.com/demo v1.2.3-beta+build // indirect\n)\n",
            "module example.com/root\n// example.com/demo v9.0.0\nrequire (\n example.com/demo-extra v1.0.0\n example.com/demo v2.0.0 // indirect\n)\n",
        ),
        (
            "nuget:Demo",
            "# nuget Demo 9.0.0\r\n// keep\r\nnuget Demo.Other 1.0.0\r\n  nuget Demo 1.2.3  # pinned\r\n",
            "# nuget Demo 9.0.0\r\n// keep\r\nnuget Demo.Other 1.0.0\r\n  nuget Demo 2.0.0  # pinned\r\n",
        ),
        ("nuget:Demo", "nuget Demo 1.2.3", "nuget Demo 2.0.0"),
    ] {
        let update = UpdateRequest::parse_grammar(selector, "2.0.0").expect("request");
        assert_eq!(update.plan_edit(input).expect("edit"), expected);
    }
}

fn steps(lines: &str) -> String {
    format!("jobs:\n  b:\n    steps:\n{lines}")
}

fn widen(source: &str) -> Result<String, EditError> {
    UpdateRequest::parse("github-actions:actions/checkout", &"a".repeat(40))
        .expect("request")
        .plan_edit(source)
}

#[test]
fn workflow_widen_requires_one_nonempty_pin() {
    let sha = "a".repeat(40);
    let update = UpdateRequest::parse("github-actions:actions/checkout", &sha).expect("request");
    assert_eq!(update.target_manifest(), ".github/workflows");
    assert!(matches!(
        update.plan_edit("steps: []\n"),
        Err(EditError::NotFound { manifest, package: _ }) if manifest == ".github/workflows"
    ));
    assert!(matches!(
        update.plan_edit(&steps("      - uses: actions/checkout@\n")),
        Err(EditError::UnsupportedManifest { manifest, reason: _ }) if manifest == ".github/workflows"
    ));
    assert!(matches!(
        update.plan_edit(&steps(
            "      - uses: actions/checkout@v1\n      - uses: actions/checkout@v2\n"
        )),
        Err(EditError::Ambiguous { count: 2, manifest, package: _ }) if manifest == ".github/workflows"
    ));
    assert_eq!(
        update
            .plan_edit(&steps("      - uses: actions/checkout@v1"))
            .expect("edit"),
        steps(&format!("      - uses: actions/checkout@{sha}"))
    );
}

#[test]
fn workflow_widen_keeps_quotes_comments_and_formatting() {
    let sha = "a".repeat(40);
    for (before, after) in [
        (
            "      - uses: \"actions/checkout@OLD\" # pinned\n",
            format!("      - uses: \"actions/checkout@{sha}\" # pinned\n"),
        ),
        (
            "      - uses: 'actions/checkout@OLD'   # v4\n",
            format!("      - uses: 'actions/checkout@{sha}'   # v4\n"),
        ),
        (
            "      - uses: actions/checkout@v4 # v4\n",
            format!("      - uses: actions/checkout@{sha} # v4\n"),
        ),
        (
            "      - {name: x, uses: actions/checkout@v4, with: {a: 1}}\n",
            format!("      - {{name: x, uses: actions/checkout@{sha}, with: {{a: 1}}}}\n"),
        ),
        (
            "      - name: x\n        uses: \"actions/checkout@v4\"\n        with:\n          a: 1\n",
            format!(
                "      - name: x\n        uses: \"actions/checkout@{sha}\"\n        with:\n          a: 1\n"
            ),
        ),
        (
            "      - uses: \"actions\\x2fcheckout@v4\"\n",
            format!("      - uses: \"actions\\x2fcheckout@{sha}\"\n"),
        ),
        (
            "      - uses: actions/checkout/sub@v4\n",
            format!("      - uses: actions/checkout/sub@{sha}\n"),
        ),
        (
            "      - uses: Actions/Checkout@v4\n",
            format!("      - uses: Actions/Checkout@{sha}\n"),
        ),
    ] {
        let source = steps(before);
        let widened = widen(&source).expect(before);
        assert_eq!(widened, steps(&after));
        assert_eq!(widen(&widened).expect("second run"), widened);
    }
    let crlf =
        steps("      - uses: actions/checkout@v4\r\n      - run: x\r\n").replace("\n  ", "\r\n  ");
    let widened = widen(&crlf).expect("crlf");
    assert_eq!(widened, crlf.replace("@v4", &format!("@{sha}")));
}

#[test]
fn workflow_widen_selects_job_level_reusable_workflows() {
    let sha = "a".repeat(40);
    let update = UpdateRequest::parse("github-actions:org/repo", &sha).expect("request");
    let source = "jobs:\n  call:\n    uses: org/repo/.github/workflows/ci.yml@v1 # v1\n    with:\n      a: 1\n";
    assert_eq!(
        update.plan_edit(source).expect("edit"),
        format!(
            "jobs:\n  call:\n    uses: org/repo/.github/workflows/ci.yml@{sha} # v1\n    with:\n      a: 1\n"
        )
    );
    let not_workflow = "jobs:\n  call:\n    uses: org/repo/other/ci.yml@v1\n";
    assert!(matches!(
        update.plan_edit(not_workflow),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    let bare = "jobs:\n  call:\n    uses: org/repo@v1\n";
    assert!(matches!(
        update.plan_edit(bare),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
}

#[test]
fn workflow_widen_ignores_text_that_is_not_a_real_pin() {
    for source in [
        "# - uses: actions/checkout@v1\njobs:\n  b:\n    steps:\n      - run: echo hi\n",
        "jobs:\n  b:\n    steps:\n      - run: |\n          uses: actions/checkout@v1\n          - uses: actions/checkout@v1\n",
        "jobs:\n  b:\n    steps:\n      - run: >\n          uses: actions/checkout@v1\n",
        "jobs:\n  b:\n    steps:\n      - name: uses actions/checkout@v1\n        env:\n          uses: actions/checkout@v1\n",
        "jobs:\n  b:\n    steps:\n      - uses: actions/cache@v1\n      - uses: actions/checkout-extra@v1\n      - uses: my-actions/checkout@v1\n      - uses: actions/checkoutx/sub@v1\n",
        "jobs:\n  b:\n    steps:\n      - uses: ./actions/checkout@v1\n      - uses: docker://actions/checkout@v1\n      - uses: ${{ matrix.action }}@v1\n",
        "steps:\n  - uses: actions/checkout@v1\n",
        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout\n",
    ] {
        assert!(
            matches!(
                widen(source),
                Err(EditError::NotFound {
                    manifest: _,
                    package: _
                })
            ),
            "{source}"
        );
    }
}

#[test]
fn workflow_widen_only_edits_the_real_pin_beside_fake_text() {
    let sha = "a".repeat(40);
    let source = steps(
        "      - run: |\n          uses: actions/checkout@v1\n      # uses: actions/checkout@v1\n      - uses: actions/checkout@v1 # uses: actions/checkout@v1\n",
    );
    let widened = widen(&source).expect("edit");
    assert_eq!(
        widened,
        steps(&format!(
            "      - run: |\n          uses: actions/checkout@v1\n      # uses: actions/checkout@v1\n      - uses: actions/checkout@{sha} # uses: actions/checkout@v1\n"
        ))
    );
}

#[test]
fn workflow_widen_reports_unsupported_yaml_without_edits() {
    for source in [
        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@v1\n  bad: [\n",
        "jobs:\n  b: {\n",
        "jobs:\n  b:\n    steps:\n      - uses: \"actions/checkout@v1\n",
        "x: &s\n  - uses: actions/checkout@v1\njobs:\n  b:\n    steps: *s\n",
        "base: &base\n  uses: actions/checkout@v1\njobs:\n  b:\n    steps:\n      - <<: *base\n",
        "jobs:\n  b:\n    steps:\n      - uses: |\n          actions/checkout@v1\n",
        "jobs:\n  b:\n    steps:\n      - uses: \"actions/checkout@v\\x31\"\n",
    ] {
        assert!(
            matches!(
                widen(source),
                Err(EditError::UnsupportedManifest {
                    manifest: _,
                    reason: _
                })
            ),
            "{source}"
        );
    }
    let aliased_elsewhere =
        "env: &e\n  A: 1\njobs:\n  b:\n    env: *e\n    steps:\n      - uses: actions/cache@v1\n";
    assert!(matches!(
        widen(aliased_elsewhere),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    let aliased_reference = "jobs:\n  a:\n    steps:\n      - uses: &pin actions/checkout@v1\n  b:\n    steps:\n      - uses: *pin\n";
    assert!(matches!(
        widen(aliased_reference),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
}

#[test]
fn workflow_widen_edits_a_step_anchor_once_for_every_alias() {
    let sha = "a".repeat(40);
    let workflow = |checkout: &str| {
        format!(
            "jobs:\n  a:\n    steps:\n      - &checkout\n        uses: actions/checkout@{checkout} # v4\n      - &cache\n        uses: actions/cache@v1\n  b:\n    steps:\n      - *checkout\n      - *cache\n      - uses: actions/upload-artifact@v1\n"
        )
    };
    let parsed = gha::parse_workflow_pins(&workflow("v4")).expect("parse");
    assert!(!parsed.indirect);
    assert_eq!(parsed.pins.len(), 3);
    assert_eq!(widen(&workflow("v4")).expect("edit"), workflow(&sha));
}

#[test]
fn only_yaml_and_yml_are_workflow_files() {
    assert!(gha::workflow_file("ci.yml"));
    assert!(gha::workflow_file("reusable.yaml"));
    assert!(!gha::workflow_file("README.md"));
    assert!(!gha::workflow_file("ci.yml.bak"));
    assert!(!gha::workflow_file("yml"));
}

#[test]
fn parses_single_requirement_shapes() {
    let update = UpdateRequest::parse_grammar("cargo:anyhow", "1.2.3").expect("cargo");
    assert_eq!(update.set, UpdateSet::Cargo);
    assert_eq!(update.package, "anyhow");
    assert!(update.needs_update_refresh());

    let update_2 = UpdateRequest::parse_grammar("npm:react", "1.2.3").expect("npm");
    assert_eq!(update_2.set, UpdateSet::Npm);

    let update_3 = UpdateRequest::parse_grammar("npm:@astrojs/compiler", "1.2.3").expect("scoped");
    assert_eq!(update_3.package, "@astrojs/compiler");

    let update_4 = UpdateRequest::parse("bazel:rules_rust", "0.74.0").expect("bazel module");
    assert_eq!(update_4.target_manifest(), "MODULE.bazel");
    assert!(!update_4.needs_update_refresh());

    let update_5 = UpdateRequest::parse("bazel:.bazelversion", "9.2.0").expect("bazelversion");
    assert_eq!(update_5.target_manifest(), ".bazelversion");

    let update_6 = UpdateRequest::parse("github-actions:actions/checkout", "v4").expect("gha");
    assert_eq!(update_6.set, UpdateSet::GithubActions);
    assert!(!update_6.needs_update_refresh());

    let update_7 = UpdateRequest::parse_grammar("go:example.com/mod", "1.2.3").expect("go");
    assert_eq!(update_7.set, UpdateSet::Go);

    let update_8 = UpdateRequest::parse_grammar("maven:junit:junit", "4.13.2").expect("maven");
    assert_eq!(update_8.set, UpdateSet::Maven);
    assert_eq!(update_8.package, "junit:junit");
    assert!(update_8.needs_update_refresh());

    let update_9 =
        UpdateRequest::parse_grammar("maven:org.junit.jupiter:junit-jupiter-api", "6.1.3")
            .expect("maven jupiter");
    assert_eq!(update_9.package, "org.junit.jupiter:junit-jupiter-api");

    let update_10 = UpdateRequest::parse_grammar("nuget:FSharp.Core", "10.1.201").expect("nuget");
    assert_eq!(update_10.set, UpdateSet::NuGet);
    assert!(update_10.needs_update_refresh());
}

#[test]
fn bare_sets_targets_and_unknown_fail_closed() {
    assert!(matches!(
        UpdateRequest::parse_grammar("cargo", "1.2.3"),
        Err(EditError::BareSet { set: _ })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("//rust/tests/fixtures/hello:hello", "1.2.3"),
        Err(EditError::NotAPackage { target: _ })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("rust/tests/fixtures/hello/Cargo.toml", "1.2.3"),
        Err(EditError::NotAPackage { target: _ })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("crates", "1.2.3"),
        Err(EditError::UnknownSelector { selector: _ })
    ));
    drop(
        UpdateRequest::parse_grammar("nosuchset:example.com/mod", "1.2.3")
            .expect_err("expected an error"),
    );
    assert!(matches!(
        UpdateRequest::parse_grammar("cargo:", "1.2.3"),
        Err(EditError::InvalidPackage {
            set: _,
            package: _,
            reason: _
        })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("", "1.2.3"),
        Err(EditError::Empty)
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("cargo:anyhow", ""),
        Err(EditError::Empty)
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("cargo:bad name", "1.2.3"),
        Err(EditError::InvalidPackage {
            set: _,
            package: _,
            reason: _
        })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("maven", "1.2.3"),
        Err(EditError::BareSet { set: _ })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("nuget", "10.1.201"),
        Err(EditError::BareSet { set: _ })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("maven:junit", "1.2.3"),
        Err(EditError::InvalidPackage {
            set: _,
            package: _,
            reason: _
        })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("maven::artifact", "1.2.3"),
        Err(EditError::InvalidPackage {
            set: _,
            package: _,
            reason: _
        })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("maven:junit:junit:extra", "1.2.3"),
        Err(EditError::InvalidPackage {
            set: _,
            package: _,
            reason: _
        })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("nuget:", "10.1.201"),
        Err(EditError::InvalidPackage {
            set: _,
            package: _,
            reason: _
        })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("cargo:anyhow:extra", "1.2.3"),
        Err(EditError::InvalidPackage {
            set: _,
            package: _,
            reason: _
        })
    ));
}

#[test]
fn invalid_versions_fail_without_widen() {
    assert!(matches!(
        UpdateRequest::parse_grammar("cargo:anyhow", "not-a-version!!!"),
        Err(EditError::Version(_))
    ));
    assert!(matches!(
        UpdateRequest::parse("github-actions:actions/checkout", "bad tag"),
        Err(EditError::Version(_))
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("maven:junit:junit", "not-a-version!!!"),
        Err(EditError::Version(_))
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("nuget:FSharp.Core", "not-a-version!!!"),
        Err(EditError::Version(_))
    ));
}

#[test]
fn summary_names_selector_version_and_next_step() {
    let update = UpdateRequest::parse_grammar("cargo:anyhow", "1.2.3").expect("cargo");
    let summary = update.summary().expect("summary");
    assert!(summary.contains("cargo:anyhow"), "{summary}");
    assert!(summary.contains("1.2.3"), "{summary}");
    assert!(summary.contains("dx update cargo"), "{summary}");
    assert!(summary.contains("automatically"), "{summary}");
    let update_2 = UpdateRequest::parse("bazel:rules_rust", "0.74.0").expect("bazel");
    assert!(
        update_2.summary().expect("summary").contains("flag-diff"),
        "{summary}"
    );
    let update_3 = UpdateRequest::parse_grammar("maven:junit:junit", "4.13.3").expect("maven");
    assert!(
        update_3
            .summary()
            .expect("summary")
            .contains("dx update maven"),
        "{summary}"
    );
    assert!(
        update_3
            .summary()
            .expect("summary")
            .contains("automatically"),
        "{summary}"
    );
    let update_4 = UpdateRequest::parse_grammar("nuget:FSharp.Core", "10.1.202").expect("nuget");
    assert!(
        update_4
            .summary()
            .expect("summary")
            .contains("dx update nuget"),
        "{summary}"
    );
}

#[test]
fn refresh_selector_chains_automatically_per_set() {
    let update = UpdateRequest::parse_grammar("cargo:anyhow", "1.2.3").expect("cargo");
    assert_eq!(update.refresh_selector(), "cargo");
    assert!(update.needs_update_refresh());
    let update_2 = UpdateRequest::parse_grammar("npm:jest", "30.3.0").expect("npm");
    assert_eq!(update_2.refresh_selector(), "npm:jest");
    assert!(update_2.needs_update_refresh());
    let update_3 = UpdateRequest::parse_grammar("npm:@astrojs/compiler", "1.2.3").expect("scoped");
    assert_eq!(update_3.refresh_selector(), "npm:@astrojs/compiler");
    let update_4 = UpdateRequest::parse_grammar("go:example.com/mod", "1.2.3").expect("go");
    assert_eq!(update_4.refresh_selector(), "go");
    assert!(update_4.needs_update_refresh());
    let update_5 = UpdateRequest::parse_grammar("maven:junit:junit", "4.13.2").expect("maven");
    assert_eq!(update_5.refresh_selector(), "maven");
    assert!(update_5.needs_update_refresh());
    let update_6 = UpdateRequest::parse_grammar("nuget:FSharp.Core", "10.1.201").expect("nuget");
    assert_eq!(update_6.refresh_selector(), "nuget");
    assert!(update_6.needs_update_refresh());
    let update_7 = UpdateRequest::parse("bazel:rules_rust", "0.74.0").expect("bazel");
    assert_eq!(update_7.refresh_selector(), "");
    assert!(!update_7.needs_update_refresh());
    let sha = "3d3c42e5aac5ba805825da76410c181273ba90b1";
    let update_8 = UpdateRequest::parse("github-actions:actions/checkout", sha).expect("gha");
    assert_eq!(update_8.refresh_selector(), "");
    assert!(!update_8.needs_update_refresh());
}

#[test]
fn refresh_selector_is_the_set_name_plus_the_package_for_npm_only() {
    let cases = [
        ("cargo:anyhow", "1.2.3"),
        ("npm:jest", "30.3.0"),
        ("go:example.com/mod", "1.2.3"),
        ("maven:junit:junit", "4.13.2"),
        ("nuget:FSharp.Core", "10.1.201"),
        ("ruby:rake", "13.2.1"),
        ("composer:psr/log", "3.0.2"),
        ("bazel:rules_rust", "0.74.0"),
        (
            "containers:distroless_static",
            "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ),
        (
            "github-actions:actions/checkout",
            "3d3d42e5aac5ba805825da76410c181273ba90b1",
        ),
        ("pins:ruby/pins.json", "3.4.1"),
    ];
    for (selector, version) in cases {
        let update = UpdateRequest::parse_grammar(selector, version).expect("parse");
        let name = update.set.name();
        let expected = if update.set == UpdateSet::Npm {
            format!("{name}:{}", update.package)
        } else if update.needs_update_refresh() {
            name.to_owned()
        } else {
            String::new()
        };
        assert_eq!(update.refresh_selector(), expected, "{selector}");
    }
}

#[test]
fn edits_rewrite_exactly_one_requirement() {
    let update = UpdateRequest::parse("bazel:.bazelversion", "9.3.0").expect("bazelversion");
    assert_eq!(update.plan_edit("9.2.0\n").expect("edit"), "9.3.0\n");
    assert_eq!(update.plan_edit("9.2.0").expect("edit"), "9.3.0");
    assert!(matches!(
        update.plan_edit("9.2.0\n9.3.0\n"),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));

    let module = "bazel_dep(name = \"rules_rust\", version = \"0.74.0\")\n\
                  bazel_dep(name = \"gazelle\", version = \"0.54.0\")\n";
    let update_2 = UpdateRequest::parse("bazel:rules_rust", "0.75.0").expect("module");
    let widened = update_2.plan_edit(module).expect("edit");
    assert!(
        widened.contains("name = \"rules_rust\", version = \"0.75.0\""),
        "{widened}"
    );
    assert!(
        widened.contains("name = \"gazelle\", version = \"0.54.0\""),
        "{widened}"
    );
    assert!(matches!(
        update_2.plan_edit("bazel_dep(name = \"other\", version = \"1.0.0\")\n"),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));

    let cargo = "[dependencies]\nanyhow = \"1\"\nserde = \"1\"\n";
    let update_3 = UpdateRequest::parse_grammar("cargo:anyhow", "1.2.3").expect("cargo");
    let widened_2 = update_3.plan_edit(cargo).expect("edit");
    assert!(widened_2.contains("anyhow = \"1.2.3\""), "{widened_2}");
    assert!(widened_2.contains("serde = \"1\""), "{widened_2}");

    let npm =
        "{\n  \"devDependencies\": {\n    \"jest\": \"30.2.0\",\n    \"vue\": \"3.5.42\"\n  }\n}\n";
    let update_4 = UpdateRequest::parse_grammar("npm:jest", "30.3.0").expect("npm");
    let widened_3 = update_4.plan_edit(npm).expect("edit");
    assert!(widened_3.contains("\"jest\": \"30.3.0\""), "{widened_3}");
    assert!(widened_3.contains("\"vue\": \"3.5.42\""), "{widened_3}");
    assert!(matches!(
        update_4.plan_edit("{\n}\n"),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));

    let gomod = "module example.com/root\n\nrequire example.com/mod v1.2.3\n";
    let update_5 = UpdateRequest::parse_grammar("go:example.com/mod", "1.3.0").expect("go");
    let widened_4 = update_5.plan_edit(gomod).expect("edit");
    assert!(widened_4.contains("example.com/mod v1.3.0"), "{widened_4}");

    let module_2 = maven_module(
        "        \"junit:junit:4.13.2\",\n        \"org.junit.jupiter:junit-jupiter-api:6.1.3\",\n",
    );
    let update_6 = UpdateRequest::parse_grammar("maven:junit:junit", "4.13.3").expect("maven");
    let widened_5 = update_6.plan_edit(&module_2).expect("edit");
    assert!(widened_5.contains("\"junit:junit:4.13.3\""), "{widened_5}");
    assert!(
        widened_5.contains("\"org.junit.jupiter:junit-jupiter-api:6.1.3\""),
        "{widened_5}"
    );
    assert!(matches!(
        update_6.plan_edit(&maven_module("")),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));

    let paket = "source https://api.nuget.org/v3/index.json\nframework: net10.0\n\nnuget FSharp.Core 10.1.201\nnuget xunit.v3 4.0.0\n";
    let update_7 = UpdateRequest::parse_grammar("nuget:FSharp.Core", "10.1.202").expect("nuget");
    let widened_6 = update_7.plan_edit(paket).expect("edit");
    assert!(
        widened_6.contains("nuget FSharp.Core 10.1.202"),
        "{widened_6}"
    );
    assert!(widened_6.contains("nuget xunit.v3 4.0.0"), "{widened_6}");
    assert!(matches!(
        update_7.plan_edit("source https://api.nuget.org/v3/index.json\n"),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
}

fn paket_edit(line: &str) -> Result<String, EditError> {
    let update = UpdateRequest::parse_grammar("nuget:Newtonsoft.Json", "13.0.3").expect("nuget");
    update.plan_edit(&format!(
        "source https://api.nuget.org/v3/index.json\n{line}\nnuget Other.Pkg >= 1.0.0\n"
    ))
}

#[test]
fn paket_requirements_are_replaced_as_structured_syntax() {
    let cases = [
        (
            "nuget Newtonsoft.Json 12.0.0",
            "nuget Newtonsoft.Json 13.0.3",
        ),
        (
            "nuget Newtonsoft.Json >= 12.0.0",
            "nuget Newtonsoft.Json 13.0.3",
        ),
        (
            "nuget Newtonsoft.Json >=12.0.0",
            "nuget Newtonsoft.Json 13.0.3",
        ),
        (
            "nuget Newtonsoft.Json ~> 12.0",
            "nuget Newtonsoft.Json 13.0.3",
        ),
        (
            "nuget Newtonsoft.Json >= 12.0.0 < 14.0.0",
            "nuget Newtonsoft.Json 13.0.3",
        ),
        (
            "nuget Newtonsoft.Json >= 12.0.0 prerelease",
            "nuget Newtonsoft.Json 13.0.3 prerelease",
        ),
        (
            "nuget Newtonsoft.Json ~> 12.0 storage: none, copy_local: false # keep 12.0",
            "nuget Newtonsoft.Json 13.0.3 storage: none, copy_local: false # keep 12.0",
        ),
        (
            "  NuGet newtonsoft.json >= 12.0.0 # keep",
            "  NuGet newtonsoft.json 13.0.3 # keep",
        ),
    ];
    for (before, after) in cases {
        let edited = paket_edit(before).unwrap_or_else(|err| panic!("{before}: {err:?}"));
        let expected = format!(
            "source https://api.nuget.org/v3/index.json\n{after}\nnuget Other.Pkg >= 1.0.0\n"
        );
        assert_eq!(edited, expected, "{before}");
    }
}

#[test]
fn paket_edits_touch_only_the_selected_group_declaration() {
    let update = UpdateRequest::parse_grammar("nuget:Newtonsoft.Json", "13.0.3").expect("nuget");
    let paket =
        "group Build\n  nuget Newtonsoft.Json >= 12.0.0\n\ngroup Main\n  nuget Other.Pkg ~> 1.0\n";
    assert_eq!(
        update.plan_edit(paket).expect("edit"),
        "group Build\n  nuget Newtonsoft.Json 13.0.3\n\ngroup Main\n  nuget Other.Pkg ~> 1.0\n"
    );
    let paket_2 = "nuget Newtonsoft.Json >= 12.0.0\ngroup Build\n  nuget Newtonsoft.Json ~> 12.0\n";
    assert!(matches!(
        update.plan_edit(paket_2),
        Err(EditError::Ambiguous {
            count: 2,
            manifest: _,
            package: _
        })
    ));
}

#[test]
fn paket_malformed_requirements_fail_without_edits() {
    for line in [
        "nuget Newtonsoft.Json",
        "nuget Newtonsoft.Json >=",
        "nuget Newtonsoft.Json >= >= 1.0",
        "nuget Newtonsoft.Json >= 12.0.0 < ",
        "nuget Newtonsoft.Json storage: none",
        "nuget Newtonsoft.Json >= 12.0.0 || 13.0",
        "nuget Newtonsoft.Json >=1.0$",
    ] {
        assert!(
            matches!(
                paket_edit(line),
                Err(EditError::UnsupportedManifest {
                    manifest: _,
                    reason: _
                })
            ),
            "{line}"
        );
    }
}

#[test]
fn maven_and_nuget_edits_fail_closed_on_ambiguous_and_prefixes() {
    let module = maven_module("        \"junit:junit:4.13.2\",\n        \"junit:junit:4.13.2\",\n");
    let update = UpdateRequest::parse_grammar("maven:junit:junit", "4.13.3").expect("maven");
    assert!(matches!(
        update.plan_edit(&module),
        Err(EditError::Ambiguous {
            count: 2,
            manifest: _,
            package: _
        })
    ));
    let module_2 = maven_module("        \"junit:junit-jupiter:1.0.0\",\n");
    assert!(matches!(
        update.plan_edit(&module_2),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    let paket = "nuget FSharp.Core 10.1.201\nnuget FSharp.Core 10.1.201\n";
    let update_2 = UpdateRequest::parse_grammar("nuget:FSharp.Core", "10.1.202").expect("nuget");
    assert!(matches!(
        update_2.plan_edit(paket),
        Err(EditError::Ambiguous {
            count: 2,
            manifest: _,
            package: _
        })
    ));
    let paket_2 = "nuget xunit.v3.assert 4.0.0\n";
    let update_3 = UpdateRequest::parse_grammar("nuget:xunit.v3", "4.0.1").expect("nuget prefix");
    assert!(matches!(
        update_3.plan_edit(paket_2),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
}

#[test]
fn cargo_toml_preserves_format_and_fails_closed() {
    let update = UpdateRequest::parse_grammar("cargo:anyhow", "1.2.3").expect("cargo");

    let cargo = "[dependencies]\nanyhow = { version = \"1\", features = [\"derive\"] } # keep\nserde = \"1\"\n";
    let widened = update.plan_edit(cargo).expect("inline");
    assert!(
        widened.contains("anyhow = { version = \"1.2.3\""),
        "{widened}"
    );
    assert!(widened.contains("features = [\"derive\"]"), "{widened}");
    assert!(widened.contains("# keep"), "{widened}");
    assert!(widened.contains("serde = \"1\""), "{widened}");

    let cargo_2 = "[dependencies.anyhow]\nversion = \"1\"\nfeatures = [\"derive\"]\n";
    let widened_2 = update.plan_edit(cargo_2).expect("table");
    assert!(widened_2.contains("version = \"1.2.3\""), "{widened_2}");
    assert!(widened_2.contains("features ="), "{widened_2}");

    let cargo_3 = "[dev-dependencies]\nanyhow = \"1\"\n";
    let widened_3 = update.plan_edit(cargo_3).expect("dev");
    assert!(widened_3.contains("anyhow = \"1.2.3\""), "{widened_3}");

    let cargo_4 = "[dependencies]\nanyhow = \"1\"\n[dev-dependencies]\nanyhow = \"1\"\n";
    assert!(matches!(
        update.plan_edit(cargo_4),
        Err(EditError::Ambiguous {
            count: 2,
            manifest: _,
            package: _
        })
    ));

    let cargo_5 = "[dependencies]\nanyhow = { git = \"https://example.com/repo\", tag = \"v1\" }\n";
    assert!(matches!(
        update.plan_edit(cargo_5),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
    let cargo_6 = "[dependencies]\nanyhow = { path = \"../anyhow\" }\n";
    assert!(matches!(
        update.plan_edit(cargo_6),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));

    let cargo_7 = "[dependencies]\nanyhow = { workspace = true }\n";
    assert!(matches!(
        update.plan_edit(cargo_7),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
    let cargo_8 = "[dependencies]\nanyhow = { optional = true }\n";
    assert!(matches!(
        update.plan_edit(cargo_8),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));

    assert!(matches!(
        update.plan_edit("[dependencies\nanyhow = "),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
    assert!(matches!(
        update.plan_edit("[dependencies]\nserde = \"1\"\n"),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
}

#[test]
fn github_actions_needs_sha_for_tags() {
    let sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let workflow = steps(&format!(
        "      - uses: actions/checkout@{old} # v7\n      - uses: actions/cache@bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb # v6\n",
        old = "3d3c42e5aac5ba805825da76410c181273ba90b1"
    ));
    let update = UpdateRequest::parse("github-actions:actions/checkout", sha).expect("sha");
    let widened = update.plan_edit(&workflow).expect("edit");
    assert!(
        widened.contains(&format!("actions/checkout@{sha}")),
        "{widened}"
    );
    assert!(widened.contains("actions/cache@bbbb"), "{widened}");

    let tag = UpdateRequest::parse("github-actions:actions/checkout", "v5").expect("tag");
    assert!(matches!(
        tag.plan_edit(&workflow),
        Err(EditError::NeedsSha { package: _, tag: _ })
    ));
}

#[test]
fn resolved_tag_rewrites_the_version_comment() {
    let sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let old = "3d3c42e5aac5ba805825da76410c181273ba90b1";
    let workflow = steps(&format!("      - uses: actions/checkout@{old} # v4\n"));
    let tag = UpdateRequest::parse("github-actions:actions/checkout", "v5").expect("tag");
    let resolved = tag.with_resolved_sha(sha).expect("resolved");
    assert_eq!(
        resolved.plan_edit(&workflow).expect("edit"),
        steps(&format!("      - uses: actions/checkout@{sha} # v5\n"))
    );
    let plain = UpdateRequest::parse("github-actions:actions/checkout", sha).expect("sha");
    drop(plain.with_resolved_sha(sha).expect_err("expected an error"));
    assert_eq!(
        plain.plan_edit(&workflow).expect("edit"),
        steps(&format!("      - uses: actions/checkout@{sha} # v4\n"))
    );
}

#[test]
fn cargo_boundary_prefers_exact_table_key() {
    let update = UpdateRequest::parse_grammar("cargo:anyhow", "1.2.3").expect("cargo");
    let cargo = "[dependencies]\nmy-anyhow = \"1\"\n";
    assert!(matches!(
        update.plan_edit(cargo),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    let cargo_2 = "[dependencies]\nmy-anyhow = \"1\"\nanyhow = \"1\"\n";
    let widened = update.plan_edit(cargo_2).expect("exact");
    assert!(widened.contains("anyhow = \"1.2.3\""), "{widened}");
    assert!(widened.contains("my-anyhow = \"1\""), "{widened}");
}

#[test]
fn module_bazel_edits_one_literal_version_token() {
    let update = UpdateRequest::parse("bazel:rules_rust", "0.75.0").expect("module");
    for (before, after) in [
        (
            "bazel_dep(name = \"rules_rust\",version=\"0.74.0\")\n",
            "bazel_dep(name = \"rules_rust\",version=\"0.75.0\")\n",
        ),
        (
            "bazel_dep(name = \"rules_rust\", version   =   \"0.74.0\")\n",
            "bazel_dep(name = \"rules_rust\", version   =   \"0.75.0\")\n",
        ),
        (
            "bazel_dep(\n    version = '0.74.0',  # (pinned)\n    name = 'rules_rust',\n)\n",
            "bazel_dep(\n    version = '0.75.0',  # (pinned)\n    name = 'rules_rust',\n)\n",
        ),
        (
            "# bazel_dep(name = \"rules_rust\", version = \"0.1.0\")\nX = \"bazel_dep(name = 'rules_rust', version = '0.2.0')\"\nbazel_dep(name = \"rules_rust\", version = \"\"\"0.74.0\"\"\", dev_dependency = [1, (2)] != [])\n",
            "# bazel_dep(name = \"rules_rust\", version = \"0.1.0\")\nX = \"bazel_dep(name = 'rules_rust', version = '0.2.0')\"\nbazel_dep(name = \"rules_rust\", version = \"\"\"0.75.0\"\"\", dev_dependency = [1, (2)] != [])\n",
        ),
    ] {
        assert_eq!(
            update
                .plan_edit_outcome(update.target_manifest(), before)
                .expect(before),
            EditPlanOutcome::Changed(after.to_owned())
        );
        assert_eq!(
            update
                .plan_edit_outcome(update.target_manifest(), after)
                .expect(after),
            EditPlanOutcome::Unchanged
        );
    }
    for (source, reason) in [
        (
            "bazel_dep(name = \"rules_rust\", version = V)\n",
            "bazel_dep \"rules_rust\" at line 1 has a computed version",
        ),
        (
            "bazel_dep(name = \"rules_rust\")\n",
            "bazel_dep \"rules_rust\" at line 1 has no version",
        ),
        (
            "bazel_dep(name = NAME, version = \"0.74.0\")\n",
            "bazel_dep at line 1 has no literal name",
        ),
    ] {
        assert_eq!(
            update.plan_edit(source),
            Err(EditError::UnsupportedManifest {
                manifest: "MODULE.bazel".to_owned(),
                reason: reason.to_owned(),
            }),
            "{source}"
        );
    }
    assert!(matches!(
        update.plan_edit("bazel_dep(name = \"rules_rust\", version = \"0.74.0\"\n"),
        Err(EditError::UnsupportedManifest { manifest, reason })
            if manifest == "MODULE.bazel" && reason.contains("does not parse")
    ));
    assert!(matches!(
        update.plan_edit("# bazel_dep(name = \"rules_rust\", version = \"0.74.0\")\n"),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
}

#[test]
fn npm_layouts_change_only_the_selected_requirement() {
    let update = UpdateRequest::parse_grammar("npm:lodash", "4.17.21").expect("npm");
    for (before, after) in [
        (
            r#"{"name":"demo","dependencies":{"lodash":"4.17.20"}}"#,
            r#"{"name":"demo","dependencies":{"lodash":"4.17.21"}}"#,
        ),
        (
            "{\n  \"name\": \"demo\",\n  \"dependencies\": {\n    \"lodash\": \"4.17.20\"\n  }\n}\n",
            "{\n  \"name\": \"demo\",\n  \"dependencies\": {\n    \"lodash\": \"4.17.21\"\n  }\n}\n",
        ),
        (
            "{\"name\":\"lodash\",\"scripts\":{\"lodash\":\"x\"},\"devDependencies\":{\n\"lodash\"\n:\n\"^4\"}}",
            "{\"name\":\"lodash\",\"scripts\":{\"lodash\":\"x\"},\"devDependencies\":{\n\"lodash\"\n:\n\"4.17.21\"}}",
        ),
    ] {
        assert_eq!(update.plan_edit(before).expect("edit"), after, "{before}");
    }
}

#[test]
fn npm_rejects_ambiguous_malformed_and_unselected_shapes() {
    let update = UpdateRequest::parse_grammar("npm:lodash", "4.17.21").expect("npm");
    for source in [
        r#"{"dependencies":{"lodash":"1","lodash":"2"}}"#,
        r#"{"dependencies":{"lodash":"1"},"devDependencies":{"lodash":"2"}}"#,
    ] {
        assert!(
            matches!(
                update.plan_edit(source),
                Err(EditError::Ambiguous {
                    manifest: _,
                    package: _,
                    count: _
                })
            ),
            "{source}"
        );
    }
    for source in [
        r#"{"dependencies":{"lodash":"1"},"dependencies":{"x":"1"}}"#,
        r#"{"dependencies":{"lodash":1}}"#,
        r#"{"dependencies":{"lodash":"1"}"#,
        "[]",
        r#"{"dependencies":[]}"#,
    ] {
        assert!(
            matches!(
                update.plan_edit(source),
                Err(EditError::UnsupportedManifest {
                    manifest: _,
                    reason: _
                })
            ),
            "{source}"
        );
    }
    for source in [
        r#"{"name":"lodash","scripts":{"lodash":"1"}}"#,
        r#"{"dependencies":{"other":"1"}}"#,
    ] {
        assert!(
            matches!(
                update.plan_edit(source),
                Err(EditError::NotFound {
                    manifest: _,
                    package: _
                })
            ),
            "{source}"
        );
    }
}

#[test]
fn pin_parser_reads_structural_uses_only() {
    let source = "jobs:\n  call:\n    uses: o/r/.github/workflows/x.yml@v1\n  b:\n    steps:\n      - uses: a/b@v1\n      - run: |\n          uses: z/y@v1\n";
    let parsed = gha::parse_workflow_pins(source).expect("parse");
    let pins: Vec<_> = parsed
        .pins
        .iter()
        .map(|pin| (pin.kind, pin.value.as_str()))
        .collect();
    assert_eq!(
        pins,
        vec![
            (UsesKind::Job, "o/r/.github/workflows/x.yml@v1"),
            (UsesKind::Step, "a/b@v1"),
        ]
    );
    assert!(!parsed.indirect);
    drop(gha::parse_workflow_pins("a: [").expect_err("expected an error"));
    assert_eq!(gha::split_pin("a/b@v1"), Some(("a/b", "v1")));
    assert_eq!(gha::split_pin("a/b@"), Some(("a/b", "")));
    assert_eq!(gha::split_pin("a/b"), None);
    assert_eq!(gha::split_pin("bad action@v1"), None);
}

#[test]
fn commit_response_resolves_sha_or_fails_closed() {
    let sha40 = "3d3c42e5aac5ba805825da76410c181273ba90b1";
    let sha64 = "9F86D081884C7D659A2FEAA0C55AD015A3BF4F1B2B0B822CD15D6C15B0F00A08";
    assert_eq!(
        gha::resolve_sha_from_commit_response(&format!(
            "{{\"sha\": \"{sha40}\", \"commit\": {{}}}}"
        ))
        .expect("sha40"),
        sha40
    );
    assert_eq!(
        gha::resolve_sha_from_commit_response(&format!("{{\"sha\": \"{sha64}\"}}")).expect("sha64"),
        sha64
    );
    assert!(matches!(
        gha::resolve_sha_from_commit_response(""),
        Err(GhaResolveError::Empty)
    ));
    assert!(matches!(
        gha::resolve_sha_from_commit_response("not json"),
        Err(GhaResolveError::InvalidJson)
    ));
    assert!(matches!(
        gha::resolve_sha_from_commit_response("[1, 2]"),
        Err(GhaResolveError::InvalidJson)
    ));
    assert!(matches!(
        gha::resolve_sha_from_commit_response("{\"commit\": {}}"),
        Err(GhaResolveError::MissingSha)
    ));
    assert!(matches!(
        gha::resolve_sha_from_commit_response(
            "{\"message\": \"Not Found\", \"documentation_url\": \"https://example.com\"}"
        ),
        Err(GhaResolveError::Upstream { message: _ })
    ));
    assert!(matches!(
        gha::resolve_sha_from_commit_response("{\"sha\": \"v5\"}"),
        Err(GhaResolveError::InvalidSha { sha: _ })
    ));
    assert!(matches!(
        gha::resolve_sha_from_commit_response("{\"sha\": null}"),
        Err(GhaResolveError::MissingSha)
    ));
}

#[test]
fn plan_outcome_distinguishes_changed_from_unchanged() {
    let sha = "a".repeat(40);
    let update = UpdateRequest::parse("github-actions:actions/checkout", &sha).expect("request");
    assert!(matches!(
        update.plan_edit_outcome(update.target_manifest(), &steps("      - uses: actions/checkout@v1\n")).expect("changed"),
        EditPlanOutcome::Changed(widened) if widened.contains(&sha)
    ));
    assert!(matches!(
        update
            .plan_edit_outcome(
                update.target_manifest(),
                &steps(&format!("      - uses: actions/checkout@{sha}\n"))
            )
            .expect("unchanged"),
        EditPlanOutcome::Unchanged
    ));
    let cargo = UpdateRequest::parse_grammar("cargo:anyhow", "1.2.3").expect("cargo");
    assert!(matches!(
        cargo
            .plan_edit_outcome(cargo.target_manifest(), "[dependencies]\nanyhow = \"1\"\n")
            .expect("changed"),
        EditPlanOutcome::Changed(_)
    ));
    assert!(matches!(
        cargo
            .plan_edit_outcome(
                cargo.target_manifest(),
                "[dependencies]\nanyhow = \"1.2.3\"\n"
            )
            .expect("unchanged"),
        EditPlanOutcome::Unchanged
    ));
}

#[test]
fn maven_update_keeps_packaging_and_classifier() {
    let update = UpdateRequest::parse_grammar("maven:g:a", "2.0.0").expect("maven");
    for (old, new) in [
        ("g:a:1.0.0", "g:a:2.0.0"),
        ("g:a:jar:1.0.0", "g:a:jar:2.0.0"),
        ("g:a:jar:tests:1.0.0", "g:a:jar:tests:2.0.0"),
    ] {
        for quote in ['"', '\''] {
            let module = maven_module(&format!(
                "        # \"g:a:0.0.1\"\n        \"x:y:1\",\n        {quote}{old}{quote},  # \"g:a:0.0.2\"\n"
            ));
            let expected = maven_module(&format!(
                "        # \"g:a:0.0.1\"\n        \"x:y:1\",\n        {quote}{new}{quote},  # \"g:a:0.0.2\"\n"
            ));
            assert_eq!(update.plan_edit(&module).expect("edit"), expected);
        }
    }
    let compact =
        format!("{MAVEN_HEAD}maven.install(artifacts = [\"g:a:jar:tests:1.0.0\", \"x:y:1\"])\n");
    assert_eq!(
        update.plan_edit(&compact).expect("edit"),
        format!("{MAVEN_HEAD}maven.install(artifacts = [\"g:a:jar:tests:2.0.0\", \"x:y:1\"])\n")
    );
}

#[test]
fn maven_update_rejects_malformed_dynamic_and_ambiguous_without_output() {
    let update = UpdateRequest::parse_grammar("maven:g:a", "2.0.0").expect("maven");
    for artifacts in [
        "\"g:a\"",
        "\"g:a:\"",
        "\"g:a:jar:c:1:extra\"",
        "\"g:a::1.0\"",
    ] {
        let module = format!("{MAVEN_HEAD}maven.install(artifacts = [{artifacts}])\n");
        assert!(
            matches!(
                update.plan_edit(&module),
                Err(EditError::UnsupportedManifest {
                    manifest: _,
                    reason: _
                })
            ),
            "{artifacts}"
        );
    }
    for module in [
        format!("{MAVEN_HEAD}maven.install(artifacts = ARTIFACTS)\n"),
        format!("{MAVEN_HEAD}maven.install(artifacts = [\"g:a:\" + V])\n"),
        format!("{MAVEN_HEAD}maven.install(artifacts = [\"g:a:1.0\"] + EXTRA)\n"),
    ] {
        assert!(
            matches!(
                update.plan_edit(&module),
                Err(EditError::UnsupportedManifest {
                    manifest: _,
                    reason: _
                })
            ),
            "{module}"
        );
    }
    let multiple = format!(
        "{MAVEN_HEAD}maven.install(artifacts = [\"g:a:1.0\"])\nmaven.install(artifacts = [\"g:a:jar:tests:1.0\"])\n"
    );
    assert!(matches!(
        update.plan_edit(&multiple),
        Err(EditError::Ambiguous {
            count: 2,
            manifest: _,
            package: _
        })
    ));
    let commented = format!("{MAVEN_HEAD}maven.install(artifacts = [])  # \"g:a:1.0\"\n");
    assert!(matches!(
        update.plan_edit(&commented),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
}

#[test]
fn go_update_edits_the_requirement_not_the_comment() {
    let update = UpdateRequest::parse_grammar("go:example.com/pkg", "1.2.0").expect("go");
    let input = "module example.com/app\nrequire example.com/pkg v1.0.0 // pinned after v0.9.0\n";
    assert_eq!(
        update.plan_edit(input).expect("edit"),
        "module example.com/app\nrequire example.com/pkg v1.2.0 // pinned after v0.9.0\n"
    );
}

#[test]
fn go_update_ignores_replace_and_exclude_and_rejects_malformed_files() {
    let update = UpdateRequest::parse_grammar("go:example.com/pkg", "1.2.0").expect("go");
    let input = "module example.com/app\nreplace example.com/pkg => example.com/fork v1.0.0\nexclude example.com/pkg v1.1.0\n";
    assert!(matches!(
        update.plan_edit(input),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    assert!(matches!(
        update.plan_edit("module example.com/app\nrequire (\n\texample.com/pkg v1.0.0\n"),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
    let both = "module example.com/app\nrequire example.com/pkg v1.0.0\nrequire (\n\texample.com/pkg v1.1.0\n)\n";
    assert!(matches!(
        update.plan_edit(both),
        Err(EditError::Ambiguous {
            count: 2,
            manifest: _,
            package: _
        })
    ));
}

#[test]
fn configured_bazel_set_targets_its_own_module_bazel() {
    let update = UpdateRequest::parse_configured(
        "bazel-modules",
        "tools/MODULE.bazel",
        "bazel-modules:rules_cc",
        "0.3.0",
    )
    .expect("configured");
    assert_eq!(update.set, UpdateSet::Bazel);
    assert_eq!(update.package, "rules_cc");
    assert_eq!(update.selector, "bazel-modules:rules_cc");
    assert_eq!(update.target_manifest(), "tools/MODULE.bazel");
    assert!(update.needs_update_refresh());
    assert!(update.target().needs_update_refresh());
    assert_eq!(update.target().refresh_command(), "bazel mod deps");
    let summary = update.summary().expect("summary");
    assert!(
        summary.contains("refresh via `bazel mod deps`"),
        "{summary}"
    );
    assert!(!summary.contains("dx update"), "{summary}");
    let builtin = UpdateRequest::parse("bazel:rules_cc", "0.3.0").expect("builtin");
    assert!(!builtin.needs_update_refresh());
    let module = "bazel_dep(name = \"rules_cc\", version = \"0.2.0\")\n";
    assert_eq!(
        update.plan_edit(module).expect("widen"),
        "bazel_dep(name = \"rules_cc\", version = \"0.3.0\")\n"
    );
    assert_eq!(update.plan_edit(module), builtin.plan_edit(module));
}

#[test]
fn configured_bazel_set_rejects_bare_bazelversion_and_bad_names() {
    let parse = |selector: &str, version: &str| {
        UpdateRequest::parse_configured("bazel-modules", "tools/MODULE.bazel", selector, version)
    };
    assert_eq!(parse("", "1.0.0"), Err(EditError::Empty));
    assert_eq!(parse("bazel-modules:rules_cc", ""), Err(EditError::Empty));
    assert_eq!(
        parse("bazel-modules", "1.0.0"),
        Err(EditError::BareSet {
            set: "bazel-modules".to_owned()
        })
    );
    for selector in [
        "bazel-modules:",
        "bazel-modules:a:b",
        "bazel-modules:.bazelversion",
        "bazel-modules:bad!",
    ] {
        assert!(
            matches!(
                parse(selector, "1.0.0"),
                Err(EditError::InvalidPackage {
                    set: "bazel",
                    package: _,
                    reason: _
                })
            ),
            "{selector}"
        );
    }
    assert!(matches!(
        parse("bazel-modules:rules_cc", "not-a-version"),
        Err(EditError::Version(_))
    ));
}

#[test]
fn cargo_errors_name_the_manifest_planned() {
    let cargo = UpdateRequest::parse_grammar("cargo:anyhow", "1.2.3").expect("cargo");
    assert_eq!(
        cargo.plan_edit_outcome("cli/x/Cargo.toml", "[dependencies]\nserde = \"1\"\n"),
        Err(EditError::NotFound {
            manifest: "cli/x/Cargo.toml".to_owned(),
            package: "anyhow".to_owned(),
        })
    );
    assert_eq!(
        cargo.plan_edit_outcome(
            "cli/y/Cargo.toml",
            "[dependencies]\nanyhow = \"1\"\n[dev-dependencies]\nanyhow = \"1\"\n"
        ),
        Err(EditError::Ambiguous {
            manifest: "cli/y/Cargo.toml".to_owned(),
            package: "anyhow".to_owned(),
            count: 2,
        })
    );
    let summary = cargo.summary().expect("summary");
    assert!(summary.contains("cargo:anyhow"), "{summary}");
    assert!(summary.contains("1.2.3"), "{summary}");
    assert!(summary.contains("every manifest"), "{summary}");
}

#[test]
fn a_bazel_update_moves_the_floor_and_the_tested_version_together() {
    let update = UpdateRequest::parse("bazel:rules_cc", "0.3.0").expect("bazel");
    assert_eq!(
        update.plan_edit(SPLIT_DEP).expect("bump"),
        SPLIT_DEP
            .replace("version = \"0.2.0\")", "version = \"0.3.0\")")
            .replace("    version = \"0.2.5\",", "    version = \"0.3.0\",")
    );
    let lower = UpdateRequest::parse("bazel:rules_cc", "0.1.9").expect("bazel");
    assert_eq!(
        lower.plan_edit(SPLIT_DEP).expect("below the floor"),
        SPLIT_DEP
            .replace("version = \"0.2.0\")", "version = \"0.1.9\")")
            .replace("    version = \"0.2.5\",", "    version = \"0.1.9\",")
    );
    let summary = update.summary().expect("summary");
    assert!(summary.contains("bazel:rules_cc"), "{summary}");
    assert!(summary.contains("0.3.0"), "{summary}");
    assert!(summary.contains("flag-diff"), "{summary}");
}

#[test]
fn without_an_override_version_the_bazel_dep_moves_alone() {
    let module = "bazel_dep(name = \"rules_cc\", version = \"0.2.0\")\nsingle_version_override(module_name = \"rules_cc\", patches = [])\n";
    let update = UpdateRequest::parse("bazel:rules_cc", "0.3.0").expect("bazel");
    assert_eq!(
        update.plan_edit(module).expect("dep"),
        module.replace("0.2.0", "0.3.0")
    );
    let plain = "bazel_dep(name = \"rules_cc\", version = \"0.2.0\")\n";
    assert_eq!(
        update.plan_edit(plain).expect("dep"),
        plain.replace("0.2.0", "0.3.0")
    );
}

#[test]
fn a_configured_set_moves_both_versions_the_same_way() {
    let configured = UpdateRequest::parse_configured(
        "bazel-modules",
        "tools/MODULE.bazel",
        "bazel-modules:rules_cc",
        "0.3.0",
    )
    .expect("configured");
    let builtin = UpdateRequest::parse("bazel:rules_cc", "0.3.0").expect("builtin");
    assert_eq!(
        configured.plan_edit(SPLIT_DEP),
        builtin.plan_edit(SPLIT_DEP)
    );
}

#[test]
fn a_maven_update_never_touches_floors_or_overrides() {
    let module = format!("{SPLIT_DEP}{}", maven_module("        \"g:a:1.0.0\",\n"));
    let update = UpdateRequest::parse_grammar("maven:g:a", "2.0.0").expect("maven");
    let widened = update.plan_edit(&module).expect("maven");
    assert!(widened.starts_with(SPLIT_DEP), "{widened}");
    assert_eq!(widened, module.replace("g:a:1.0.0", "g:a:2.0.0"));
}

fn configured(
    kind: ConfiguredKind,
    manifests: &[&str],
    repository: Option<&str>,
    selector: &str,
    version: &str,
) -> Result<UpdateRequest, EditError> {
    let manifests_2: Vec<String> = manifests
        .iter()
        .map(|module| (*module).to_owned())
        .collect();
    UpdateRequest::parse_configured_set(kind, "set", &manifests_2, repository, selector, version)
}

#[test]
fn configured_cargo_maven_and_nuget_parse_their_own_grammar() {
    let cargo = configured(
        ConfiguredKind::Cargo,
        &["a/Cargo.toml", "b/Cargo.toml"],
        Some("crates"),
        "set:serde",
        "2.0.0",
    )
    .expect("cargo");
    assert_eq!(cargo.set, UpdateSet::Cargo);
    assert_eq!(cargo.configured_manifests().expect("manifests").len(), 2);
    assert_eq!(cargo.target().refresh_selector(), "set");
    assert!(cargo.needs_update_refresh());
    assert!(
        cargo
            .summary()
            .expect("summary")
            .contains("every manifest of set set that declares the crate"),
        "{}",
        cargo.summary().expect("summary")
    );
    let maven = configured(
        ConfiguredKind::Maven,
        &["MODULE.bazel"],
        Some("maven"),
        "set:junit:junit",
        "4.13.3",
    )
    .expect("maven");
    assert_eq!(maven.package, "junit:junit");
    let nuget = configured(
        ConfiguredKind::Nuget,
        &["d/paket.dependencies"],
        None,
        "set:Newtonsoft.Json",
        "13.0.3",
    )
    .expect("nuget");
    assert!(!nuget.needs_update_refresh());
    let follow_up = nuget.target().follow_up().expect("follow_up");
    let follow_up_2 = follow_up.expect("nuget names a follow-up");
    assert!(follow_up_2.contains("paket update"), "{follow_up_2}");
    assert!(follow_up_2.contains("dx update set"), "{follow_up_2}");
    assert!(
        nuget.summary().expect("summary").contains("paket update"),
        "{}",
        nuget.summary().expect("summary")
    );
    for kind in [
        ConfiguredKind::Cargo,
        ConfiguredKind::Maven,
        ConfiguredKind::Nuget,
    ] {
        assert_eq!(
            configured(kind, &["m"], Some("r"), "set", "1.0.0"),
            Err(EditError::BareSet {
                set: "set".to_owned()
            })
        );
        assert!(matches!(
            configured(kind, &["m"], Some("r"), "set:", "1.0.0"),
            Err(EditError::InvalidPackage {
                set: _,
                package: _,
                reason: _
            })
        ));
    }
}

#[test]
fn configured_maven_edits_only_the_named_install_and_names_the_manifest() {
    let source = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"one\", artifacts = [\"junit:junit:4.12\"])\nmaven.install(name = \"two\", artifacts = [\"junit:junit:4.11\"])\n";
    let request = configured(
        ConfiguredKind::Maven,
        &["jvm/MODULE.bazel"],
        Some("two"),
        "set:junit:junit",
        "4.13.3",
    )
    .expect("maven");
    assert_eq!(
        request.plan_edit(source).expect("widen"),
        source.replace("junit:junit:4.11", "junit:junit:4.13.3")
    );
    let missing = configured(
        ConfiguredKind::Maven,
        &["jvm/MODULE.bazel"],
        Some("three"),
        "set:junit:junit",
        "4.13.3",
    )
    .expect("maven");
    match missing.plan_edit(source) {
        Err(EditError::NotFound {
            manifest,
            package: _,
        }) => assert_eq!(manifest, "jvm/MODULE.bazel"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn configured_nuget_edit_names_its_paket_dependencies() {
    let request = configured(
        ConfiguredKind::Nuget,
        &["d/paket.dependencies"],
        None,
        "set:Missing",
        "1.0.0",
    )
    .expect("nuget");
    match request.plan_edit("nuget Other 1.0.0\n") {
        Err(EditError::NotFound {
            manifest,
            package: _,
        }) => assert_eq!(manifest, "d/paket.dependencies"),
        other => panic!("{other:?}"),
    }
}

fn ruby_request(package: &str, version: &str) -> UpdateRequest {
    configured(
        ConfiguredKind::Ruby,
        &["app/Gemfile"],
        None,
        &format!("bundle:{package}"),
        version,
    )
    .expect("ruby")
}

#[test]
fn ruby_widen_rewrites_only_the_gem_line_version() {
    let source = "source 'https://rubygems.org'\ngem 'rake', '1.0'\ngem \"rails\", \"~> 7.0\", require: false\ngem 'rake-extra', '1.0'\n";
    let edited = ruby_request("rake", "13.2.1")
        .plan_edit(source)
        .expect("rake");
    assert_eq!(
        edited,
        "source 'https://rubygems.org'\ngem 'rake', '13.2.1'\ngem \"rails\", \"~> 7.0\", require: false\ngem 'rake-extra', '1.0'\n"
    );
    let edited_2 = ruby_request("rails", "7.2.1.1")
        .plan_edit(source)
        .expect("rails");
    assert!(
        edited_2.contains("gem \"rails\", \"~> 7.2.1.1\", require: false\n"),
        "{edited_2}"
    );
    assert!(edited_2.contains("gem 'rake', '1.0'\n"), "{edited_2}");
}

#[test]
fn ruby_widen_refuses_what_it_cannot_rewrite_literally() {
    for source in [
        "gem 'rake'\n",
        "gem 'rake', RAKE_VERSION\n",
        "gem 'rake', '>= 1.0', '< 3'\n",
    ] {
        assert!(
            matches!(
                ruby_request("rake", "2.0").plan_edit(source),
                Err(EditError::UnsupportedManifest {
                    manifest: _,
                    reason: _
                })
            ),
            "{source}"
        );
    }
    assert!(matches!(
        ruby_request("rake", "2.0").plan_edit("gem 'other', '1.0'\n"),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    assert!(matches!(
        ruby_request("rake", "2.0").plan_edit("gem 'rake', '1.0'\ngem 'rake', '1.1'\n"),
        Err(EditError::Ambiguous {
            count: 2,
            manifest: _,
            package: _
        })
    ));
}

#[test]
fn ruby_versions_are_dotted_numbers() {
    assert!(
        UpdateRequest::parse_configured_set(
            ConfiguredKind::Ruby,
            "bundle",
            &["Gemfile".to_owned()],
            None,
            "bundle:rake",
            "1.0.0.rc1",
        )
        .is_err()
    );
}

fn cpan_request(module: &str, version: &str) -> Result<UpdateRequest, EditError> {
    configured(
        ConfiguredKind::Cpan,
        &["app/cpanfile"],
        None,
        &format!("set:{module}"),
        version,
    )
}

#[test]
fn cpan_edit_keeps_the_operator_and_quotes() {
    let request = cpan_request("Text::CSV", "2.06").expect("cpan");
    assert_eq!(request.package, "Text::CSV");
    assert_eq!(request.set, UpdateSet::Cpan);
    assert_eq!(
        request.plan_edit(CPANFILE).expect("eq"),
        CPANFILE.replace("== 2.00", "== 2.06")
    );
    let edited = cpan_request("Moo", "v2.5.1")
        .expect("cpan")
        .plan_edit(CPANFILE)
        .expect("ge");
    assert_eq!(edited, CPANFILE.replace(">= 2.003", ">= v2.5.1"));
}

#[test]
fn cpan_refuses_undeclared_and_unversioned_modules() {
    assert!(matches!(
        cpan_request("Other::Mod", "1.0")
            .expect("cpan")
            .plan_edit(CPANFILE),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    assert!(matches!(
        cpan_request("Path::Tiny", "1.0")
            .expect("cpan")
            .plan_edit(CPANFILE),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
}

fn composer_request(package: &str, version: &str) -> UpdateRequest {
    configured(
        ConfiguredKind::Composer,
        &["php/composer.json"],
        None,
        &format!("php:{package}"),
        version,
    )
    .expect("composer")
}

#[test]
fn composer_edit_keeps_the_operator() {
    let edited = composer_request("psr/log", "3.0.2")
        .plan_edit(COMPOSER_JSON)
        .expect("edit");
    assert_eq!(edited, COMPOSER_JSON.replace("^1.1", "^3.0.2"));
}

#[test]
fn composer_edit_reaches_require_dev() {
    let edited = composer_request("phpunit/phpunit", "11.0.0")
        .plan_edit(COMPOSER_JSON)
        .expect("edit");
    assert_eq!(edited, COMPOSER_JSON.replace("~10.0.1", "~11.0.0"));
}

#[test]
fn composer_edit_refuses_undeclared_and_complex_constraints() {
    assert!(matches!(
        composer_request("acme/other", "1.0.0").plan_edit(COMPOSER_JSON),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    let complex = COMPOSER_JSON.replace("^1.1", "^1.1 || ^2.0");
    assert!(matches!(
        composer_request("psr/log", "3.0.0").plan_edit(&complex),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
}

#[test]
fn cpan_versions_are_decimal_or_dotted() {
    for good in ["2.06", "1.002_003", "v1.0.35", "3"] {
        assert!(cpan_request("Moo", good).is_ok(), "{good}");
    }
    for bad in ["1.0.35", "v1", "1.2_3_4", "2.0-rc1", "latest", "^2.0"] {
        assert!(cpan_request("Moo", bad).is_err(), "{bad}");
    }
}

#[test]
fn cpan_selectors_split_at_the_first_colon_only() {
    let request = cpan_request("Text::CSV_XS", "1.0").expect("cpan");
    assert_eq!(request.package, "Text::CSV_XS");
    assert_eq!(request.target().refresh_selector(), "set:Text::CSV_XS");
    drop(cpan_request("Text::", "1.0").expect_err("expected an error"));
    drop(cpan_request("Text:CSV", "1.0").expect_err("expected an error"));
}

fn pub_request(package: &str, version: &str) -> Result<UpdateRequest, EditError> {
    configured(
        ConfiguredKind::Pub,
        &["app/pubspec.yaml"],
        None,
        &format!("set:{package}"),
        version,
    )
}

fn pub_edit(package: &str, version: &str) -> Result<String, EditError> {
    pub_request(package, version)?.plan_edit(PUBSPEC)
}

#[test]
fn pub_edit_keeps_the_caret_range_quotes_and_comment() {
    let request = pub_request("http", "1.3.0").expect("pub");
    assert_eq!(request.set, UpdateSet::Pub);
    assert_eq!(request.target().refresh_selector(), "set:http");
    assert_eq!(
        pub_edit("http", "1.3.0").expect("caret"),
        PUBSPEC.replace("http: ^1.2.0", "http: ^1.3.0")
    );
    assert_eq!(
        pub_edit("path", "1.9.0").expect("range"),
        PUBSPEC.replace("\">=1.8.0 <2.0.0\"", "\">=1.9.0 <2.0.0\"")
    );
    assert_eq!(
        pub_edit("yaml", "3.2.0").expect("exact"),
        PUBSPEC.replace("yaml: 3.1.0 ", "yaml: 3.2.0 ")
    );
}

#[test]
fn pub_edit_reaches_dev_dependencies_but_not_overrides() {
    assert_eq!(
        pub_edit("lints", "5.0.0").expect("dev"),
        PUBSPEC.replace("lints: ^4.0.0", "lints: ^5.0.0")
    );
}

#[test]
fn pub_refuses_undeclared_sdk_and_bad_versions() {
    assert!(matches!(
        pub_edit("other", "1.0.0"),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    assert!(matches!(
        pub_edit("flutter", "1.0.0"),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
    for bad in ["^1.0.0", "1.0", "latest"] {
        assert!(pub_request("http", bad).is_err(), "{bad}");
    }
    drop(pub_request("Http", "1.0.0").expect_err("expected an error"));
}

#[test]
fn containers_update_rewrites_only_the_named_pull_digest() {
    let new = format!("sha256:{}", "b".repeat(64));
    let update = UpdateRequest::parse("containers:distroless_cc", &new).expect("parse");
    assert_eq!(update.target_manifest(), "MODULE.bazel");
    let out = update.plan_edit(OCI_MODULE).expect("edit");
    assert_eq!(
        out,
        OCI_MODULE
            .replacen(&"1".repeat(64), &"b".repeat(64), 2)
            .replacen(&"b".repeat(64), &"1".repeat(64), 1)
    );
    let missing = UpdateRequest::parse("containers:nope", &new).expect("parse");
    drop(
        missing
            .plan_edit(OCI_MODULE)
            .expect_err("expected an error"),
    );
}

#[test]
fn containers_update_refuses_tags_and_short_digests() {
    for bad in ["latest", "sha256:abc", "v1.2.3"] {
        assert!(
            UpdateRequest::parse("containers:distroless_cc", bad).is_err(),
            "{bad}"
        );
    }
}

fn cabal_request(package: &str, version: &str) -> Result<UpdateRequest, EditError> {
    configured(
        ConfiguredKind::Cabal,
        &["hs/app.cabal"],
        None,
        &format!("set:{package}"),
        version,
    )
}

fn cabal_edit(package: &str, version: &str) -> Result<String, EditError> {
    cabal_request(package, version)?.plan_edit(CABAL)
}

#[test]
fn cabal_edit_rewrites_the_bound_of_the_package() {
    let request = cabal_request("safe", "0.3.22").expect("cabal");
    assert_eq!(request.set, UpdateSet::Cabal);
    assert_eq!(
        cabal_edit("safe", "0.3.22").expect("exact"),
        CABAL.replace("safe ==0.3.21", "safe ==0.3.22")
    );
    assert_eq!(
        cabal_edit("aeson", "2.3.0.0").expect("caret"),
        CABAL.replace("^>=2.2.0.0", "^>=2.3.0.0")
    );
    assert_eq!(
        cabal_edit("containers", "0.7.1").expect("wildcard"),
        CABAL.replace("==0.6.*", "==0.7.*")
    );
    assert_eq!(
        cabal_edit("split", "0.2.6").expect("second stanza"),
        CABAL.replace("split ==0.2.5", "split ==0.2.6")
    );
}

#[test]
fn cabal_edit_moves_the_upper_bound_of_a_range() {
    let source = "library\n  build-depends: base >=4.18 && <4.21\n";
    assert_eq!(
        cabal_request("base", "4.22.0.0")
            .expect("cabal")
            .plan_edit(source)
            .expect("range"),
        "library\n  build-depends: base >=4.18 && <4.23\n"
    );
}

#[test]
fn cabal_edit_reads_short_versions_for_the_upper_bound() {
    let source = "library\n  build-depends: base >=4.18 && <4.21\n";
    let upper = |version: &str| {
        cabal_request("base", version)
            .expect("cabal")
            .plan_edit(source)
            .expect("range")
    };
    assert_eq!(upper("4.22"), upper("4.22.0"));
    assert_eq!(upper("4.22.0.0"), upper("4.22.0"));
    assert_eq!(upper("5"), "library\n  build-depends: base >=4.18 && <6\n");
}

#[test]
fn cabal_refuses_undeclared_unbounded_and_repeated_packages() {
    assert!(matches!(
        cabal_edit("missing", "1.0"),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    assert!(matches!(
        cabal_edit("text", "2.2"),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
    assert!(matches!(
        cabal_edit("base", "4.20"),
        Err(EditError::Ambiguous {
            count: 2,
            manifest: _,
            package: _
        })
    ));
    drop(cabal_request("safe", "^0.3").expect_err("expected an error"));
}

fn swift_edit(package: &str, version: &str) -> Result<String, EditError> {
    configured(
        ConfiguredKind::SwiftPm,
        &["app/Package.swift"],
        None,
        &format!("set:{package}"),
        version,
    )?
    .plan_edit(PACKAGE_SWIFT)
}

#[test]
fn swiftpm_edit_rewrites_from_and_exact_by_identity() {
    let request = configured(
        ConfiguredKind::SwiftPm,
        &["app/Package.swift"],
        None,
        "set:swift-argument-parser",
        "1.3.0",
    )
    .expect("swiftpm");
    assert_eq!(request.set, UpdateSet::SwiftPm);
    assert_eq!(
        request.target().refresh_selector(),
        "set:swift-argument-parser"
    );
    assert_eq!(
        swift_edit("swift-argument-parser", "1.3.0").expect("from"),
        PACKAGE_SWIFT.replace("from: \"1.2.0\"", "from: \"1.3.0\"")
    );
    assert_eq!(
        swift_edit("vapor", "4.1.0").expect("exact"),
        PACKAGE_SWIFT.replace("exact: \"4.0.0\"", "exact: \"4.1.0\"")
    );
}

#[test]
fn swiftpm_refuses_branch_revision_undeclared_and_bad_versions() {
    for pinned in ["swift-log", "swift-nio"] {
        assert!(matches!(
            swift_edit(pinned, "1.0.0"),
            Err(EditError::UnsupportedManifest {
                manifest: _,
                reason: _
            })
        ));
    }
    assert!(matches!(
        swift_edit("other", "1.0.0"),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    drop(swift_edit("vapor", "latest").expect_err("expected an error"));
    drop(swift_edit("a/b", "1.0.0").expect_err("expected an error"));
}

fn opam_request(package: &str, version: &str) -> Result<UpdateRequest, EditError> {
    configured(
        ConfiguredKind::Opam,
        &["app/app.opam"],
        None,
        &format!("set:{package}"),
        version,
    )
}

#[test]
fn opam_edit_keeps_the_operator_and_filters() {
    let request = opam_request("astring", "0.8.10").expect("opam");
    assert_eq!(request.set, UpdateSet::Opam);
    assert_eq!(
        request.plan_edit(OPAM).expect("ge"),
        OPAM.replace("\"0.8.5\"", "\"0.8.10\"")
    );
    let filtered = opam_request("cmdliner", "1.3.0")
        .expect("opam")
        .plan_edit(OPAM)
        .expect("filtered");
    assert_eq!(filtered, OPAM.replace("\"1.1.0\"", "\"1.3.0\""));
    let tail = opam_request("alcotest", "1.8.0~rc1")
        .expect("opam")
        .plan_edit(OPAM)
        .expect("filter first");
    assert_eq!(tail, OPAM.replace("\"1.7.0\"", "\"1.8.0~rc1\""));
}

#[test]
fn opam_refuses_undeclared_and_unconstrained_packages() {
    assert!(matches!(
        opam_request("lwt", "5.7.0").expect("opam").plan_edit(OPAM),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    for package in ["dune", "fmt"] {
        assert!(
            matches!(
                opam_request(package, "1.0.0")
                    .expect("opam")
                    .plan_edit(OPAM),
                Err(EditError::UnsupportedManifest {
                    manifest: _,
                    reason: _
                })
            ),
            "{package}"
        );
    }
}

#[test]
fn opam_versions_start_with_a_digit() {
    for good in ["1.2.0", "0.9.0~rc1", "2.0+dev", "5"] {
        assert!(opam_request("astring", good).is_ok(), "{good}");
    }
    for bad in ["v1.0", "latest", ">=1.0", "1 0"] {
        assert!(opam_request("astring", bad).is_err(), "{bad}");
    }
}

fn julia_edit(package: &str, version: &str) -> Result<String, EditError> {
    configured(
        ConfiguredKind::Julia,
        &["app/Project.toml"],
        None,
        &format!("set:{package}"),
        version,
    )?
    .plan_edit(JULIA_PROJECT)
}

#[test]
fn julia_edit_rewrites_the_compat_entry_keeping_its_operator_and_comment() {
    let request = configured(
        ConfiguredKind::Julia,
        &["app/Project.toml"],
        None,
        "set:Tables",
        "1.4.0",
    )
    .expect("julia");
    assert_eq!(request.set, UpdateSet::Julia);
    assert_eq!(request.target().refresh_selector(), "set:Tables");
    assert_eq!(
        julia_edit("Preferences", "1.6.0").expect("exact"),
        JULIA_PROJECT.replace("\"=1.5.0\"", "\"=1.6.0\"")
    );
    assert_eq!(
        julia_edit("Tables", "1.4.0").expect("bare"),
        JULIA_PROJECT.replace("\"1.2\"", "\"1.4.0\"")
    );
}

#[test]
fn julia_edit_adds_a_missing_compat_entry_and_table() {
    let added = julia_edit("JSON", "0.21.4").expect("add");
    assert!(added.contains("JSON = \"0.21.4\"\n"), "{added}");
    let no_compat = "[deps]\nJSON = \"682c06a0\"\n";
    let request = configured(
        ConfiguredKind::Julia,
        &["Project.toml"],
        None,
        "set:JSON",
        "0.21.4",
    )
    .expect("julia");
    assert_eq!(
        request.plan_edit(no_compat).expect("table"),
        "[deps]\nJSON = \"682c06a0\"\n\n[compat]\nJSON = \"0.21.4\"\n"
    );
}

#[test]
fn julia_edit_refuses_undeclared_packages_and_range_lists() {
    assert!(matches!(
        julia_edit("Missing", "1.0.0"),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    assert!(matches!(
        julia_edit("julia", "1.11.0"),
        Err(EditError::NotFound {
            manifest: _,
            package: _
        })
    ));
    assert!(matches!(
        julia_edit("Dates", "2.0.0"),
        Err(EditError::UnsupportedManifest {
            manifest: _,
            reason: _
        })
    ));
}

#[test]
fn pins_request_targets_the_file_and_plans_the_resolved_text() {
    let update =
        UpdateRequest::parse("pins:powershell/toolchain/pins.json", "v7.6.0").expect("pins");
    assert_eq!(update.target_manifest(), "powershell/toolchain/pins.json");
    assert_eq!(update.version, WidenVersion::Release("7.6.0".to_owned()));
    assert!(matches!(
        update.plan_edit("{}\n"),
        Err(EditError::PinsUnresolved { package: _ })
    ));
    let resolved = update.with_resolved_pins("{\"version\": \"7.6.0\"}\n".to_owned());
    assert_eq!(
        resolved.plan_edit_outcome("powershell/toolchain/pins.json", "{}\n"),
        Ok(EditPlanOutcome::Changed(
            "{\"version\": \"7.6.0\"}\n".to_owned()
        ))
    );
}

#[test]
fn pins_selectors_refuse_paths_outside_the_workspace() {
    for bad in [
        "pins:../pins.json",
        "pins:/etc/pins.json",
        "pins:a/b.json",
        "pins:a//pins.json",
        "pins:a/pins.json#",
        "pins:a/pins.json#x/y",
        "pins:a/b.json#x",
    ] {
        assert!(UpdateRequest::parse(bad, "1.0.0").is_err(), "{bad}");
    }
    drop(UpdateRequest::parse("pins:a/pins.json", "latest").expect_err("expected an error"));
}

#[test]
fn pins_archive_request_targets_the_file_of_the_archive() {
    let update = UpdateRequest::parse("pins:dart/pins.json#rules_dart", "0.9.2").expect("pins");
    assert_eq!(update.target_manifest(), "dart/pins.json");
    assert_eq!(update.package, "dart/pins.json#rules_dart");
}
