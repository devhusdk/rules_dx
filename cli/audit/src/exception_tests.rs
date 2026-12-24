use super::*;

fn sample() -> RiskException {
    RiskException {
        advisory: "GHSA-aaaa-bbbb-cccc".to_owned(),
        package: "some-copyleft-lib".to_owned(),
        set: "cargo-lock".to_owned(),
        versions: ">=1.2.0, <2.0.0".to_owned(),
        reason: "Legal approved for internal fork.".to_owned(),
        expires: "2027-03-01".to_owned(),
        line: 0,
    }
}

fn finding() -> FindingRef {
    FindingRef {
        advisory: "GHSA-aaaa-bbbb-cccc".to_owned(),
        package: "some-copyleft-lib".to_owned(),
    }
}

#[test]
fn valid_exception_passes_and_applies() {
    let exception = sample();
    validate_exception(&exception, "2026-09-14").expect("valid");
    check_applies(&exception, &[finding()]).expect("applies");
}

#[test]
fn live_exceptions_keep_only_unexpired_entries_of_the_set() {
    let mut expired = sample();
    expired.expires = "2026-01-01".to_owned();
    let mut other_set = sample();
    other_set.set = "oci".to_owned();
    let policy = SecurityPolicy {
        exceptions: vec![sample(), expired, other_set],
        ..SecurityPolicy::default()
    };
    assert_eq!(
        live_exceptions_for_set(&policy, "cargo-lock", "2026-09-14"),
        vec![&sample()]
    );
    assert_eq!(
        live_exceptions_for_set(&policy, "oci", "2026-09-14").len(),
        1
    );
    assert_eq!(
        live_exceptions_for_set(&policy, "npm", "2026-09-14"),
        Vec::<&RiskException>::new()
    );
}

#[test]
fn empty_reason_fails_validation() {
    let mut exception = sample();
    exception.reason = "  ".to_owned();
    assert_eq!(
        validate_exception(&exception, "2026-09-14"),
        Err(ExceptionProblem::MissingField { field: "reason" })
    );
}

#[test]
fn malformed_dates_fail_validation() {
    let mut exception = sample();
    for bad in [
        "2027-3-1",
        "2027/03/01",
        "2027-13-01",
        "2027-02-30",
        "2027-04-31",
        "2027-00-10",
        "2027-01-00",
        "0000-01-01",
        "not-a-date",
    ] {
        exception.expires = bad.to_owned();
        assert!(
            matches!(
                validate_exception(&exception, "2026-09-14"),
                Err(ExceptionProblem::InvalidDate { value: _value })
            ),
            "{bad} must fail"
        );
    }
    drop(validate_exception(&sample(), "today").unwrap_err());
}

#[test]
fn an_expiry_needs_a_real_date_written_as_year_month_day() {
    assert_eq!(check_expiry("2030-01-01", "2029-12-31"), Ok(()));
    for bad in [
        "",
        "2030-1-1",
        "2030-13-01",
        "2030-02-30",
        "20300101",
        "0000-01-01",
    ] {
        assert_eq!(
            check_expiry(bad, "2029-01-01"),
            Err(ExceptionProblem::InvalidDate {
                value: bad.to_owned()
            }),
            "{bad}"
        );
    }
}

#[test]
fn expiry_boundary_fails_on_the_date_itself() {
    let exception = sample();
    assert_eq!(
        validate_exception(&exception, "2027-03-01"),
        Err(ExceptionProblem::Expired {
            expires: "2027-03-01".to_owned(),
            today: "2027-03-01".to_owned(),
        })
    );
    drop(validate_exception(&exception, "2027-03-02").unwrap_err());
    validate_exception(&exception, "2027-02-28").expect("day before passes");
}

#[test]
fn leap_year_february_validates() {
    let mut exception = sample();
    exception.expires = "2028-02-29".to_owned();
    validate_exception(&exception, "2026-09-14").expect("leap day valid");
    exception.expires = "2027-02-29".to_owned();
    drop(validate_exception(&exception, "2026-09-14").unwrap_err());
}

#[test]
fn exception_without_finding_is_obsolete() {
    let exception = sample();
    assert!(is_obsolete(&exception, &[]));
    assert_eq!(
        check_applies(&exception, &[]),
        Err(ExceptionProblem::Obsolete {
            advisory: "GHSA-aaaa-bbbb-cccc".to_owned(),
            package: "some-copyleft-lib".to_owned(),
        })
    );
    let other = FindingRef {
        advisory: "GHSA-xxxx-yyyy-zzzz".to_owned(),
        package: "some-copyleft-lib".to_owned(),
    };
    assert!(is_obsolete(&exception, &[other]));
    assert!(!is_obsolete(&exception, &[finding()]));
}

#[test]
fn version_scopes_match_cargo_flavor_ranges() {
    use crate::vuln::VersionScope::{Affected, Unaffected};
    for (scope, version, want) in [
        (">=1.2.0, <2.0.0", "1.2.0", Affected),
        (">=1.2.0, <2.0.0", "1.9.0", Affected),
        (">=1.2.0, <2.0.0", "1.1.9", Unaffected),
        (">=1.2.0, <2.0.0", "2.0.0", Unaffected),
        ("^1.2.0", "1.9.0", Affected),
        ("^1.2.0", "2.0.0", Unaffected),
        ("~1.2.0", "1.2.9", Affected),
        ("~1.2.0", "1.3.0", Unaffected),
        ("1.2.0", "1.2.0", Affected),
        ("1.2.0", "1.2.1", Affected),
        ("=1.2.0", "1.2.0", Affected),
        ("=1.2.0", "1.2.1", Unaffected),
        ("*", "9.9.9", Affected),
    ] {
        assert_eq!(cargo_assess(scope, version), want, "{scope} {version}");
    }
}

#[test]
fn version_scopes_fail_closed_on_unparseable_input() {
    use crate::vuln::VersionScope::{Incomplete, Unaffected};
    for (scope, version, want) in [
        ("not a range", "1.2.0", Incomplete),
        (">=1.2.0, <2.0.0", "1.2", Incomplete),
        (">=1.2.0, <2.0.0", "banana", Incomplete),
        ("", "1.2.0", Unaffected),
    ] {
        assert_eq!(cargo_assess(scope, version), want, "{scope} {version}");
    }
}

#[test]
fn version_scopes_exclude_prereleases_from_bare_ranges() {
    use crate::vuln::VersionScope::{Affected, Unaffected};
    for (scope, version, want) in [
        (">=1.0.0", "2.0.0-alpha", Unaffected),
        (">=1.0.0-alpha, <2.0.0", "1.0.0-alpha", Affected),
    ] {
        assert_eq!(cargo_assess(scope, version), want, "{scope} {version}");
    }
}

#[test]
fn cargo_edges_pin_star_and_fail_closed_or_hyphen() {
    use crate::vuln::VersionScope::{Affected, Incomplete};
    for (scope, version, want) in [
        ("*", "1.2.3", Affected),
        ("1.0.0 || 2.0.0", "1.0.0", Incomplete),
        ("1.2.3 - 2.3.4", "1.5.0", Incomplete),
        (">=1.0.0 || <0.5.0", "0.4.0", Incomplete),
    ] {
        assert_eq!(cargo_assess(scope, version), want, "{scope} {version}");
    }
}

#[test]
fn npm_ranges_cover_star_or_hyphen_and_prerelease_edges() {
    use crate::vuln::VersionScope::{Affected, Incomplete, Unaffected};
    for (scope, version, want) in [
        ("*", "9.9.9", Affected),
        ("x", "1.2.3", Affected),
        ("1.2.x", "1.2.9", Affected),
        ("1.2.x", "1.3.0", Unaffected),
        ("1.2", "1.2.5", Affected),
        ("1.2", "1.3.0", Unaffected),
        ("1.2.7 || >=1.2.9 <2.0.0", "1.2.7", Affected),
        ("1.2.7 || >=1.2.9 <2.0.0", "1.2.9", Affected),
        ("1.2.7 || >=1.2.9 <2.0.0", "1.5.0", Affected),
        ("1.2.7 || >=1.2.9 <2.0.0", "1.2.8", Unaffected),
        ("1.2.7 || >=1.2.9 <2.0.0", "2.0.0", Unaffected),
        ("1.2.3 - 2.3.4", "1.2.3", Affected),
        ("1.2.3 - 2.3.4", "2.0.0", Affected),
        ("1.2.3 - 2.3.4", "2.3.4", Affected),
        ("1.2.3 - 2.3.4", "1.2.2", Unaffected),
        ("1.2.3 - 2.3.4", "2.3.5", Unaffected),
        ("1.2 - 2.3", "2.3.9", Affected),
        ("1.2 - 2.3", "2.4.0", Unaffected),
        (">=1.2.7 <1.3.0", "1.2.9", Affected),
        (">=1.2.7 <1.3.0", "1.3.0", Unaffected),
        (">=1.2.7, <1.3.0", "1.2.9", Affected),
        ("^1.2.3", "1.9.0", Affected),
        ("^1.2.3", "2.0.0", Unaffected),
        ("~1.2.3", "1.2.9", Affected),
        ("~1.2.3", "1.3.0", Unaffected),
        ("1.2.3", "1.2.3", Affected),
        ("1.2.3", "1.2.4", Unaffected),
        ("v1.2.3", "1.2.3", Affected),
        (">=1.0.0", "2.0.0-alpha", Unaffected),
        (">=1.0.0-alpha, <2.0.0", "1.0.0-alpha", Affected),
        ("", "1.2.3", Unaffected),
        ("not a range", "1.2.3", Incomplete),
        ("1.x.3", "1.2.3", Incomplete),
        ("01.2.3", "1.2.3", Incomplete),
        (">=", "1.2.3", Incomplete),
        ("1.2.3", "", Incomplete),
        ("1.2.3", "banana", Incomplete),
    ] {
        assert_eq!(npm_assess(scope, version), want, "{scope} {version}");
    }
}

#[test]
fn npm_scope_gates_overlong_and_absurd_inputs() {
    let long_scope = "1".repeat(5000);
    let long_version = "1".repeat(300);
    let many = ["1.0.0"; 65].join("||");
    let huge_major = "1".repeat(300);
    let huge_hyphen = format!("{huge_major} - 2.0.0");
    for (scope, version) in [
        (long_scope.as_str(), "1.0.0"),
        ("1.0.0", long_version.as_str()),
        (many.as_str(), "1.0.0"),
        (huge_major.as_str(), "1.0.0"),
        (huge_hyphen.as_str(), "1.5.0"),
    ] {
        assert_eq!(
            npm_assess(scope, version),
            VersionScope::Incomplete,
            "{scope} {version}"
        );
    }
}

#[test]
fn npm_locked_markers_branch_shapes_and_merged_operators() {
    use crate::vuln::VersionScope::{Affected, Incomplete};
    for (scope, version, want) in [
        ("1.2.3", "v1.2.3", Affected),
        ("1.2.3", "=1.2.3", Affected),
        ("1.2.3", "v", Incomplete),
        ("9.9.9 || ", "1.0.0", Incomplete),
        (",", "1.0.0", Incomplete),
        (">= 1.2.3", "1.5.0", Affected),
        ("1 *", "1.5.0", Incomplete),
        ("1.2.3+b", "1.2.3+b", Affected),
        ("+", "1.0.0", Incomplete),
    ] {
        assert_eq!(npm_assess(scope, version), want, "{scope} {version}");
    }
}

#[test]
fn npm_unparseable_scopes_are_incomplete_and_branches_use_three_valued_or() {
    use crate::vuln::VersionScope::{Affected, Incomplete, Unaffected};
    let oversized = "1".repeat(4097);
    let many = ["9.9.9"; 65].join(" || ");
    for (scope, version) in [
        ("1.2.3", "banana"),
        ("not a range", "1.2.3"),
        ("1.x.3", "1.2.3"),
        ("9.9.9 || ", "1.0.0"),
        (oversized.as_str(), "1.0.0"),
        (many.as_str(), "1.0.0"),
        ("2.0.0 || banana", "1.0.0"),
        ("banana - 2.0.0", "2.0.0"),
        ("1.0.0 - banana", "1.0.0"),
        ("1.0.0 banana", "1.0.0"),
        ("1.0.0 - 2.0.0 - 3.0.0", "3.0.0"),
        ("1.2.3", ""),
    ] {
        assert_eq!(npm_assess(scope, version), Incomplete, "{scope} {version}");
    }
    assert_eq!(npm_assess("1.0.0 || banana", "1.0.0"), Affected);
    assert_eq!(npm_assess("", "1.2.3"), Unaffected);
    assert_eq!(npm_assess("<1.0.0 || >=2.0.0", "1.2.3"), Unaffected);
}

#[test]
fn npm_malformed_partials_fail_closed() {
    use crate::vuln::VersionScope::Incomplete;
    for (scope, version, want) in [
        ("1.2.3.4", "1.2.3", Incomplete),
        ("1..2", "1.2.0", Incomplete),
        ("1.x-rc", "1.2.0", Incomplete),
        ("1.2.3-rc_1", "1.2.3", Incomplete),
    ] {
        assert_eq!(npm_assess(scope, version), want, "{scope} {version}");
    }
}

#[test]
fn npm_hyphen_ranges_cover_wildcard_and_partial_ends() {
    use crate::vuln::VersionScope::{Affected, Incomplete};
    for (scope, version, want) in [
        ("* - 2.0.0", "1.5.0", Affected),
        ("1.0.0 - *", "1.5.0", Affected),
        ("* - *", "1.5.0", Incomplete),
        ("banana - 2.0.0", "1.5.0", Incomplete),
        ("1.0.0 - banana", "1.5.0", Incomplete),
        ("1.0.0 - 2.3.4-beta", "2.3.4-beta", Affected),
        ("1.2.3-rc.1 - 2.0.0", "1.2.3-rc.1", Affected),
        ("1.0.0 - 1", "1.0.5", Affected),
    ] {
        assert_eq!(npm_assess(scope, version), want, "{scope} {version}");
    }
}

#[test]
fn npm_comparator_operators_expand_upstream() {
    use crate::vuln::VersionScope::{Affected, Incomplete};
    for (scope, version, want) in [
        ("<=2.0.0", "1.5.0", Affected),
        (">1.2.3", "1.5.0", Affected),
        ("=1.2.3", "1.2.3", Affected),
        ("1.2.3-rc.1", "1.2.3-rc.1", Affected),
        (">=1.2", "1.2.5", Affected),
        ("<=1.2", "1.2.5", Affected),
        ("<=1", "1.5.0", Affected),
        ("<1.2", "1.1.0", Affected),
        (">1.2", "1.3.0", Affected),
        (">1", "2.0.0", Affected),
        (">=^1.0", "1.0.0", Incomplete),
        ("=v", "1.0.0", Incomplete),
        (">*", "1.0.0", Incomplete),
        ("9", "9.0.0", Affected),
    ] {
        assert_eq!(npm_assess(scope, version), want, "{scope} {version}");
    }
}

#[test]
fn npm_caret_and_tilde_expand_each_upstream_branch() {
    use crate::vuln::VersionScope::Affected;
    for (scope, version, want) in [
        ("^1.2.3-rc.1", "1.2.3-rc.1", Affected),
        ("^0.2.3", "0.2.5", Affected),
        ("^0.0.3", "0.0.3", Affected),
        ("^0.0", "0.0.5", Affected),
        ("^0", "0.9.0", Affected),
        ("~1.2.3-rc.1", "1.2.3-rc.1", Affected),
        ("~1", "1.9.0", Affected),
    ] {
        assert_eq!(npm_assess(scope, version), want, "{scope} {version}");
    }
}

#[test]
fn npm_prerelease_comparators_only_allow_prereleases_on_the_same_tuple() {
    use crate::vuln::VersionScope::{Affected, Unaffected};
    for (scope, version, want) in [
        (">=1.0.0-alpha <2.0.0", "1.0.0-alpha", Affected),
        (">=1.0.0-alpha <2.0.0", "1.0.0", Affected),
        (">=1.0.0-alpha <2.0.0", "1.5.0-beta", Unaffected),
        (">=1.0.0 <2.0.0", "1.5.0-beta", Unaffected),
        (">1.2", "1.3.0-beta", Unaffected),
    ] {
        assert_eq!(npm_assess(scope, version), want, "{scope} {version}");
    }
}

#[test]
fn npm_partial_upper_bounds_are_inclusive_of_everything_below_them() {
    use crate::vuln::VersionScope::{Affected, Unaffected};
    for (scope, version, want) in [
        (">1.2", "1.3.0", Affected),
        (">1.2", "1.2.9", Unaffected),
        ("<=1.2", "1.2.9", Affected),
        ("<=1.2", "1.3.0", Unaffected),
    ] {
        assert_eq!(npm_assess(scope, version), want, "{scope} {version}");
    }
}

fn load(text: &str) -> Result<SecurityPolicy, SecurityProblem> {
    load_security(Some(text))
}

fn security_toml(entries: &[RiskException]) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    for entry in entries {
        text.push_str("[[exception]]\n");
        for (key, value) in [
            ("advisory", &entry.advisory),
            ("package", &entry.package),
            ("set", &entry.set),
            ("versions", &entry.versions),
            ("reason", &entry.reason),
            ("expires", &entry.expires),
        ] {
            writeln!(text, "{key} = {value:?}").expect("write to string");
        }
    }
    text
}

#[test]
fn security_toml_loads_every_exception_in_file_order() {
    let mut second = sample();
    second.advisory = "GHSA-dddd-eeee-ffff".to_owned();
    second.package = "another-copyleft-lib".to_owned();
    let text = security_toml(&[sample(), second]);
    let policy = load(&text).expect("loads");
    assert_eq!(policy.exceptions.len(), 2);
    assert_eq!(
        policy.exceptions[0],
        RiskException {
            line: 1,
            ..sample()
        }
    );
    assert_eq!(policy.exceptions[1].advisory, "GHSA-dddd-eeee-ffff");
}

#[test]
fn security_toml_defaults_to_the_shipped_base() {
    let shipped = load_security(None).expect("no file");
    assert_eq!(
        shipped,
        SecurityPolicy {
            fail_on: shipped.fail_on.clone(),
            ..SecurityPolicy::default()
        }
    );
    assert_eq!(load_security(Some("  \n")), Ok(shipped.clone()));
    assert_eq!(load("# no keys\n"), Ok(shipped));
}

#[test]
fn security_toml_rejects_missing_and_unknown_keys() {
    let text = "[[exception]]\npackage = \"p\"\n";
    assert!(matches!(
        load(text),
        Err(SecurityProblem::InvalidToml {
            line: _line,
            message: _message
        })
    ));
    let text_2 = format!("{}\nextra = 1\n", security_toml(&[sample()]));
    assert!(matches!(
        load(&text_2),
        Err(SecurityProblem::InvalidToml {
            line: _line,
            message: _message
        })
    ));
}

#[test]
fn extends_is_an_unknown_key() {
    let error = load("extends = \"base.toml\"\n")
        .expect_err("extends")
        .to_string();
    assert!(error.contains("unknown field `extends`"), "{error}");
    assert!(error.contains("line 1"), "{error}");
}

#[test]
fn security_toml_loads_uncovered_acceptances() {
    let text = "[[uncovered]]\nset = \"powershell\"\nreason = \"r\"\nexpires = \"2027-01-01\"\n";
    let policy = load(text).expect("loads");
    assert_eq!(
        policy.uncovered,
        vec![UncoveredAcceptance {
            set: "powershell".to_owned(),
            reason: "r".to_owned(),
            expires: "2027-01-01".to_owned(),
            line: 1,
        }]
    );
    assert_eq!(policy.exceptions, Vec::<RiskException>::new());
    let text_3 = format!("{text}extra = 1\n");
    assert!(matches!(
        load(&text_3),
        Err(SecurityProblem::InvalidToml {
            line: _line,
            message: _message
        })
    ));
}

#[test]
fn uncovered_acceptances_need_a_reason_and_a_live_expiry() {
    let mut acceptance = UncoveredAcceptance {
        set: "powershell".to_owned(),
        reason: "No Gallery advisory source.".to_owned(),
        expires: "2027-01-01".to_owned(),
        line: 0,
    };
    assert_eq!(validate_uncovered(&acceptance, "2026-10-24"), Ok(()));
    assert_eq!(
        validate_uncovered(&acceptance, "2027-01-01")
            .expect_err("expired")
            .to_string(),
        "uncovered acceptance for powershell expired 2027-01-01 (audit date 2027-01-01); renewal needs review"
    );
    acceptance.expires = "soon".to_owned();
    assert_eq!(
        validate_uncovered(&acceptance, "2026-10-24"),
        Err(ExceptionProblem::UncoveredInvalidDate {
            set: "powershell".to_owned(),
            value: "soon".to_owned(),
        })
    );
    acceptance.reason = " ".to_owned();
    assert_eq!(
        validate_uncovered(&acceptance, "2026-10-24"),
        Err(ExceptionProblem::MissingUncoveredField { field: "reason" })
    );
}

#[test]
fn an_uncovered_entry_names_a_file_or_a_path_pattern() {
    let entry = |set: &str| UncoveredAcceptance {
        set: set.to_owned(),
        reason: "Test data.".to_owned(),
        expires: "2027-01-01".to_owned(),
        line: 0,
    };
    for (set, path, covered) in [
        ("app/Cargo.lock", "app/Cargo.lock", true),
        ("app/[id]/Cargo.lock", "app/[id]/Cargo.lock", true),
        ("app", "app/Cargo.lock", false),
        ("**/testdata/**", "testdata/Cargo.lock", true),
        ("**/testdata/**", "go/testdata/a/b/go.sum", true),
        ("**/testdata/**", "go/testdata2/go.sum", false),
        ("app/*", "app/Cargo.lock", true),
        ("app/*", "app/web/Cargo.lock", false),
        ("{app,web}/Cargo.lock", "web/Cargo.lock", true),
        ("{app,web}/Cargo.lock", "api/Cargo.lock", false),
    ] {
        assert_eq!(entry(set).covers_file(path), covered, "{set} {path}");
        assert_eq!(
            validate_uncovered(&entry(set), "2026-10-24"),
            Ok(()),
            "{set}"
        );
    }
    let problem = validate_uncovered(&entry("app/[*"), "2026-10-24").expect_err("bad pattern");
    assert!(problem.to_string().contains("app/[*"), "{problem}");
}

#[test]
fn every_bad_entry_keeps_its_line_and_label() {
    let text = "\
[[exception]]
advisory = \"GHSA-1\"
package = \"alpha\"
set = \"cargo\"
versions = \"*\"
reason = \"ok\"
expires = \"2000-01-01\"

[[exception]]
advisory = \"GHSA-2\"
package = \"beta\"
set = \"cargo\"
versions = \"*\"
reason = \"ok\"
expires = \"soon\"

[[exception]]
advisory = \"GHSA-3\"
package = \"gamma\"
set = \"cargo\"
versions = \"*\"
reason = \"\"
expires = \"2999-01-01\"
";
    let policy = load(text).expect("loads");
    let found: Vec<(usize, String, bool)> = policy
        .exceptions
        .iter()
        .map(|entry| {
            (
                entry.line,
                entry.entry_label(),
                validate_exception(entry, "2026-01-01").is_err(),
            )
        })
        .collect();
    assert_eq!(
        found,
        vec![
            (1, "GHSA-1 on alpha".to_owned(), true),
            (9, "GHSA-2 on beta".to_owned(), true),
            (17, "GHSA-3 on gamma".to_owned(), true),
        ]
    );
}

#[test]
fn syntax_error_reports_its_line() {
    let error = load("[[exception\n").expect_err("bad toml");
    assert!(
        error.to_string().contains("invalid TOML at line 1"),
        "{error}"
    );
}

#[test]
fn empty_fields_show_as_question_mark() {
    let mut entry = sample();
    entry.advisory.clear();
    assert_eq!(entry.entry_label(), format!("? on {}", entry.package));
}

#[test]
fn the_shipped_base_fails_on_every_kind_and_a_root_list_replaces_it() {
    let base = load_security(None).expect("shipped base");
    for kind in [
        AdvisoryKind::Vulnerability,
        AdvisoryKind::Unsound,
        AdvisoryKind::Unmaintained,
        AdvisoryKind::Notice,
        AdvisoryKind::Yanked,
    ] {
        assert!(base.fails_on(kind), "{kind:?}");
    }
    let with_exception = security_toml(&[sample()]);
    let merged = load_security(Some(&with_exception)).expect("merged");
    assert!(merged.fails_on(AdvisoryKind::Unmaintained));
    assert_eq!(merged.exceptions.len(), 1);
    let own = "fail_on = [\"unsound\"]\n";
    let own_2 = load_security(Some(own)).expect("own list");
    assert_eq!(own_2.fail_on, vec![AdvisoryKind::Unsound]);
    let none = load_security(Some("fail_on = []\n")).expect("empty list");
    for kind in &base.fail_on {
        assert!(
            !none.fails_on(*kind),
            "an empty fail_on still fails on {kind:?}"
        );
    }
}

#[test]
fn unknown_kinds_are_rejected() {
    let withdrawn = load("fail_on = [\"withdrawn\"]\n");
    assert!(matches!(
        withdrawn,
        Err(SecurityProblem::InvalidToml {
            line: _line,
            message: _message
        })
    ));
}
