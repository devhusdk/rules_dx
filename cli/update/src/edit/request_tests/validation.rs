use super::maven_module;
use crate::edit::request::EditError;
use crate::edit::request::UpdateRequest;
use crate::edit::request::WidenVersion;
use crate::edit::request::cargo::cargo_set_version;
use crate::edit::request::is_target_shape;
use crate::edit::request::plan_bazelversion;
use crate::edit::request::plan_cargo_toml;
use crate::edit::request::plan_github_workflow;
use crate::edit::request::validate_package;
use dx_ecosystems::UpdateSet;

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
                Err(EditError::UnsupportedManifest { .. })
            ),
            "{body}"
        );
    }
    for source in ["[dependencies]\ndemo = 1\n", "[dependencies]\ndemo = {}\n"] {
        assert!(matches!(
            update.plan_edit(source),
            Err(EditError::UnsupportedManifest { .. })
        ));
    }
    let tag = WidenVersion::GitTag("v2".to_owned());
    assert!(matches!(
        plan_cargo_toml("rust/tests/fixtures/hello/Cargo.toml", "", "demo", &tag),
        Err(EditError::UnsupportedManifest { .. })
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
            configured: None,
            manifest: None,
            package: "demo".to_owned(),
            raw_version: "v2".to_owned(),
            resolved_pins: None,
            resolved_tag: None,
            selector: "demo".to_owned(),
            set,
            version: tag.clone(),
        };
        assert!(matches!(
            request.plan_edit(""),
            Err(EditError::UnsupportedManifest { .. })
        ));
    }
    assert!(matches!(
        plan_bazelversion("1.0.0", &tag),
        Err(EditError::UnsupportedManifest { .. })
    ));
    let semver = WidenVersion::Semver("2.0.0".parse().expect("version"));
    assert!(matches!(
        plan_github_workflow("", "actions/checkout", &semver, None),
        Err(EditError::UnsupportedManifest { .. })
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
        (
            UpdateSet::Composer,
            vec![
                "", "monolog", "/monolog", "acme/", "acme/a/b", "a b/c", "a/b\"c",
            ],
        ),
        (UpdateSet::Ruby, vec!["", "a b", "a\"b", "a/b"]),
        (
            UpdateSet::Cpan,
            vec!["", "Mojo::", "::Base", "Mojo-Base", "a'b"],
        ),
        (UpdateSet::Cabal, vec!["", "a_b", "a, b"]),
        (
            UpdateSet::SwiftPm,
            vec!["", "a/b", "a\"b", "a.com//b", "a.com/b/", "https://a.com/b"],
        ),
        (UpdateSet::Julia, vec!["", "1JSON", "JSON.jl", "a = 1"]),
        (
            UpdateSet::Pub,
            vec!["", "1http", "Http", "http-parser", "a: b"],
        ),
        (UpdateSet::Opam, vec!["", "a.b", "a\"b"]),
        (UpdateSet::Hex, vec!["", "_ecto", "Ecto", "ecto-sql", "a}"]),
        (UpdateSet::Containers, vec!["", "a/b", "a\"b"]),
        (
            UpdateSet::Pins,
            vec![
                "",
                "tools/other.json",
                "/pins.json",
                "../pins.json",
                "./pins.json",
                "tools//pins.json",
                "a b/pins.json",
                "pins.json#",
                "pins.json#a/b",
            ],
        ),
    ] {
        for package in packages {
            assert!(
                matches!(
                    validate_package(set, package),
                    Err(EditError::InvalidPackage { .. })
                ),
                "{}:{package}",
                set.name()
            );
        }
    }
    for (set, package) in [
        (UpdateSet::Composer, "monolog/monolog.x-1_a"),
        (UpdateSet::Ruby, "a-b_c.d"),
        (UpdateSet::Cpan, "Mojo::Base_1"),
        (UpdateSet::Cabal, "unordered-containers"),
        (UpdateSet::SwiftPm, "swift-log_1.x"),
        (UpdateSet::SwiftPm, "github.com/apple/swift-log"),
        (UpdateSet::Julia, "JSON_3"),
        (UpdateSet::Pub, "http_2"),
        (UpdateSet::Opam, "conf-g++_1"),
        (UpdateSet::Hex, "ecto_sql3"),
        (UpdateSet::Containers, "distroless_static-1.x"),
        (UpdateSet::Pins, "tools/lint-1/my_pins.json#ruff.linux"),
    ] {
        validate_package(set, package).expect(package);
    }
}

#[test]
fn a_target_or_a_file_is_told_from_a_package_selector() {
    for target in [
        "unknown:a/b",
        "//x",
        "//:x",
        "@r//:t",
        "@repo",
        "a/b",
        "...",
        "MODULE.bazel",
        ".bazelversion",
        "package.json",
        "Cargo.toml",
    ] {
        assert!(is_target_shape(target).expect("hubs"), "{target}");
    }
    for package in [
        "cargo:anyhow",
        "go:example.com/mod",
        "npm:@scope/name",
        "react",
    ] {
        assert!(!is_target_shape(package).expect("hubs"), "{package}");
    }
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
            matches!(update.plan_edit(missing), Err(EditError::NotFound { .. })),
            "{selector}"
        );
        assert!(
            matches!(
                update.plan_edit(duplicate_text),
                Err(EditError::Ambiguous { count: 2, .. })
            ),
            "{selector}"
        );
        assert!(
            matches!(
                update.plan_edit(malformed_text),
                Err(EditError::UnsupportedManifest { .. })
            ),
            "{selector}"
        );
    }
    let update = UpdateRequest::parse_grammar("npm:demo", "2.0.0").expect("npm");
    assert!(matches!(
        update.plan_edit("not json"),
        Err(EditError::UnsupportedManifest { .. })
    ));
    assert!(matches!(
        update.plan_edit("{\"other\": \"demo\"}"),
        Err(EditError::NotFound { .. })
    ));
    let update_2 = UpdateRequest::parse("bazel:.bazelversion", "2.0.0").expect("bazel");
    assert!(matches!(
        update_2.plan_edit(" \n"),
        Err(EditError::UnsupportedManifest { .. })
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
