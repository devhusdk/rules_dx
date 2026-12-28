use super::configured;
use crate::edit::request::ConfiguredKind;
use crate::edit::request::EditError;
use crate::edit::request::UpdateRequest;
use dx_ecosystems::UpdateSet;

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
        Err(EditError::NotFound { .. })
    ));
    assert!(matches!(
        pub_edit("flutter", "1.0.0"),
        Err(EditError::UnsupportedManifest { .. })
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
fn cabal_edit_refuses_a_package_that_ships_with_ghc() {
    let source = "library\n  build-depends: base >=4.18 && <4.21\n";
    for package in ["base", "ghc-prim", "template-haskell"] {
        let refused = cabal_request(package, "4.22.0.0")
            .expect("cabal")
            .plan_edit(source)
            .expect_err("a boot package");
        assert!(refused.to_string().contains("ships with GHC"), "{refused}");
    }
}

#[test]
fn cabal_edit_moves_the_upper_bound_of_a_range() {
    let source = "library\n  build-depends: text >=4.18 && <4.21\n";
    assert_eq!(
        cabal_request("text", "4.22.0.0")
            .expect("cabal")
            .plan_edit(source)
            .expect("range"),
        "library\n  build-depends: text >=4.18 && <4.23\n"
    );
}

#[test]
fn cabal_edit_reads_short_versions_for_the_upper_bound() {
    let source = "library\n  build-depends: text >=4.18 && <4.21\n";
    let upper = |version: &str| {
        cabal_request("text", version)
            .expect("cabal")
            .plan_edit(source)
            .expect("range")
    };
    assert_eq!(upper("4.22"), upper("4.22.0"));
    assert_eq!(upper("4.22.0.0"), upper("4.22.0"));
    assert_eq!(upper("5"), "library\n  build-depends: text >=4.18 && <6\n");
}

#[test]
fn cabal_edit_reads_bounds_over_lines_and_refuses_what_it_cannot_keep() {
    let plan = |depends: &str| {
        cabal_request("text", "4.22.0.0")
            .expect("cabal")
            .plan_edit(&format!("library\n  build-depends: {depends}\n"))
            .map_err(|error| error.to_string())
    };
    for (before, after) in [
        (
            "text >=4.18\n    && <4.22, safe",
            "text >=4.18 && <4.23, safe",
        ),
        ("text:{a, b} ==4.21, safe", "text:{a, b} ==4.22.0.0, safe"),
        ("text ==4.21 -- kept", "text ==4.22.0.0 -- kept"),
    ] {
        assert_eq!(
            plan(before),
            Ok(format!("library\n  build-depends: {after}\n"))
        );
    }
    for (depends, reason) in [
        ("text >=4.18 -- why\n    && <4.22", "holds a comment"),
        ("safe 1.0, text ==4.21", "\"safe 1.0\""),
    ] {
        let error = plan(depends).expect_err(depends);
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn cabal_refuses_undeclared_unbounded_and_repeated_packages() {
    assert!(matches!(
        cabal_edit("missing", "1.0"),
        Err(EditError::NotFound { .. })
    ));
    assert!(matches!(
        cabal_edit("text", "2.2"),
        Err(EditError::UnsupportedManifest { .. })
    ));
    assert!(matches!(
        cabal_edit("text", "4.20"),
        Err(EditError::UnsupportedManifest { .. })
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
    for package in ["vapor", "github.com/vapor/vapor", "github.com/Vapor/Vapor"] {
        assert_eq!(
            swift_edit(package, "4.1.0").expect("exact"),
            PACKAGE_SWIFT.replace("exact: \"4.0.0\"", "exact: \"4.1.0\"")
        );
    }
}

#[test]
fn swiftpm_refuses_branch_revision_undeclared_and_bad_versions() {
    for pinned in ["swift-log", "swift-nio"] {
        assert!(matches!(
            swift_edit(pinned, "1.0.0"),
            Err(EditError::UnsupportedManifest { .. })
        ));
    }
    for undeclared in ["other", "github.com/other/vapor"] {
        assert!(matches!(
            swift_edit(undeclared, "1.0.0"),
            Err(EditError::NotFound { .. })
        ));
    }
    drop(swift_edit("vapor", "latest").expect_err("expected an error"));
    drop(swift_edit("a/b", "1.0.0").expect_err("expected an error"));
}

const MIX_EXS: &str = r#"defmodule App.MixProject do
  use Mix.Project

  def project do
    [app: :app, version: "0.1.0", deps: deps()]
  end

  defp deps do
    [
      # {:jason, "~> 1.0"},
      {:ecto, "~> 3.11"}, {:ecto_sql, ">= 3.10.0", only: :test},
      {:jason,
       "1.4.0"},
      {:plug, "~> 1.14 or ~> 1.15"},
      {:phoenix, github: "phoenixframework/phoenix"},
      {:mox, "1.0.0", only: :test},
      {:mox, "~> 1.1", only: :dev}
    ]
  end
end
"#;

fn mix_edit(package: &str, version: &str) -> Result<String, EditError> {
    configured(
        ConfiguredKind::Hex,
        &["app/mix.exs"],
        None,
        &format!("set:{package}"),
        version,
    )?
    .plan_edit(MIX_EXS)
}

#[test]
fn hex_edit_keeps_the_operator_and_every_other_line() {
    for (package, version, before, after) in [
        (
            "ecto",
            "3.12.1",
            "{:ecto, \"~> 3.11\"}",
            "{:ecto, \"~> 3.12.1\"}",
        ),
        ("ecto_sql", "3.12.0", "\">= 3.10.0\"", "\">= 3.12.0\""),
        ("jason", "1.4.4", "\"1.4.0\"", "\"1.4.4\""),
    ] {
        assert_eq!(
            mix_edit(package, version).expect(package),
            MIX_EXS.replace(before, after),
            "{package}"
        );
    }
}

#[test]
fn hex_refuses_what_it_cannot_rewrite_to_one_version() {
    for package in ["plug", "phoenix"] {
        assert!(
            matches!(
                mix_edit(package, "1.0.0"),
                Err(EditError::UnsupportedManifest { .. })
            ),
            "{package}"
        );
    }
    assert!(matches!(
        mix_edit("mox", "1.2.0"),
        Err(EditError::Ambiguous { count: 2, .. })
    ));
    assert!(matches!(
        mix_edit("floki", "1.0.0"),
        Err(EditError::NotFound { .. })
    ));
}
