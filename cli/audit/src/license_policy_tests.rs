use super::*;
use crate::license_expr::{IdClass, LicenseExpr, TierOutcome, evaluate};
use crate::locks;
use crate::vuln::LockedPackage;
use core::slice;

fn load(body: &str) -> Result<LicensePolicy, PolicyProblem> {
    load_licenses(Some(body))
}

fn shipped() -> LicensePolicy {
    load_licenses(None).expect("shipped base")
}

fn tables() -> PolicyTables {
    PolicyTables {
        permissive: BTreeSet::new(),
        allow: std::iter::once(&"MIT")
            .map(|item| (*item).to_owned())
            .collect(),
        blocked: std::iter::once(&"AGPL-3.0-only")
            .map(|item| (*item).to_owned())
            .collect(),
        deny: std::iter::once(&"GPL-3.0-only")
            .map(|item| (*item).to_owned())
            .collect(),
        review: std::iter::once(&"MPL-2.0")
            .map(|item| (*item).to_owned())
            .collect(),
    }
}

fn exception() -> LicenseException {
    LicenseException {
        expires: "2027-03-01".to_owned(),
        license: "GPL-3.0-only".to_owned(),
        line: 0,
        package: "some-copyleft-lib".to_owned(),
        reason: "Legal approved for internal fork; re-review on major bump.".to_owned(),
        family: "cargo".to_owned(),
        versions: ">=1.2.0, <2.0.0".to_owned(),
    }
}

fn finding() -> LicenseFinding {
    LicenseFinding {
        license: "GPL-3.0-only".to_owned(),
        package: "some-copyleft-lib".to_owned(),
        family: "cargo".to_owned(),
        version: "1.2.0".to_owned(),
    }
}

#[test]
fn single_listed_tables_validate() {
    tables().validate().expect("single listing passes");
}

#[test]
fn identity_in_two_lists_fails() {
    let mut bad = tables();
    bad.deny.extend(["MIT".to_owned()]);
    assert_eq!(
        bad.validate(),
        Err(PolicyProblem::MultiListed {
            identity: "MIT".to_owned()
        })
    );
    let mut bad_2 = tables();
    bad_2.review.extend(["AGPL-3.0-only".to_owned()]);
    assert!(matches!(
        bad_2.validate(),
        Err(PolicyProblem::MultiListed {
            identity: _identity
        })
    ));
}

#[test]
fn set_adjustments_merge_additively_and_conflicts_fail() {
    let tables = tables();
    let additive = FamilyAdjustment {
        review: std::iter::once(&"Unicode-3.0")
            .map(|item| (*item).to_owned())
            .collect(),
        family: "npm-root".to_owned(),
    };
    tables.validate_family(&additive).expect("additive merges");
    for listed in ["MIT", "MPL-2.0", "GPL-3.0-only", "AGPL-3.0-only"] {
        let conflicting = FamilyAdjustment {
            review: core::iter::once(listed.to_owned()).collect(),
            family: "npm-root".to_owned(),
        };
        assert_eq!(
            tables.validate_family(&conflicting),
            Err(PolicyProblem::FamilyConflict {
                identity: listed.to_owned(),
                family: "npm-root".to_owned(),
            })
        );
    }
}

#[test]
fn unlisted_distributables_default_distributed() {
    let distribution = Distribution {
        internal: std::iter::once(&"//tools/internal-admin:binary")
            .map(|item| (*item).to_owned())
            .collect(),
    };
    assert_eq!(
        distribution.tier_of("//tools/internal-admin:binary"),
        Tier::Internal
    );
    assert_eq!(
        distribution.tier_of("//services/payments:image"),
        Tier::Distributed
    );
    assert_eq!(distribution.tier_of("//cli:dx"), Tier::Distributed);
}

#[test]
fn internal_entries_match_as_label_patterns() {
    let tier = |entry: &str, root: &str| {
        Distribution {
            internal: std::iter::once(&entry)
                .map(|item| (*item).to_owned())
                .collect(),
        }
        .tier_of(root)
    };
    for root in [
        "//...",
        "//cli/...",
        "//cli/cli:dx_cli",
        "//:root",
        "@//cli:x",
        "@@//cli/...",
    ] {
        assert_eq!(tier("//...", root), Tier::Internal, "{root}");
    }
    assert_eq!(tier("//...", "@other//a:b"), Tier::Distributed);
    for root in ["//cli:x", "//cli/...", "//cli/cli/...", "//cli/cli:dx"] {
        assert_eq!(tier("//cli/...", root), Tier::Internal, "{root}");
    }
    for root in ["//client:x", "//...", "//other/..."] {
        assert_eq!(tier("//cli/...", root), Tier::Distributed, "{root}");
    }
    for root in ["//cli:x", "//cli:all"] {
        assert_eq!(tier("//cli:all", root), Tier::Internal, "{root}");
    }
    for root in ["//cli/...", "//cli/sub:x"] {
        assert_eq!(tier("//cli:all", root), Tier::Distributed, "{root}");
    }
    assert_eq!(tier("//cli:dx", "//cli:dx"), Tier::Internal);
    assert_eq!(tier("//cli:dx", "//cli:other"), Tier::Distributed);
    assert_eq!(tier("@repo//...", "@repo//a:b"), Tier::Internal);
    assert_eq!(tier("@repo//...", "//a:b"), Tier::Distributed);
    assert_eq!(tier("//...", "cargo"), Tier::Distributed);
}

#[test]
fn promotion_to_distributed_requalifies_under_strict_table() {
    let internal = Distribution {
        internal: std::iter::once(&"//cli:dx")
            .map(|item| (*item).to_owned())
            .collect(),
    };
    let promoted = Distribution::default();
    assert_eq!(internal.tier_of("//cli:dx"), Tier::Internal);
    assert_eq!(promoted.tier_of("//cli:dx"), Tier::Distributed);
    let lookup = |id: &str| match id {
        "MPL-2.0" => IdClass::Review,
        _ => IdClass::Unlisted,
    };
    let denied: fn(&str) -> bool = |_| false;
    let expr = LicenseExpr::Ident("MPL-2.0".to_owned());
    assert_eq!(
        evaluate(&expr, Tier::Internal, &lookup, &denied),
        TierOutcome::Allow
    );
    assert_eq!(
        evaluate(&expr, Tier::Distributed, &lookup, &denied),
        TierOutcome::Review
    );
    let unlisted = LicenseExpr::Ident("MIT".to_owned());
    assert_eq!(
        evaluate(&unlisted, Tier::Internal, &lookup, &denied),
        TierOutcome::Allow
    );
    assert_eq!(
        evaluate(&unlisted, Tier::Distributed, &lookup, &denied),
        TierOutcome::Deny
    );
}

#[test]
fn valid_license_exception_passes_and_applies() {
    validate_license_exception(&exception(), "2026-09-14").expect("valid");
    check_applies(&exception(), &[finding()]).expect("applies");
}

#[test]
fn license_exception_rejects_empty_fields_bad_dates_and_expiry() {
    let mut bad = exception();
    bad.reason = String::new();
    assert_eq!(
        validate_license_exception(&bad, "2026-09-14"),
        Err(PolicyProblem::ExceptionMissingField { field: "reason" })
    );
    let mut bad_3 = exception();
    bad_3.expires = "2027-02-29".to_owned();
    drop(validate_license_exception(&bad_3, "2026-09-14").unwrap_err());
    drop(validate_license_exception(&exception(), "2027-03-01").unwrap_err());
}

#[test]
fn license_exception_without_finding_is_obsolete() {
    assert!(is_obsolete(&exception(), &[]));
    drop(check_applies(&exception(), &[]).unwrap_err());
}

#[test]
fn upgrade_within_range_retains_acceptance_at_identity_match() {
    let upgraded = LicenseFinding {
        version: "1.9.0".to_owned(),
        ..finding()
    };
    assert!(!is_obsolete(&exception(), slice::from_ref(&upgraded)));
    check_applies(&exception(), slice::from_ref(&upgraded)).expect("upgrade retains acceptance");
    assert!(license_exception_covers(&exception(), &upgraded));
}

#[test]
fn out_of_range_versions_do_not_inherit_acceptance() {
    let out_of_range = LicenseFinding {
        version: "2.0.0".to_owned(),
        ..finding()
    };
    assert!(!is_obsolete(&exception(), slice::from_ref(&out_of_range)));
    check_applies(&exception(), slice::from_ref(&out_of_range)).expect("identity still applies");
    assert!(!license_exception_covers(&exception(), &out_of_range));
    let bad_scope = LicenseException {
        line: 0,
        versions: "not a range".to_owned(),
        ..exception()
    };
    assert!(!license_exception_covers(&bad_scope, &finding()));
    let bad_version = LicenseFinding {
        version: "banana".to_owned(),
        ..finding()
    };
    assert!(!license_exception_covers(&exception(), &bad_version));
}

#[test]
fn license_exceptions_read_versions_in_the_syntax_of_their_set() {
    for (family, package, versions, version, covered) in [
        ("cargo", "serde", ">=1.2.0, <2.0.0", "1.9.0", true),
        ("cargo", "serde", ">=1.2.0, <2.0.0", "2.0.0", false),
        ("cargo", "serde", "*", "9.9.9", true),
        ("cargo", "serde", "1.0.0 || 2.0.0", "1.0.0", false),
        ("npm", "react", "1.2.7 || >=1.2.9 <2.0.0", "1.2.9", true),
        ("npm", "react", "1.2.7 || >=1.2.9 <2.0.0", "1.2.8", false),
        ("npm", "react", "1.2.3 - 2.3.4", "2.0.0", true),
        ("npm", "react", "1.2.3 - 2.3.4", "2.3.5", false),
        ("go", "example.com/mod", ">=v1.0.0, <v2.0.0", "v1.5.0", true),
        (
            "go",
            "example.com/mod",
            ">=v1.0.0, <v2.0.0",
            "v2.0.0",
            false,
        ),
        ("maven", "junit:junit", "[4.0,5.0)", "4.13.2", true),
        ("maven", "junit:junit", "[5.0,6.0)", "4.13.2", false),
        ("maven", "junit:junit", "1.0", "1.0.0", true),
        ("maven", "junit:junit", ">=1.0.0", "1.2.0", false),
        ("nuget", "Newtonsoft.Json", "[12.0,13.0.2)", "13.0.1", true),
        ("nuget", "Newtonsoft.Json", "[13.0.2,14.0)", "13.0.1", false),
        ("nuget", "Newtonsoft.Json", "1.0", "1.0.0", true),
        ("nuget", "Newtonsoft.Json", "1.*", "1.5.0", false),
    ] {
        let accepted = LicenseException {
            package: package.to_owned(),
            family: family.to_owned(),
            versions: versions.to_owned(),
            ..exception()
        };
        let found = LicenseFinding {
            package: package.to_owned(),
            family: family.to_owned(),
            version: version.to_owned(),
            ..finding()
        };
        assert_eq!(
            license_exception_covers(&accepted, &found),
            covered,
            "{family}: {versions} against {version}"
        );
    }
}

#[test]
fn a_license_exception_covers_only_the_set_package_and_license_it_names() {
    assert!(license_exception_covers(&exception(), &finding()));
    assert!(!is_obsolete(&exception(), &[finding()]));
    for other in [
        LicenseFinding {
            family: "npm".to_owned(),
            ..finding()
        },
        LicenseFinding {
            package: "another".to_owned(),
            ..finding()
        },
        LicenseFinding {
            license: "SSPL-1.0".to_owned(),
            ..finding()
        },
    ] {
        assert!(!license_exception_covers(&exception(), &other), "{other:?}");
        assert!(
            is_obsolete(&exception(), slice::from_ref(&other)),
            "{other:?}"
        );
    }
}

const fn doc_example() -> &'static str {
    r#"
[policy]
blocked = ["AGPL-3.0-only", "AGPL-3.0-or-later", "SSPL-1.0"]

[policy.distributed]
allow = ["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC"]
review = ["MPL-2.0", "EPL-2.0"]
deny = ["GPL-3.0-only", "GPL-3.0-or-later"]

[policy.families.npm-root]
review = ["Unicode-3.0"]

[distribution]
internal = ["//tools/internal-admin:binary"]

[[exception]]
package = "some-copyleft-lib"
family = "cargo"
license = "GPL-3.0-only"
versions = ">=1.2.0, <2.0.0"
reason = "Legal approved for internal fork."
expires = "2027-03-01"
"#
}

#[test]
fn loader_converts_doc_shape_to_domain_records() {
    let policy = load(doc_example()).expect("doc example loads");
    assert_eq!(
        policy.tables.blocked,
        ["AGPL-3.0-only", "AGPL-3.0-or-later", "SSPL-1.0"]
            .iter()
            .map(|item| (*item).to_owned())
            .collect()
    );
    assert!(policy.tables.allow.contains("MIT"));
    assert!(policy.tables.review.contains("MPL-2.0"));
    assert!(policy.tables.deny.contains("GPL-3.0-only"));
    assert_eq!(
        policy.families,
        vec![FamilyAdjustment {
            review: std::iter::once(&"Unicode-3.0")
                .map(|item| (*item).to_owned())
                .collect(),
            family: "npm-root".to_owned(),
        }]
    );
    assert_eq!(
        policy.distribution.tier_of("//tools/internal-admin:binary"),
        Tier::Internal
    );
    assert_eq!(policy.distribution.tier_of("//cli:dx"), Tier::Distributed);
    assert_eq!(
        policy.distribution.tier_of("//unlisted:thing"),
        Tier::Distributed
    );
    assert_eq!(
        policy.exceptions,
        vec![LicenseException {
            expires: "2027-03-01".to_owned(),
            license: "GPL-3.0-only".to_owned(),
            line: 16,
            package: "some-copyleft-lib".to_owned(),
            reason: "Legal approved for internal fork.".to_owned(),
            family: "cargo".to_owned(),
            versions: ">=1.2.0, <2.0.0".to_owned(),
        }]
    );
}

#[test]
fn loader_defaults_missing_sections_to_the_base_and_stays_closed() {
    let policy = load("").expect("empty document loads");
    assert_eq!(policy, shipped());
    assert_eq!(load_licenses(Some(" \n")), Ok(shipped()));
    assert!(policy.tables.permissive.contains("MIT"));
    assert!(
        policy.families.is_empty() && policy.exceptions.is_empty() && policy.inventory.is_empty()
    );
    assert_eq!(policy.distribution, Distribution::default());
    assert_eq!(policy.distribution.tier_of("//cli:dx"), Tier::Distributed);
}

#[test]
fn loader_rejects_unknown_fields_typos_and_malformed_toml() {
    for bad in [
        "[policy.distributed]\nalow = [\"MIT\"]\n",
        "[bogus]\nkey = 1\n",
        "[[exception]]\npackage = \"p\"\nfamily = \"s\"\nlicense = \"MIT\"\n\
         versions = \"*\"\nreason = \"r\"\nexpires = \"2027-03-01\"\nnote = \"x\"\n",
        "[[exception]\n",
        "[policy.distributed]\nallow = [\"MIT\"]\nallow = [\"ISC\"]\n",
        "[distribution]\ndistributed = [\"//cli:dx\"]\n",
    ] {
        assert!(
            matches!(
                load(bad),
                Err(PolicyProblem::InvalidLicensesToml {
                    line: _line,
                    message: _message
                })
            ),
            "{bad:?} must fail as invalid TOML"
        );
    }
}

#[test]
fn loader_validates_tables_and_set_adjustments() {
    let multi = "[policy.distributed]\nallow = [\"MIT\"]\ndeny = [\"MIT\"]\n";
    assert_eq!(
        load(multi),
        Err(PolicyProblem::MultiListed {
            identity: "MIT".to_owned()
        })
    );
    let conflict = "[policy.distributed]\nallow = [\"MIT\"]\n\
                    [policy.families.npm-root]\nreview = [\"MIT\"]\n";
    assert_eq!(
        load(conflict),
        Err(PolicyProblem::FamilyConflict {
            identity: "MIT".to_owned(),
            family: "npm-root".to_owned(),
        })
    );
}

#[test]
fn loaded_exceptions_validate_against_audit_date() {
    let policy = load(doc_example()).expect("doc example loads");
    validate_license_exception(&policy.exceptions[0], "2026-09-14").expect("valid");
    drop(validate_license_exception(&policy.exceptions[0], "2027-03-01").unwrap_err());
}

#[test]
fn extends_is_an_unknown_key() {
    let error = load("extends = \"base.toml\"\n")
        .expect_err("extends")
        .to_string();
    assert!(error.contains("unknown field `extends`"), "{error}");
}

#[test]
fn license_additions_need_no_struct_edits() {
    let policy = load("[policy.distributed]\nallow = [\"MIT\", \"New-Permissive-1.0\"]\n")
        .expect("new allow identity loads");
    assert!(policy.tables.allow.contains("New-Permissive-1.0"));
    policy.tables.validate().expect("single listing passes");
}

#[test]
fn loader_converts_inventory_entries_per_ecosystem() {
    let text = r#"
[[inventory]]
package = "react"
family = "npm"
license = "MIT"
versions = "18.2.0"
text_present = true

[[inventory]]
package = "junit:junit"
family = "maven"
license = "EPL-1.0"
versions = "4.13.2"

[[inventory]]
package = "FSharp.Core"
family = "nuget"
license = "MIT"
versions = "10.1.201"
text_present = true

[[inventory]]
package = "github.com/google/go-cmp"
family = "go"
license = "BSD-3-Clause"
versions = "v0.6.0"
text_present = false

[[inventory]]
package = "serde"
family = "cargo"
license = "MIT OR Apache-2.0"
versions = "1.0.100"
text_present = true
"#;
    let policy = load(text).expect("inventory loads");
    assert_eq!(policy.inventory.len(), 5);
    let npm = policy
        .inventory
        .iter()
        .find(|entry| entry.family == "npm")
        .expect("npm entry");
    assert_eq!(npm.package, "react");
    assert_eq!(npm.license, "MIT");
    assert!(npm.text_present);
    let maven = policy
        .inventory
        .iter()
        .find(|entry| entry.family == "maven")
        .expect("maven entry");
    assert_eq!(maven.package, "junit:junit");
    assert!(!maven.text_present);
    validate_license_inventory(npm).expect("valid entry passes");
}

#[test]
fn loader_rejects_empty_inventory_fields_and_unknown_keys() {
    for bad in [
        "[[inventory]]\npackage = \"\"\nfamily = \"npm\"\nlicense = \"MIT\"\nversions = \"1.0.0\"\n",
        "[[inventory]]\npackage = \"react\"\nfamily = \"\"\nlicense = \"MIT\"\nversions = \"1.0.0\"\n",
        "[[inventory]]\npackage = \"react\"\nfamily = \"npm\"\nlicense = \"\"\nversions = \"1.0.0\"\n",
        "[[inventory]]\npackage = \"react\"\nfamily = \"npm\"\nlicense = \"MIT\"\nversions = \"\"\n",
    ] {
        assert!(
            matches!(
                load(bad),
                Err(PolicyProblem::ExceptionMissingField { field: _field })
            ),
            "{bad:?} must fail on empty inventory field"
        );
    }
    let typo = "[[inventory]]\npackage = \"react\"\nfamily = \"npm\"\nlicense = \"MIT\"\nversions = \"1.0.0\"\nlicence = \"x\"\n";
    assert!(
        matches!(
            load(typo),
            Err(PolicyProblem::InvalidLicensesToml {
                line: _line,
                message: _message
            })
        ),
        "typo'd inventory key must fail as invalid TOML"
    );
}

#[test]
fn inventory_texts_parse_validate_and_imply_present() {
    let entry = |extra: &str| {
        format!(
            "[[inventory]]\npackage = \"react\"\nfamily = \"npm\"\nlicense = \"MIT\"\nversions = \"18.2.0\"\n{extra}"
        )
    };
    let sha = "ab".repeat(32);
    let url = "https://example.com/react/v18.2.0/LICENSE";
    let policy = load(&entry(&format!(
        "copyright = [\"Copyright Meta\"]\ntexts = [{{ url = \"{url}\", sha256 = \"{sha}\" }}]\n"
    )))
    .expect("texts load");
    assert_eq!(
        policy.inventory[0].texts,
        [InventoryText {
            member: None,
            redistributable: true,
            sha256: sha.clone(),
            text_sha256: None,
            url: url.to_owned(),
        }]
    );
    assert_eq!(policy.inventory[0].texts[0].file_name(), "LICENSE");
    assert_eq!(policy.inventory[0].texts[0].text_sha256(), sha);
    let archive = "https://example.com/react.tar.gz";
    let text_sha = "cd".repeat(32);
    let archived = load(&entry(&format!(
        "texts = [{{ url = \"{archive}\", sha256 = \"{sha}\", member = \"react/NOTICE.md\", text_sha256 = \"{text_sha}\", redistributable = false }}]\n"
    )))
    .expect("text in an archive loads");
    let text = &archived.inventory[0].texts[0];
    assert_eq!(
        (text.file_name(), text.text_sha256(), text.redistributable),
        ("NOTICE.md", text_sha.as_str(), false)
    );
    let pkg = LockedPackage::new("npm".to_owned(), "react".to_owned(), "18.2.0".to_owned());
    assert!(locks::inventory_text_present(&pkg, &policy.inventory));
    for bad in [
        format!("texts = [{{ url = \"http://example.com/LICENSE\", sha256 = \"{sha}\" }}]\n"),
        format!("texts = [{{ url = \"https://example.com/\", sha256 = \"{sha}\" }}]\n"),
        format!("texts = [{{ url = \"https://example.com\", sha256 = \"{sha}\" }}]\n"),
        format!(
            "texts = [{{ url = \"{url}\", sha256 = \"{}\" }}]\n",
            "AB".repeat(32)
        ),
        format!("texts = [{{ url = \"{url}\", sha256 = \"abc\" }}]\n"),
        format!(
            "texts = [{{ url = \"{archive}\", sha256 = \"{sha}\", member = \"react/NOTICE.md\" }}]\n"
        ),
        format!(
            "texts = [{{ url = \"{archive}\", sha256 = \"{sha}\", text_sha256 = \"{text_sha}\" }}]\n"
        ),
        format!(
            "texts = [{{ url = \"{archive}\", sha256 = \"{sha}\", member = \"react/\", text_sha256 = \"{text_sha}\" }}]\n"
        ),
        format!(
            "texts = [{{ url = \"{archive}\", sha256 = \"{sha}\", member = \"react/NOTICE.md\", text_sha256 = \"abc\" }}]\n"
        ),
        "copyright = [\"Copyright Meta\"]\n".to_owned(),
    ] {
        assert!(
            matches!(
                load(&entry(&bad)),
                Err(PolicyProblem::InventoryText {
                    package: _package,
                    message: _message
                })
            ),
            "{bad:?} must be rejected"
        );
    }
}

#[test]
fn bad_license_exceptions_keep_their_lines() {
    let text = "\
[[exception]]
package = \"alpha\"
family = \"cargo\"
license = \"MIT\"
versions = \"*\"
reason = \"\"
expires = \"2999-01-01\"

[[exception]]
package = \"beta\"
family = \"npm\"
license = \"ISC\"
versions = \"*\"
reason = \"ok\"
expires = \"2000-01-01\"
";
    let policy = load(text).expect("loads");
    let found: Vec<(usize, String, bool)> = policy
        .exceptions
        .iter()
        .map(|entry| {
            (
                entry.line,
                entry.entry_label(),
                validate_license_exception(entry, "2026-01-01").is_err(),
            )
        })
        .collect();
    assert_eq!(
        found,
        vec![
            (1usize, "MIT for alpha in cargo".to_owned(), true),
            (9usize, "ISC for beta in npm".to_owned(), true),
        ]
    );
}

#[test]
fn an_own_allow_list_replaces_the_built_in_permissive_licenses() {
    let own = load("[policy.distributed]\nallow = [\"MIT\"]\n").expect("merged");
    assert!(own.tables.permissive.is_empty());
    let other = load("[policy.distributed]\nreview = [\"Zlib\"]\n").expect("merged");
    assert_eq!(other.tables.permissive, shipped().tables.permissive);
}

#[test]
fn a_root_list_replaces_that_list_and_inherits_the_rest() {
    let policy = load("[policy.distributed]\nreview = [\"Zlib\"]\n").expect("merged");
    let standard = shipped();
    assert_eq!(policy.tables.review, ["Zlib".to_owned()].into());
    assert_eq!(policy.tables.allow, standard.tables.allow);
    assert_eq!(policy.tables.deny, standard.tables.deny);
    assert_eq!(policy.tables.blocked, standard.tables.blocked);
}

#[test]
fn the_shipped_base_denies_weak_copyleft_and_reviews_nothing() {
    let base = shipped();
    for id in ["LGPL-3.0-only", "MPL-2.0", "EPL-2.0", "CDDL-1.0"] {
        assert!(base.tables.deny.contains(id), "{id}");
    }
    assert!(base.tables.review.is_empty());
    let root = "[distribution]\ninternal = [\"//a/...\"]\n";
    let with_root = load_licenses(Some(root)).expect("root");
    assert_eq!(with_root.tables, base.tables);
    assert_eq!(
        with_root.distribution.internal,
        ["//a/...".to_owned()].into()
    );
}

#[test]
fn merged_tables_are_validated_and_exceptions_keep_root_lines() {
    let clash = "[policy.distributed]\nallow = [\"MPL-2.0\"]\n";
    assert!(matches!(
        load(clash),
        Err(PolicyProblem::MultiListed {
            identity: _identity
        })
    ));
    let root = "\n[[exception]]\npackage = \"a\"\nfamily = \"cargo\"\nlicense = \"MPL-2.0\"\nversions = \"*\"\nreason = \"r\"\nexpires = \"2999-01-01\"\n";
    let policy = load(root).expect("merged");
    assert_eq!(policy.exceptions[0].line, 2);
}

#[test]
fn set_overrides_and_the_distribution_come_from_the_root() {
    let root = "[policy.families.cargo]\nreview = [\"BSL-1.0\"]\n[distribution]\ninternal = [\"//b/...\"]\n";
    let policy = load(root).expect("merged");
    assert_eq!(
        policy.families,
        vec![FamilyAdjustment {
            review: ["BSL-1.0".to_owned()].into(),
            family: "cargo".to_owned(),
        }]
    );
    assert_eq!(policy.distribution.internal, ["//b/...".to_owned()].into());
}

#[test]
fn internal_entries_must_be_label_patterns() {
    let error = load("[distribution]\ninternal = [\"cli/...\"]\n")
        .expect_err("not a label")
        .to_string();
    assert!(
        error.contains("invalid label pattern \"cli/...\""),
        "{error}"
    );
}
