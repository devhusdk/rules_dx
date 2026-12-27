use super::configured;
use super::maven_module;
use crate::edit::request::ConfiguredKind;
use crate::edit::request::EditError;
use crate::edit::request::EditPlanOutcome;
use crate::edit::request::UpdateRequest;
use crate::edit::version::VersionError;
use dx_ecosystems::UpdateSet;

const SPLIT_DEP: &str = "# floor: equals tested\nbazel_dep(name = \"rules_cc\", version = \"0.2.0\")\nsingle_version_override(\n    module_name = \"rules_cc\",\n    patches = [\"//patches/rules_cc:fix.patch\"],\n    version = \"0.2.5\",\n)\n";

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
                Err(EditError::InvalidPackage { set: "bazel", .. })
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
        Ok(EditPlanOutcome::Changed(
            "[dependencies]\nanyhow = \"1.2.3\"\n[dev-dependencies]\nanyhow = \"1.2.3\"\n"
                .to_owned()
        ))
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
    assert!(
        follow_up_2.contains("dx update --apply set"),
        "{follow_up_2}"
    );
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
            Err(EditError::InvalidPackage { .. })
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
        Err(EditError::NotFound { manifest, .. }) => assert_eq!(manifest, "jvm/MODULE.bazel"),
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
        Err(EditError::NotFound { manifest, .. }) => assert_eq!(manifest, "d/paket.dependencies"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn versions_that_a_registry_publishes_widen_the_manifest() {
    let module = "bazel_dep(name = \"rules_x\", version = \"7.2\")\n";
    let python = "[project]\ndependencies = [\"packaging>=24.2\"]\n";
    let paket = "source https://api.nuget.org/v3/index.json\nnuget Demo.Lib 1.2.3.4\n";
    let artifacts = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"jvm\", artifacts = [\"org.hamcrest:hamcrest:2.2\"])\n";
    for (kind, selector, version, before, after) in [
        (
            ConfiguredKind::Bazel,
            "set:rules_x",
            "7.3",
            module,
            module.replace("7.2", "7.3"),
        ),
        (
            ConfiguredKind::Bazel,
            "set:rules_x",
            "7.2.0.bcr.1",
            module,
            module.replace("7.2", "7.2.0.bcr.1"),
        ),
        (
            ConfiguredKind::Uv,
            "set:packaging",
            "25.0",
            python,
            python.replace("24.2", "25.0"),
        ),
        (
            ConfiguredKind::Nuget,
            "set:Demo.Lib",
            "1.2.4.1",
            paket,
            paket.replace("1.2.3.4", "1.2.4.1"),
        ),
        (
            ConfiguredKind::Maven,
            "set:org.hamcrest:hamcrest",
            "3.0",
            artifacts,
            artifacts.replace("2.2", "3.0"),
        ),
    ] {
        let request =
            configured(kind, &["manifest"], Some("jvm"), selector, version).expect(selector);
        assert_eq!(request.plan_edit(before), Ok(after), "{selector} {version}");
    }
}

#[test]
fn version_errors_name_the_shape_that_the_set_needs() {
    assert!(matches!(
        configured(
            ConfiguredKind::Uv,
            &["pyproject.toml"],
            None,
            "set:packaging",
            "latest"
        ),
        Err(EditError::Version(VersionError::InvalidPython { .. }))
    ));
    assert!(matches!(
        UpdateRequest::parse("bazel:.bazelversion", "9.3"),
        Err(EditError::Version(VersionError::InvalidSemver { .. }))
    ));
}
