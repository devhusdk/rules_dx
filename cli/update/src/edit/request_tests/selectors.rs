use crate::edit::request::EditError;
use crate::edit::request::UpdateRequest;
use crate::edit::request::UpdateSet;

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
        Err(EditError::BareSet { .. })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("//rust/tests/fixtures/hello:hello", "1.2.3"),
        Err(EditError::NotAPackage { .. })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("rust/tests/fixtures/hello/Cargo.toml", "1.2.3"),
        Err(EditError::NotAPackage { .. })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("crates", "1.2.3"),
        Err(EditError::UnknownSelector { .. })
    ));
    drop(
        UpdateRequest::parse_grammar("nosuchset:example.com/mod", "1.2.3")
            .expect_err("expected an error"),
    );
    assert!(matches!(
        UpdateRequest::parse_grammar("cargo:", "1.2.3"),
        Err(EditError::InvalidPackage { .. })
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
        Err(EditError::InvalidPackage { .. })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("maven", "1.2.3"),
        Err(EditError::BareSet { .. })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("nuget", "10.1.201"),
        Err(EditError::BareSet { .. })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("maven:junit", "1.2.3"),
        Err(EditError::InvalidPackage { .. })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("maven::artifact", "1.2.3"),
        Err(EditError::InvalidPackage { .. })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("maven:junit:junit:extra", "1.2.3"),
        Err(EditError::InvalidPackage { .. })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("nuget:", "10.1.201"),
        Err(EditError::InvalidPackage { .. })
    ));
    assert!(matches!(
        UpdateRequest::parse_grammar("cargo:anyhow:extra", "1.2.3"),
        Err(EditError::InvalidPackage { .. })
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
    assert!(summary.contains("dx update --apply cargo"), "{summary}");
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
            .contains("dx update --apply maven"),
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
            .contains("dx update --apply nuget"),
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
