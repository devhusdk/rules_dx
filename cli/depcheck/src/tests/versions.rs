use super::support::exit_code;
use crate::{
    cmd_consistency, normalize_lower, normalize_py, normalize_snake, satisfies_for,
    satisfies_non_semver, versions_equal,
};
use dx_ecosystems::Language;

#[test]
fn dart_ranges_and_any_are_settled() {
    assert!(satisfies_for(Language::Dart, "^1.2.0", "1.9.0"));
    assert!(!satisfies_for(Language::Dart, "^1.2.0", "2.0.0"));
    assert!(satisfies_for(Language::Dart, ">=1.0.0 <2.0.0", "1.5.0"));
    assert!(!satisfies_for(Language::Dart, ">=1.0.0 <2.0.0", "2.0.0"));
    assert!(satisfies_for(Language::Dart, "*", "3.0.0"));
}

#[test]
fn non_semver_ecosystems_keep_their_own_grammar() {
    for eco in [
        Language::Java,
        Language::Kotlin,
        Language::Scala,
        Language::Csharp,
        Language::Fsharp,
        Language::Cc,
        Language::Ruby,
    ] {
        let name = eco.name();
        assert!(!eco.uses_semver_grammar(), "{name}");
        assert!(!satisfies_for(eco, "^1.2.3", "1.9.0"), "{name}");
        assert!(satisfies_for(eco, "1.0.0", "1.0.0"), "{name}");
        assert!(!satisfies_for(eco, "1.0.0", "1.0.1"), "{name}");
    }
    assert!(!Language::Python.uses_semver_grammar());
    assert!(satisfies_for(Language::Python, ">=8", "8.4.0"));
    assert!(!satisfies_for(Language::Python, ">=8", "7.0.0"));
}

#[test]
fn php_locks_are_ordered_and_matched_as_in_composer() {
    for (spec, locked, want) in [
        (">=2.4.6-p1", "2.4.6", false),
        (">=2.4.6-p1", "2.4.6-p2", true),
        (">2.4.6", "2.4.6-p1", true),
        ("<=2.4.6", "2.4.6-p1", false),
        (">=2.4.6-p2", "2.4.6-p10", true),
        ("2.4.6", "2.4.6-p1", false),
        ("^2.4.6", "2.4.6-p1", true),
        ("^2.0@beta", "2.0.0-beta2", true),
        ("^2.0-beta2", "2.0.0-beta1", false),
        ("^1.2.3", "1.9.0", true),
        ("^1.2 || ^2.0", "2.1.0", true),
        ("^1.2 || ^2.0", "3.0.0", false),
        ("1.0 - 2.0", "2.0.9", true),
        ("1.2.*", "1.3.0", false),
        ("^2.0@dev", "2.1.x-dev", true),
        ("^2.0@dev", "3.x-dev", false),
        ("2.0.x-dev as 2.0.0", "2.0.x-dev", true),
        ("^1.0 || dev-main#0a1b2c", "dev-main", true),
        ("dev-main", "dev-next", false),
        ("dev-main", "1.0.0", false),
        ("*", "dev-main", true),
    ] {
        assert_eq!(
            satisfies_for(Language::Php, spec, locked),
            want,
            "{spec} {locked}"
        );
    }
}

#[test]
fn perl_locks_are_ordered_as_in_perl() {
    for (spec, locked, want) in [
        (">= 1.9", "1.10", false),
        (">= 1.10", "1.9", true),
        (">= 1.2", "v1.200.0", true),
        (">= 1.2", "v1.199.0", false),
        (">= v1.9.0", "v1.10.0", true),
        (">= 1.23", "1.23_01", true),
        (">= 1.05, < 1.5", "1.10", true),
        (">= 1.05, != 1.10, < 2", "1.100", false),
        ("== 1.5", "1.500", true),
        ("== 1.5", "1.50001", false),
        (">= 1.0", "undef", false),
        ("*", "undef", true),
    ] {
        assert_eq!(
            satisfies_for(Language::Perl, spec, locked),
            want,
            "{spec} {locked}"
        );
    }
}

#[test]
fn non_semver_grammar_fallback_arms() {
    assert!(versions_equal("x", "x"));
    assert!(!versions_equal("x", "y"));
    assert!(satisfies_non_semver("~1", "1.0.0"));
    assert!(satisfies_non_semver("~1.x", "1.x"));
    assert!(satisfies_non_semver("<=2.0.0", "1.0.0"));
    assert!(!satisfies_non_semver("<=1.0.0", "2.0.0"));
    assert!(satisfies_non_semver("foo", "foo"));
    assert!(!satisfies_non_semver("foo", "bar"));
}

#[test]
fn non_semver_grammar_reads_four_parts_and_release_flavors() {
    assert!(satisfies_non_semver("~> 7.0.8", "7.0.8.1"));
    assert!(!satisfies_non_semver("~> 7.0.8", "7.1.0"));
    assert!(satisfies_non_semver(">= 1.2.3.4", "1.2.3.5"));
    assert!(!satisfies_non_semver(">= 1.2.3.4", "1.2.3"));
    assert!(satisfies_non_semver(">= 5.6", "5.6.15.Final"));
    assert!(!satisfies_non_semver(">= 8.4", "8.4.0rc1"));
    assert!(!satisfies_non_semver(">= 1.0.0-beta", "1.0.0-alpha"));
    assert!(satisfies_non_semver(">= 1.0.0-alpha", "1.0.0-beta"));
}

#[test]
fn non_semver_grammar_reads_suffixes_semver_rejects() {
    assert!(!satisfies_non_semver(">= 1.2.3-1", "1.2.3"));
    assert!(satisfies_non_semver("~> 1.2", "1.9.0_1"));
    assert!(satisfies_non_semver(">= 1.0", "1.2.3_beta"));
    assert!(satisfies_non_semver(">= 1.x", "1.5.0"));
    assert!(satisfies_non_semver("< 2.*", "1.5.0"));
    assert!(!satisfies_non_semver("1.8.0_292", "1.9.0"));
    assert!(satisfies_non_semver("1.8.0_292", "1.8.0_292"));
    assert!(!satisfies_non_semver("2.0.0_1", "2.5.0"));
    assert!(!satisfies_non_semver("1.0.0-rc.01", "1.5.0"));
}

#[test]
fn non_semver_grammar_settles_caret_and_exact() {
    assert!(satisfies_non_semver("1", "1.0.0"));
    assert!(!satisfies_non_semver("^1.2.3", "1.9.0"));
    assert!(satisfies_non_semver("^1", "1.9.0"));
    assert!(!satisfies_non_semver("1", "0.9.0"));
    assert!(satisfies_non_semver("*", "9.9.9"));
    assert!(satisfies_non_semver("", "1.0.0"));
    assert!(satisfies_non_semver("==1.0.0", "1.0.0"));
    assert!(!satisfies_non_semver("==1.0.0", "1.0.1"));
    assert!(satisfies_non_semver("=1.0.0", "1.0.0"));
    assert!(satisfies_non_semver("30.2.0", "30.2.0"));
    assert!(!satisfies_non_semver("30.2.0", "30.3.0"));
}

#[test]
fn non_semver_grammar_settles_tilde_and_range() {
    for (spec, locked, want) in [
        ("~> 1.0, >= 1.0.3", "1.0.2", false),
        ("~> 1.0, >= 1.0.3", "1.4.0", true),
        (">= 1.0, ~> 1.2", "1.3.0", true),
        (">= 1.0, ~> 1.2", "2.0.0", false),
        (">= 1.0, < 2.0", "2.0.0", false),
    ] {
        assert_eq!(satisfies_non_semver(spec, locked), want, "{spec} {locked}");
    }
    assert!(satisfies_non_semver("~1.2.3", "1.2.9"));
    assert!(!satisfies_non_semver("~1.2.3", "1.3.0"));
    assert!(satisfies_non_semver(">=7", "8.0.0"));
    assert!(!satisfies_non_semver(">=7", "6.0.0"));
    assert!(satisfies_non_semver("v1.2.3", "1.2.3"));
    assert!(satisfies_non_semver("1.2.3", "v1.2.3"));
}

#[test]
fn non_semver_pessimistic_padding_and_prerelease() {
    assert!(satisfies_non_semver("~> 7.0", "7.1.3"), "~> 7.0 7.1.3");
    assert!(!satisfies_non_semver("~> 7.0", "8.0.0"), "~> 7.0 8.0.0");
    assert!(satisfies_non_semver("~> 7.1.3", "7.1.3"), "~> 7.1.3 7.1.3");
    assert!(!satisfies_non_semver("~> 7.1.3", "7.2.0"), "~> 7.1.3 7.2.0");
    assert!(!satisfies_non_semver("~> 7.1.3", "7.1.2"), "~> 7.1.3 7.1.2");
    assert!(!satisfies_non_semver("~1.2.3", "1.2.0"), "~1.2.3 1.2.0");
    assert!(satisfies_non_semver("~1.2.3", "1.2.9"), "~1.2.3 1.2.9");
    assert!(satisfies_non_semver(">=1.2.0", "1.2"), ">=1.2.0 1.2");
    assert!(satisfies_non_semver("<=1.2", "1.2.0"), "<=1.2 1.2.0");
    assert!(
        !satisfies_non_semver(">=2.0.0", "2.0.0-beta"),
        ">=2.0.0 2.0.0-beta"
    );
    assert!(
        !satisfies_non_semver(">=2.0.0", "2.0.0.rc1"),
        ">=2.0.0 2.0.0.rc1"
    );
    assert!(
        satisfies_non_semver(">=33.0.0", "33.0.0-jre"),
        ">=33.0.0 33.0.0-jre"
    );
    assert!(
        !satisfies_non_semver(">= 1.2.0, < 2.0", "2.1.0"),
        ">= 1.2.0, < 2.0 2.1.0"
    );
    assert!(
        satisfies_non_semver(">= 1.2.0, < 2.0", "1.5.0"),
        ">= 1.2.0, < 2.0 1.5.0"
    );
    assert!(!satisfies_non_semver(">1.0", "1.0.0"), ">1.0 1.0.0");
    assert!(satisfies_non_semver(">1.0", "1.0.1"), ">1.0 1.0.1");
    assert!(satisfies_non_semver("~> 7", "7.9"), "~> 7 7.9");
    assert!(satisfies_non_semver("~foo", "foo"), "~foo foo");
    assert!(!satisfies_non_semver(">=foo", "1.0"), ">=foo 1.0");
    assert!(!satisfies_non_semver(">=1.0", "weird"), ">=1.0 weird");
    assert!(!satisfies_non_semver("!=1.0", "1.0"), "!=1.0 1.0");
    assert!(
        satisfies_non_semver(">=2.0.0-beta", "2.0.0-beta"),
        ">=2.0.0-beta 2.0.0-beta"
    );
    assert!(satisfies_for(Language::Ruby, "~> 3.13", "3.13.0"));
}

#[test]
fn normalizes_match_python() {
    assert_eq!(normalize_py("Foo-Bar.Baz"), "foo_bar_baz");
    assert_eq!(normalize_lower("Foo-Bar"), "foo-bar");
    assert_eq!(normalize_snake("Foo-Bar"), "foo_bar");
    assert_eq!(normalize_lower("Example.COM/Foo"), "example.com/foo");
    assert_eq!(normalize_lower("Group:Artifact"), "group:artifact");
    assert_eq!(normalize_lower("Newtonsoft.Json"), "newtonsoft.json");
}

#[test]
fn python_satisfaction_is_pep440() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("pyproject.toml");
    dx_testing::write(
        &man,
        r#"
[project]
name = "hello"
dependencies = ["upper>=1.0,<2.0", "excluded!=1.2", "compatible~=1.4", "any"]
"#,
    );
    let lock = dir.path().join("uv.lock");
    dx_testing::write(
        &lock,
        r#"
version = 1

[[package]]
name = "upper"
version = "2.5.0"
source = { registry = "https://pypi.org/simple" }

[[package]]
name = "excluded"
version = "1.3.0"
source = { registry = "https://pypi.org/simple" }

[[package]]
name = "compatible"
version = "1.5.0"
source = { registry = "https://pypi.org/simple" }

[[package]]
name = "any"
version = "0.1.0rc1"
source = { registry = "https://pypi.org/simple" }
"#,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Python,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("stale lock entry for 'upper'"), "{err}");
    assert!(!err.contains("'excluded'"), "{err}");
    assert!(!err.contains("'compatible'"), "{err}");
    assert!(!err.contains("'any'"), "{err}");
}

#[test]
fn range_not_equal_clause_excludes_only_that_version() {
    assert!(satisfies_non_semver(">=1.0,!=1.5", "1.2"));
    assert!(!satisfies_non_semver(">=1.0,!=1.5", "1.5"));
    assert!(satisfies_non_semver("!=1.5,>=1.0", "1.2"));
}

#[test]
fn semver_ecosystems_delegate_to_semver() {
    for eco in [Language::Rust, Language::Js, Language::Ts, Language::Go] {
        let name = eco.name();
        assert!(eco.uses_semver_grammar(), "{name}");
        assert!(satisfies_for(eco, "^1.2.3", "1.9.0"), "{name} caret");
        assert!(!satisfies_for(eco, "^1.2.3", "2.0.0"), "{name} caret major");
        assert!(satisfies_for(eco, "~1.2.3", "1.2.9"), "{name} tilde");
        assert!(!satisfies_for(eco, "~1.2.3", "1.3.0"), "{name} tilde minor");
        assert!(satisfies_for(eco, "1", "1.0.104"), "{name} bare major");
        assert!(!satisfies_for(eco, "1", "0.9.0"), "{name} bare major");
        assert!(satisfies_for(eco, ">=7", "8.0.0"), "{name} lower bound");
        assert!(!satisfies_for(eco, ">=7", "6.0.0"), "{name} lower bound");
        assert!(satisfies_for(eco, "v1.0.0", "v1.0.0"), "{name} go v prefix");
    }
}

#[test]
fn semver_ecosystems_keep_the_fallback_when_semver_cannot_parse() {
    for eco in [Language::Rust, Language::Js, Language::Ts, Language::Go] {
        assert!(satisfies_for(eco, "foo", "foo"), "{}", eco.name());
        assert!(!satisfies_for(eco, "foo", "bar"), "{}", eco.name());
        assert!(satisfies_for(eco, "", "1.0.0"), "{}", eco.name());
        assert!(satisfies_for(eco, "==1.0.0", "1.0.0"), "{}", eco.name());
        assert!(!satisfies_for(eco, "==1.0.0", "1.0.1"), "{}", eco.name());
    }
}

#[test]
fn versions_equal_pads_trailing_zeros() {
    assert!(versions_equal("4.0.0", "4.0"));
    assert!(versions_equal("2.0", "2.0.0"));
    assert!(versions_equal("1.0.0", "1.0.0"));
    assert!(!versions_equal("4.0.0", "4.1"));
    assert!(!versions_equal("1.0.0-alpha", "1.0.0"));
    assert!(versions_equal("1.0.0+build", "1.0.0+build"));
    assert!(!versions_equal("1.0.0+cpu", "1.0.0+cu118"));
    assert!(versions_equal("7.0.8.1", "7.0.8.1.0"));
}
