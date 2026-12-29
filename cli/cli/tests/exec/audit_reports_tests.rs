use super::audit_live_tests::*;
use super::test_support::*;
use alloc::collections::BTreeMap;
use dx_audit::advisory_live::{AdvisoryLoadError, load_advisories};
use dx_audit::exception::SecurityProblem;
use dx_audit::license_expr::Tier;
use dx_audit::license_policy;
use dx_audit::secrets;
use dx_audit::secrets::IGNORED_QUERY;
use dx_audit::secrets::TOOL_ENV_VAR;
use dx_cli::exec::execute;
use dx_error::code::ErrorCode;
use dx_sarif::Sarif;
use std::fs;
use std::io;
use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;

const TRUST_WARNING: &str = "using committed config '.gitleaks.toml' without a hash pin; review it before trusting this scan";

const USER_CONFIG: &str = "[extend]\nuseDefault = true\n\n[[allowlists]]\ndescription = \"fixtures\"\nregexes = [\"example\"]\n";

#[test]
fn secrets_launch_or_report_failure_is_incomplete_without_a_clean_result() {
    struct Broken {
        spawns: bool,
    }
    impl dx_process::Runner for Broken {
        fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
            if var == TOOL_ENV_VAR {
                dx_process::PinnedVar::Path(PathBuf::from(hermetic_gitleaks()))
            } else {
                dx_process::PinnedVar::Unset
            }
        }
        fn run(
            &self,
            argv: &[String],
            _: &Path,
            _: &[(&str, &str)],
        ) -> io::Result<dx_process::ChildStatus> {
            if !self.spawns {
                return Err(io::Error::other("cannot spawn pinned tool"));
            }
            let at = argv
                .iter()
                .position(|arg| arg == "--report-path")
                .expect("--report-path");
            fs::create_dir_all(&argv[at + 1])?;
            Ok(dx_process::ChildStatus::new(Some(0i32), None))
        }
        fn run_hermetic(
            &self,
            argv: &[String],
            cwd: &Path,
            env: &[(&str, &str)],
        ) -> io::Result<dx_process::ChildStatus> {
            self.run(argv, cwd, env)
        }
    }
    for spawns in [false, true] {
        let harness = Harness::new(&format!("audit-secrets-broken-{spawns}"));
        let report = harness.temp.join(SECRETS_REPORT);
        let (findings, incomplete, diagnostics) = run_secrets_with(&harness, &Broken { spawns });
        let expected = if spawns {
            let read_error = fs::read_to_string(&report).expect_err("the report is a directory");
            format!(
                "cannot read the gitleaks SARIF report {}: {read_error}",
                report.display()
            )
        } else {
            "failed to launch secrets auditor: cannot spawn pinned tool".to_owned()
        };
        assert!(findings.is_empty(), "{findings:?}");
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(
            incomplete.map(|error| error.message().to_owned()),
            Some(expected),
            "{spawns}"
        );
    }
}

#[test]
fn license_policy_read_failures_and_empty_default_are_explicit() {
    let harness = Harness::new("license-policy-io");
    let path = harness.workspace.join("license.toml");
    fs::write(&path, " \n").expect("empty");
    assert!(
        dx_exec_audit::load_license_policy(&harness.workspace)
            .expect("default")
            .tables
            .permissive
            .contains("MIT")
    );
    fs::write(&path, [0xff]).expect("invalid utf8");
    assert!(matches!(
        dx_exec_audit::load_license_policy(&harness.workspace),
        Err(dx_exec_audit::AuditError::NotUtf8 { rel: _rel })
    ));
    fs::remove_file(&path).expect("remove");
    fs::create_dir_all(&path).expect("directory");
    assert!(matches!(
        dx_exec_audit::load_license_policy(&harness.workspace),
        Err(dx_exec_audit::AuditError::Read {
            rel: _rel,
            error: _error
        })
    ));
}

fn write_demo_license(harness: &Harness, license: &str) {
    harness.write_source(
        &format!("cc/private/tools/context/{}", dx_ecosystems::Ecosystem::Cargo.lockfiles()[0]),
        "[[package]]\nname = \"demo\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n",
    );
    harness.write_source("license.toml", &demo_inventory(license));
    for name in ["all", "app", "demo", "distributed", "internal"] {
        harness.query.stand_inputs(
            &format!("//cc/private/tools/context:{name}"),
            &["@cargo//:demo"],
        );
    }
}

type TextsOutcome<'case> = (&'case str, i32, Vec<String>, Vec<(String, String)>);

fn owned_diagnostics(err: &str) -> Vec<(String, String)> {
    stderr_diagnostics(err)
        .into_iter()
        .map(|(code, message)| (code.to_owned(), message.to_owned()))
        .collect()
}

fn sarif_rules(sarif: &str) -> Vec<String> {
    let typed: Sarif = serde_json::from_str(sarif).expect("--report=sarif=- prints SARIF");
    let mut rules: Vec<String> = typed
        .runs
        .iter()
        .flat_map(|run| run.results.iter().flatten())
        .filter_map(|result| result.rule_id.clone())
        .collect();
    rules.sort();
    rules.dedup();
    rules
}

fn demo_inventory(license: &str) -> String {
    format!(
        "[[inventory]]\npackage = \"demo\"\nfamily = \"cargo\"\nlicense = \"{license}\"\nversions = \"1.0.0\"\n"
    )
}

#[test]
fn the_built_in_license_table_passes_only_its_allow_list() {
    for (license, rule) in [
        ("ISC", ""),
        ("Unlicense", ""),
        ("Zlib", ""),
        ("curl", ""),
        ("0BSD", ""),
        ("MIT", "license/missing-notice-text"),
        ("Apache-2.0", "license/missing-notice-text"),
        ("BSD-2-Clause", "license/missing-notice-text"),
        ("BSD-3-Clause", "license/missing-notice-text"),
        ("AGPL-3.0-only", "license/AGPL-3.0-only"),
        ("AGPL-3.0-or-later", "license/AGPL-3.0-or-later"),
        ("SSPL-1.0", "license/SSPL-1.0"),
        ("LGPL-2.1-only", "license/LGPL-2.1-only"),
        ("LGPL-3.0-or-later", "license/LGPL-3.0-or-later"),
        ("MPL-2.0", "license/MPL-2.0"),
        ("EPL-2.0", "license/EPL-2.0"),
        ("CDDL-1.0", "license/CDDL-1.0"),
        ("GPL-2.0-only", "license/GPL-2.0-only"),
        ("GPL-3.0-or-later", "license/GPL-3.0-or-later"),
        ("WTFPL", "license/WTFPL"),
    ] {
        let (code, out, err) = run_with(
            &[
                "license",
                "//cc/private/tools/context:demo",
                "--report=sarif=-",
            ],
            &AuditRunner::clean(),
            &|harness| {
                write_demo_license(harness, license);
            },
        );
        if rule.is_empty() {
            assert_eq!(
                code, 0i32,
                "{license} is on the built-in allow list: {out}{err}"
            );
            continue;
        }
        assert_eq!(code, 1i32, "{license} is not on it: {out}{err}");
        assert_eq!(sarif_rules(&out), [rule], "{license}: {out}{err}");
    }
}

#[test]
fn an_own_list_wins_over_the_built_in_permissive_licenses() {
    for policy in [
        "[policy.distributed]\ndeny = [\"Zlib\"]\n",
        "[policy.distributed]\nreview = [\"Zlib\"]\n",
        "[policy.families.cargo]\nreview = [\"Zlib\"]\n",
        "[policy]\nblocked = [\"Zlib\"]\n",
    ] {
        let (code, out, err) = run_with(
            &[
                "license",
                "//cc/private/tools/context:demo",
                "--report=sarif=-",
            ],
            &AuditRunner::clean(),
            &|harness| {
                write_demo_license(harness, "Zlib");
                let path = harness.workspace.join("license.toml");
                let inventory = fs::read_to_string(&path).unwrap_or_default();
                fs::write(path, format!("{policy}{inventory}")).expect("policy");
            },
        );
        assert_eq!(code, 1i32, "{policy}: {out}{err}");
        assert_eq!(sarif_rules(&out), ["license/Zlib"], "{policy}: {out}{err}");
    }
}

#[test]
fn an_inventory_texts_entry_needs_a_pinned_https_url() {
    let sha = "ab".repeat(32);
    let good = format!("{{ url = \"https://example.com/demo/LICENSE\", sha256 = \"{sha}\" }}");
    let unpinned = "{ url = \"https://example.com/demo/LICENSE\", sha256 = \"abc\" }".to_owned();
    let plain = format!("{{ url = \"http://example.com/demo/LICENSE\", sha256 = \"{sha}\" }}");
    let actual: Vec<TextsOutcome<'_>> = [
        ("no texts", None),
        ("a pinned https url", Some(good)),
        ("an unpinned url", Some(unpinned)),
        ("a plain http url", Some(plain)),
    ]
    .into_iter()
    .map(|(case, texts)| {
        let (status, out, err) = run_with(
            &[
                "license",
                "//cc/private/tools/context:demo",
                "--report=sarif=-",
            ],
            &AuditRunner::clean(),
            &|harness| {
                write_demo_license(harness, "MIT");
                let mut policy = "[[inventory]]\npackage = \"demo\"\nfamily = \"cargo\"\nlicense = \"MIT\"\nversions = \"1.0.0\"\n".to_owned();
                if let Some(entries) = texts.as_ref() {
                    policy = format!("{policy}texts = [{entries}]\n");
                }
                harness.write_source("license.toml", &policy);
            },
        );
        (case, status, sarif_rules(&out), owned_diagnostics(&err))
    })
    .collect();
    let invalid = |detail: &str| {
        vec![(
            "audit_failed".to_owned(),
            format!(
                "audit license: invalid license.toml: inventory text for package \"demo\" is invalid: {detail}"
            ),
        )]
    };
    let expected: Vec<TextsOutcome<'_>> = vec![
        (
            "no texts",
            1,
            vec!["license/missing-notice-text".to_owned()],
            vec![(
                "audit_failed".to_owned(),
                "audit license: 1 license finding".to_owned(),
            )],
        ),
        ("a pinned https url", 0, vec![], vec![]),
        (
            "an unpinned url",
            1,
            vec![],
            invalid(
                "sha256 of https://example.com/demo/LICENSE must be 64 lowercase hex characters",
            ),
        ),
        (
            "a plain http url",
            1,
            vec![],
            invalid(
                "url \"http://example.com/demo/LICENSE\" must be https:// and end in a file name",
            ),
        ),
    ];
    assert_eq!(actual, expected);
}

#[test]
fn the_shipped_license_base_denies_mpl() {
    let harness = Harness::new("license-base");
    let tables = dx_exec_audit::load_license_policy(&harness.workspace)
        .expect("policy")
        .tables;
    assert!(tables.deny.contains("MPL-2.0"));
    assert!(!tables.review.contains("MPL-2.0"));
}

#[test]
fn an_internal_license_scope_skips_the_review_and_notice_tables() {
    let policy = "[policy]\nblocked = [\"AGPL-3.0-only\"]\n[policy.distributed]\nallow = []\nreview = []\ndeny = []\n[distribution]\ninternal = [\"//cc/private/tools/context:internal\"]\n";
    for (license, code) in [
        ("Zlib", 0i32),
        ("ISC", 0i32),
        ("MIT", 0i32),
        ("AGPL-3.0-only", 1i32),
    ] {
        let (code_seen, out, err) = run_with(
            &[
                "license",
                "//cc/private/tools/context:internal",
                "--report=sarif=-",
            ],
            &AuditRunner::clean(),
            &|harness| {
                write_demo_license(harness, license);
                harness.write_source(
                    "license.toml",
                    &format!("{policy}{}", demo_inventory(license)),
                );
            },
        );
        assert_eq!(code_seen, code, "{license} when internal: {out}{err}");
    }
    for (license, rules) in [
        ("Zlib", &["license/Zlib"][..]),
        ("ISC", &["license/ISC"]),
        ("MIT", &["license/MIT", "license/missing-notice-text"]),
        ("AGPL-3.0-only", &["license/AGPL-3.0-only"]),
    ] {
        let (code, out, err) = run_with(
            &[
                "license",
                "//cc/private/tools/context:distributed",
                "--report=sarif=-",
            ],
            &AuditRunner::clean(),
            &|harness| {
                write_demo_license(harness, license);
                harness.write_source(
                    "license.toml",
                    &format!("{policy}{}", demo_inventory(license)),
                );
            },
        );
        assert_eq!(code, 1i32, "{license} when distributed: {out}{err}");
        assert_eq!(sarif_rules(&out), rules, "{license}: {out}{err}");
    }
}

#[test]
fn a_repo_wide_internal_policy_covers_sub_scopes_and_named_labels() {
    let policy = "[policy]\nblocked = [\"AGPL-3.0-only\"]\n[policy.distributed]\nallow = []\nreview = []\ndeny = []\n[distribution]\ninternal = [\"//...\"]\n";
    let mut actual: Vec<(&str, &str, i32, Vec<String>)> = Vec::new();
    for scope in [
        "//cc/private/tools/context:all",
        "//cc/private/tools/context:app",
    ] {
        for license in ["MIT", "AGPL-3.0-only"] {
            let (code, out, _err) = run_with(
                &["license", scope, "--report=sarif=-"],
                &AuditRunner::clean(),
                &|harness| {
                    write_demo_license(harness, license);
                    harness.write_source(
                        "license.toml",
                        &format!("{policy}{}", demo_inventory(license)),
                    );
                },
            );
            actual.push((scope, license, code, sarif_rules(&out)));
        }
    }
    let agpl = || vec!["license/AGPL-3.0-only".to_owned()];
    let expected: Vec<(&str, &str, i32, Vec<String>)> = vec![
        ("//cc/private/tools/context:all", "MIT", 0, vec![]),
        ("//cc/private/tools/context:all", "AGPL-3.0-only", 1, agpl()),
        ("//cc/private/tools/context:app", "MIT", 0, vec![]),
        ("//cc/private/tools/context:app", "AGPL-3.0-only", 1, agpl()),
    ];
    assert_eq!(actual, expected);
    for scope in [
        "cargo",
        "cc/private/tools/context",
        "cc/private/tools/context/Cargo.lock",
    ] {
        let (code, out, err) = run_with(
            &["license", scope, "--report=sarif=-"],
            &AuditRunner::clean(),
            &|harness| {
                write_demo_license(harness, "MIT");
                harness.write_source(
                    "license.toml",
                    &format!("{policy}{}", demo_inventory("MIT")),
                );
            },
        );
        assert_eq!(code, 0i32, "{scope}: {out}{err}");
    }
    let load = |text: &str| license_policy::load_licenses(Some(text)).expect("policy");
    let roots = |labels: &[&str]| {
        labels
            .iter()
            .map(|label| (*label).to_owned())
            .collect::<Vec<_>>()
    };
    let wide = load(policy);
    assert_eq!(
        dx_exec_audit::tier_for_roots(&wide, &roots(&["//cli/cli:dx_cli", "//cli/audit:dx_audit"])),
        Tier::Internal
    );
    let narrow = load("[distribution]\ninternal = [\"//cli/...\"]\n");
    assert_eq!(
        dx_exec_audit::tier_for_roots(&narrow, &roots(&["//cli/cli:dx_cli", "//go:x"])),
        Tier::Distributed
    );
}

#[test]
fn license_exceptions_only_approve_matching_current_findings() {
    for (license, exception, expected) in [
        ("AGPL-3.0-only", "", 1i32),
        ("GPL-3.0-only", "", 1i32),
        ("MPL-2.0", "", 1i32),
        (
            "GPL-3.0-only",
            "[[exception]]\npackage = \"demo\"\nfamily = \"cargo\"\nlicense = \"GPL-3.0-only\"\nversions = \"1.0.0\"\nreason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
            0i32,
        ),
        (
            "GPL-3.0-only",
            "[[exception]]\npackage = \"other\"\nfamily = \"cargo\"\nlicense = \"GPL-3.0-only\"\nversions = \"1.0.0\"\nreason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
            1i32,
        ),
        (
            "GPL-3.0-only",
            "[[exception]]\npackage = \"demo\"\nfamily = \"cargo\"\nlicense = \"GPL-3.0-only\"\nversions = \"1.0.0\"\nreason = \"reviewed\"\nexpires = \"2000-01-01\"\n",
            1i32,
        ),
    ] {
        let (code, out, err) = run_with(
            &[
                "license",
                "//cc/private/tools/context:demo",
                "--output=json",
            ],
            &AuditRunner::clean(),
            &|harness| {
                write_demo_license(harness, license);
                harness.write_source("license.toml", &format!("[policy]\nblocked = [\"AGPL-3.0-only\"]\n[policy.distributed]\nallow = []\ndeny = [\"GPL-3.0-only\"]\nreview = [\"MPL-2.0\"]\n{exception}\n[[inventory]]\npackage = \"demo\"\nfamily = \"cargo\"\nlicense = \"{license}\"\nversions = \"1.0.0\"\ntext_present = true\n"));
            },
        );
        assert_eq!(code, expected, "{license}: {out}{err}");
    }
    let (code, out, err) = run_with(
        &[
            "license",
            "//cc/private/tools/context:demo",
            "--output=json",
        ],
        &AuditRunner::clean(),
        &|harness| {
            harness
                .query
                .stand_inputs("//cc/private/tools/context:demo", &["@cargo//:demo"]);
            harness.write_source(
                &format!(
                    "cc/private/tools/context/{}",
                    dx_ecosystems::Ecosystem::Cargo.lockfiles()[0]
                ),
                "{",
            );
        },
    );
    assert_eq!(code, 1i32, "{out}{err}");
    let error = event(&json_events(&out), "error").clone();
    assert_eq!(error["code"], "audit_failed", "{out}");
    assert_eq!(
        error["message"],
        format!(
            "audit license: failed to assess cargo: could not parse cc/private/tools/context/{}: invalid lock: invalid key-value pair, expected key on line 1",
            dx_ecosystems::Ecosystem::Cargo.lockfiles()[0]
        ),
        "{out}"
    );
}

#[test]
fn license_keeps_the_exceptions_of_a_set_whose_lock_it_cannot_read() {
    let lock = &dx_ecosystems::Ecosystem::Cargo.lockfiles()[0];
    let (code, out, err) = run_with(
        &["license", "//cc/private/tools/context:demo"],
        &AuditRunner::clean(),
        &|harness| {
            write_demo_license(harness, "GPL-3.0-only");
            harness.write_source(&format!("cc/private/tools/context/{lock}"), "{");
            harness.write_source(
                "license.toml",
                "[[exception]]\npackage = \"demo\"\nfamily = \"cargo\"\nlicense = \"GPL-3.0-only\"\nversions = \"1.0.0\"\nreason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
            );
        },
    );
    let message = format!(
        "audit license: failed to assess cargo: could not parse cc/private/tools/context/{lock}: invalid lock: invalid key-value pair, expected key on line 1"
    );
    assert_eq!(
        (code, stderr_diagnostics(&err)),
        (1i32, vec![("audit_failed", message.as_str())]),
        "{out}{err}"
    );
}

#[test]
fn security_names_every_reason_the_audit_is_incomplete() {
    let (code, out, err) = run_with(
        &["security", "//cc/private/tools/context:hello"],
        &AuditRunner::clean(),
        &|harness| {
            write_cargo_lock(harness);
            harness.write_source(
                &format!(
                    "cc/private/tools/context/{}",
                    dx_ecosystems::Ecosystem::Cargo.lockfiles()[0]
                ),
                "{",
            );
            harness.write_source(
                "security.toml",
                &security_exception("cargo", "serde", ">=1.0.0", "2000-01-01"),
            );
        },
    );
    assert_eq!(code, 1i32, "{out}{err}");
    for cause in ["security.toml:1:", "could not parse"] {
        assert!(err.contains(cause), "{cause}: {out}{err}");
    }
}

#[test]
fn an_accept_of_an_incomplete_audit_says_why_it_is_incomplete() {
    let lock = format!(
        "cc/private/tools/context/{}",
        dx_ecosystems::Ecosystem::Cargo.lockfiles()[0]
    );
    for (argv, code_name, cause) in [
        (
            [
                "security",
                "//cc/private/tools/context:hello",
                "RUSTSEC-2000-0000",
            ],
            "offline_required",
            "no advisory data on disk for cargo",
        ),
        (
            ["license", "//cc/private/tools/context:demo", "demo"],
            "audit_failed",
            "could not parse",
        ),
    ] {
        let [command, target, finding] = argv;
        let (code, out, err) = run_with(
            &[
                command,
                "--offline",
                target,
                "--accept",
                finding,
                "--reason",
                "reviewed",
                "--expires",
                "2999-01-01",
            ],
            &AuditRunner::clean(),
            &|harness| {
                write_cargo_lock(harness);
                if command == "license" {
                    write_demo_license(harness, "MIT");
                    harness.write_source(&lock, "{");
                }
            },
        );
        let codes: Vec<&str> = stderr_diagnostics(&err)
            .into_iter()
            .map(|(diagnostic, _)| diagnostic)
            .collect();
        assert_eq!(
            (code, codes.first()),
            (1i32, Some(&code_name)),
            "{out}{err}"
        );
        assert!(err.contains(cause), "{cause}: {out}{err}");
        assert!(err.contains("matches no finding"), "{out}{err}");
    }
}

#[test]
fn license_accept_writes_an_exception_that_covers_the_finding() {
    let mut harness = Harness::new("audit-license-accept");
    harness.audit_today = Some(TEST_AUDIT_TODAY.to_owned());
    write_hubs(&harness);
    write_demo_license(&harness, "GPL-3.0-only");
    let policy = "# keep this comment\n[policy.distributed]\nallow = []\ndeny = [\"GPL-3.0-only\"]\n\n[[inventory]]\npackage = \"demo\"\nfamily = \"cargo\"\nlicense = \"GPL-3.0-only\"\nversions = \"1.0.0\"\ntext_present = true\n";
    harness.write_source("license.toml", policy);
    let run = |extra: &[&str]| {
        let mut argv = vec![
            "license",
            "//cc/private/tools/context:demo",
            "--output=json",
        ];
        argv.extend_from_slice(extra);
        let words: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
        let invocation = dx_plan::args::parse(&words).expect("parse");
        harness.execute_with(&invocation, &AuditRunner::clean())
    };
    let accept = [
        "--accept",
        "demo",
        "--reason",
        "reviewed",
        "--expires",
        "2999-01-01",
    ];
    assert_eq!(run(&[]).0, 1i32);
    let (code, out, err) = run(&accept);
    assert_eq!(code, 0i32, "{out}{err}");
    let written = fs::read_to_string(harness.workspace.join("license.toml")).expect("file");
    assert_eq!(
        written,
        format!(
            "{policy}\n[[exception]]\npackage = \"demo\"\nfamily = \"cargo\"\nlicense = \"GPL-3.0-only\"\nversions = \"=1.0.0\"\nreason = \"reviewed\"\nexpires = \"2999-01-01\"\n"
        )
    );
    let exceptions: Vec<(String, String, String, String)> =
        license_policy::load_licenses(Some(&written))
            .expect("the written license.toml loads")
            .exceptions
            .into_iter()
            .map(|exception| {
                (
                    exception.package,
                    exception.family,
                    exception.license,
                    exception.versions,
                )
            })
            .collect();
    assert_eq!(
        exceptions,
        [(
            "demo".to_owned(),
            "cargo".to_owned(),
            "GPL-3.0-only".to_owned(),
            "=1.0.0".to_owned()
        )],
        "{written}"
    );
    assert_eq!(run(&[]).0, 0i32);
    assert_eq!(run(&accept).0, 0i32);
    let again = fs::read_to_string(harness.workspace.join("license.toml")).expect("file");
    assert_eq!(again, written);
}

#[test]
fn secrets_process_status_and_report_content_are_both_authoritative() {
    let clean =
        r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"gitleaks"}},"results":[]}]}"#;
    let finding = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"gitleaks"}},"results":[{"ruleId":"gitleaks/token","message":{"text":"token detected"}}]}]}"#;
    let harness = Harness::new("audit-secrets-status");
    let report = harness.temp.join(SECRETS_REPORT);
    let invalid = format!(
        "invalid gitleaks SARIF: {}",
        secrets::triage_sarif("{").expect_err("not SARIF")
    );
    let missing = |status: i32| {
        Some(format!(
            "secrets auditor exited {status} without a SARIF report at {}",
            report.display()
        ))
    };
    for (status, sarif, expected, rules, incomplete) in [
        (Some(0i32), Some(clean), 0i32, vec![], None),
        (
            Some(0i32),
            Some(finding),
            1i32,
            vec!["gitleaks/token"],
            None,
        ),
        (Some(0i32), Some("{"), 1i32, vec![], Some(invalid.clone())),
        (Some(1i32), Some("{"), 1i32, vec![], Some(invalid)),
        (
            Some(1i32),
            Some(clean),
            1i32,
            vec![],
            Some("secrets auditor exited 1 with no SARIF results".to_owned()),
        ),
        (Some(0i32), None, 1i32, vec![], missing(0i32)),
        (Some(1i32), None, 1i32, vec![], missing(1i32)),
        (
            Some(7i32),
            None,
            1i32,
            vec![],
            Some("secrets auditor exited 7".to_owned()),
        ),
        (
            None,
            None,
            1i32,
            vec![],
            Some("secrets auditor terminated by signal".to_owned()),
        ),
    ] {
        let runner = || AuditRunner {
            code: status,
            sarif: sarif.map(str::to_owned),
            ..AuditRunner::clean()
        };
        let _stale = fs::remove_file(&report);
        let (findings, outcome, _) = run_secrets_with(&harness, &runner());
        assert_eq!(
            (
                findings
                    .iter()
                    .map(|found| found.rule.as_str())
                    .collect::<Vec<_>>(),
                outcome.map(|error| error.message().to_owned())
            ),
            (rules, incomplete),
            "status={status:?} sarif={sarif:?}"
        );
        let (code, out, err) = run_with(
            &["security", "--output=json"],
            &runner(),
            &clean_workspace_with_advisories,
        );
        assert_eq!(
            code, expected,
            "status={status:?} sarif={sarif:?}: {out}{err}"
        );
        assert_eq!(
            finished_event(&json_events(&out))["exit_code"],
            expected,
            "{out}"
        );
    }
}

#[test]
fn json_rejects_gitleaks_findings_with_unsafe_paths() {
    for uri in ["/abs/creds.py", "../x.py"] {
        let sarif = format!(
            r#"{{"version":"2.1.0","runs":[{{"tool":{{"driver":{{"name":"gitleaks"}}}},"results":[{{"ruleId":"gitleaks/token","message":{{"text":"token detected"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"{uri}"}}}}}}]}}]}}]}}"#
        );
        let runner = AuditRunner::with_sarif(Some(0i32), &sarif);
        let (code, out, err) = run_with(&["security", "--output=json"], &runner, &|harness| {
            clean_workspace_with_advisories(harness);
        });
        assert_eq!(code, 1i32, "{uri}: {out}{err}");
        let events = json_events(&out);
        let rejected = dx_output::diagnostic_event(&dx_output::DiagnosticEvent {
            path: Some(uri.to_owned()),
            ..dx_output::DiagnosticEvent::new(dx_output::Severity::Error, "gitleaks", "token")
        })
        .expect_err("an unsafe path is rejected");
        let invalid: Vec<&str> = events
            .iter()
            .filter(|event| event["code"] == "invalid_result")
            .filter_map(|event| event["message"].as_str())
            .collect();
        assert_eq!(
            invalid,
            vec![format!("invalid gitleaks finding: {rejected}").as_str()],
            "{uri}: {out}"
        );
        assert_eq!(
            events.last().expect("finished")["exit_code"],
            serde_json::json!(1i32)
        );
    }
}

#[test]
fn audit_stdout_reports_are_single_machine_documents() {
    for family in ["security", "license"] {
        let report = "--report=sarif=-".to_owned();
        let (code, out, err) = run_with(&[family, &report], &AuditRunner::clean(), &|harness| {
            clean_workspace_with_advisories(harness);
        });
        assert_eq!(code, i32::from(family == "license"), "{out}{err}");
        let value: serde_json::Value = serde_json::from_str(&out).expect("one JSON document");
        assert_eq!(value["version"], "2.1.0");
    }
}

const SECRETS_REPORT: &str = "audit-gitleaks-7-3.sarif";

fn run_secrets_with(
    harness: &Harness,
    runner: &dyn dx_process::Runner,
) -> (
    Vec<secrets::SecretFinding>,
    Option<dx_error::DxError>,
    Vec<dx_output::DiagnosticEvent>,
) {
    let bazel = dx_exec_reports::pinned_tool::QueryBazel {
        query_runner: &harness.query,
        startup: &[],
        workspace: &harness.workspace,
    };
    dx_exec_audit::run_secrets(&dx_exec_audit::SecretsScan {
        bazel: &bazel,
        nonce: 3,
        offline: false,
        pid: 7,
        query_runner: &harness.query,
        runner,
        temp_dir: &harness.temp,
        workspace: &harness.workspace,
    })
}

fn scan_secrets(harness: &Harness) -> (Vec<String>, Vec<dx_output::DiagnosticEvent>) {
    let runner = AuditRunner::with_sarif(Some(0i32), CLEAN_SARIF);
    let (findings, incomplete, diagnostics) = run_secrets_with(harness, &runner);
    assert!(findings.is_empty(), "{findings:?}");
    assert_eq!(incomplete, None);
    let calls = runner.calls.borrow();
    assert_eq!(calls.len(), 1, "{calls:?}");
    (calls[0].clone(), diagnostics)
}

fn config_arg(argv: &[String]) -> Option<String> {
    let index = argv.iter().position(|arg| arg == "--config")?;
    argv.get(index.saturating_add(1)).cloned()
}

fn written_config(argv: &[String]) -> serde_json::Value {
    let config = config_arg(argv).expect("--config");
    let text = fs::read_to_string(config).expect("config");
    toml::from_str(&text).expect("the written config is TOML")
}

#[test]
fn secrets_scan_skips_git_ignored_paths() {
    let harness = Harness::new("audit-secrets-ignored");
    harness.query.script_git(0, "ign/\0local.env\0");
    harness.write_source(".gitleaks.toml", USER_CONFIG);
    let (argv, diagnostics) = scan_secrets(&harness);
    let git_calls = harness.query.git_calls.borrow();
    assert_eq!(git_calls.len(), 1usize, "{git_calls:?}");
    assert_eq!(git_calls[0][1..], IGNORED_QUERY);
    assert!(harness.query.calls.borrow().is_empty());
    let config = config_arg(&argv).expect("--config");
    let config_2 = PathBuf::from(config);
    assert_eq!(
        config_2.strip_prefix(&harness.temp).ok(),
        Some(Path::new("audit-gitleaks-7-3.toml")),
        "{}",
        config_2.display()
    );
    let written = written_config(&argv);
    assert_eq!(written["extend"], serde_json::json!({"useDefault": true}));
    let allowlists = written["allowlists"].as_array().expect("allowlists");
    assert_eq!(
        allowlists.first(),
        Some(&serde_json::json!({"description": "fixtures", "regexes": ["example"]})),
        "{written}"
    );
    assert_eq!(
        allowlists.get(1).map(|entry| &entry["paths"]),
        Some(&serde_json::json!(["^ign(?:/|$)", r"^local\.env$"])),
        "{written}"
    );
    assert_eq!(
        diagnostics
            .iter()
            .map(|event| (
                event.severity,
                event.tool.as_str(),
                event.path.as_deref(),
                event.message.as_str()
            ))
            .collect::<Vec<_>>(),
        vec![(
            dx_output::Severity::Warning,
            "gitleaks",
            Some(".gitleaks.toml"),
            TRUST_WARNING,
        )]
    );
}

#[test]
fn secrets_scan_without_user_config_scopes_the_default_rules() {
    let harness = Harness::new("audit-secrets-ignored-default");
    harness.query.script_git(0, "ign/\0");
    let (argv, diagnostics) = scan_secrets(&harness);
    let written = written_config(&argv);
    assert_eq!(written["extend"], serde_json::json!({"useDefault": true}));
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn secrets_scan_always_passes_a_config_and_an_empty_ignore_path() {
    let harness = Harness::new("audit-secrets-always-config");
    harness.query.script_git(0, "");
    harness.write_source(".gitleaksignore", "anything\n");
    let (argv, _) = scan_secrets(&harness);
    assert!(config_arg(&argv).is_some(), "{argv:?}");
    let index = argv
        .iter()
        .position(|arg| arg == "--gitleaks-ignore-path")
        .expect("--gitleaks-ignore-path");
    assert!(!Path::new(&argv[index + 1]).exists());
}

#[test]
fn secrets_scan_fails_on_an_allowlist_without_a_description() {
    let harness = Harness::new("audit-secrets-no-description");
    harness.query.script_git(0, "");
    harness.write_source(
        ".gitleaks.toml",
        "[extend]\nuseDefault = true\n\n[[allowlists]]\npaths = [\"a\"]\n",
    );
    let runner = AuditRunner::with_sarif(Some(0i32), CLEAN_SARIF);
    let (_, incomplete, _) = run_secrets_with(&harness, &runner);
    let error = incomplete.expect("an invalid config");
    assert_eq!(
        error.message(),
        ".gitleaks.toml:4: every allowlist needs a non-empty description"
    );
    assert_eq!(
        error.location(),
        Some(&dx_error::Location::new(".gitleaks.toml"))
    );
    assert!(runner.calls.borrow().is_empty());
}

#[test]
fn secrets_scan_fails_on_a_config_it_cannot_read() {
    let harness = Harness::new("audit-secrets-config-dir");
    harness.query.script_git(0, "");
    harness.write_source(".gitleaks.toml/kept", "");
    let runner = AuditRunner::with_sarif(Some(0i32), CLEAN_SARIF);
    let (_, incomplete, _) = run_secrets_with(&harness, &runner);
    let error = incomplete.expect("an unreadable config");
    let config = harness.workspace.join(".gitleaks.toml");
    assert!(
        error
            .message()
            .starts_with(&format!("cannot read {}: ", config.display())),
        "{error}"
    );
    assert!(runner.calls.borrow().is_empty());
}

#[test]
fn secrets_scan_extends_the_default_rules_when_git_gives_nothing() {
    for case in ["exit-128", "empty", "unscripted"] {
        for user_config in [true, false] {
            let harness = Harness::new(&format!("audit-secrets-fallback-{case}-{user_config}"));
            match case {
                "exit-128" => harness.query.script_git(128, ""),
                "empty" => harness.query.script_git(0, ""),
                _ => {}
            }
            if user_config {
                harness.write_source(".gitleaks.toml", "[extend]\nuseDefault = true\n");
            }
            let (argv, _) = scan_secrets(&harness);
            assert_eq!(
                written_config(&argv),
                serde_json::json!({"extend": {"useDefault": true}}),
                "{case} {user_config}"
            );
        }
    }
}

#[test]
fn committed_gitleaks_config_produces_a_trust_warning() {
    {
        let config = ".gitleaks.toml";
        let runner = AuditRunner::with_sarif(
            Some(0i32),
            r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"gitleaks"}},"results":[]}]}"#,
        );
        let (code, out, err) = run_with(&["security", "--report=sarif=-"], &runner, &|harness| {
            clean_workspace_with_advisories(harness);
            harness.write_source(config, "[extend]\nuseDefault = true\n");
        });
        assert_eq!(code, 0i32, "{out}{err}");
        let typed: Sarif = serde_json::from_str(&out).expect("sarif");
        let messages: Vec<&str> = typed
            .runs
            .iter()
            .flat_map(|run| run.results.iter().flatten())
            .filter_map(|result| result.message.text.as_deref())
            .collect();
        assert_eq!(messages, [TRUST_WARNING]);
        assert!(
            runner
                .calls
                .borrow()
                .iter()
                .any(|args| args.iter().any(|arg| arg == "--config"))
        );
    }
}

#[test]
fn advisory_loader_rejects_unusable_advisory_data() {
    use dx_exec_audit::AuditError;
    let absent = "file:///dx-test-advisory-mirror-absent";
    for variant in ["directory", "invalid-json", "unreachable"] {
        let harness = Harness::new(&format!("advisory-unusable-{variant}"));
        let cached = harness.workspace.join(".cache/dx/advisory/cargo.json");
        match variant {
            "directory" => fs::create_dir_all(&cached).expect("directory snapshot"),
            "invalid-json" => write_advisory(&harness, "cargo", "{"),
            _ => {}
        }
        let error = AuditError::from(
            load_advisories(
                &harness.workspace,
                "cargo",
                "cargo",
                variant == "invalid-json",
                Some(absent),
            )
            .expect_err(variant),
        );
        let expected = match variant {
            "invalid-json" => {
                matches!(error, AuditError::Advisory(AdvisoryLoadError::Parse { .. }))
            }
            _ => matches!(error, AuditError::Advisory(AdvisoryLoadError::Fetch { .. })),
        };
        assert!(expected, "{variant}: {error}");
        assert_eq!(error.code(), ErrorCode::AdvisoryRefreshFailed, "{variant}");
    }
}

#[test]
fn audit_live_names_the_lockfile_each_finding_came_from() {
    use dx_plan::args::parse;
    fn sarif_paths(harness: &Harness, report: &str, driver: &str) -> BTreeMap<String, String> {
        let sarif = fs::read_to_string(harness.workspace.join(report)).expect("sarif");
        let value: serde_json::Value = serde_json::from_str(&sarif).expect("sarif JSON");
        let runs = value["runs"].as_array().expect("runs");
        let run = runs
            .iter()
            .find(|run| {
                run["tool"]["driver"]["name"] == serde_json::Value::String(driver.to_owned())
            })
            .unwrap_or_else(|| panic!("{driver} run in {value}"));
        let mut by_package: BTreeMap<String, String> = BTreeMap::default();
        for result in run["results"].as_array().expect("results") {
            let message = result["message"]["text"].as_str().expect("message");
            let package = message.split('@').next().expect("package").to_owned();
            drop(
                by_package.insert(
                    package,
                    result["locations"][0]["physicalLocation"]["artifactLocation"]["uri"]
                        .as_str()
                        .expect("uri")
                        .to_owned(),
                ),
            );
        }
        by_package
    }
    let advisories = serde_json::json!([
        {"id": "GHSA-aaaa", "package": "pnpmonly", "versions": "1.0.0", "severity": "high", "fixed": ["1.0.1"], "set": "npm"},
    ])
    .to_string();
    let runner = AuditRunner::clean();
    let harness = Harness::new("audit-lock-paths");
    write_hubs(&harness);
    harness.write_source(
        &dx_ecosystems::Ecosystem::Npm.lockfiles()[0],
        "lockfileVersion: '9.0'\n\npackages:\n\n  'pnpmonly@1.0.0':\n    resolution: {integrity: sha512-abc}\n",
    );
    harness.write_source(
        "license.toml",
        "[policy]\nblocked = [\"AGPL-3.0-only\"]\n[policy.distributed]\nallow = []\ndeny = [\"GPL-3.0-only\"]\nreview = []\n[[inventory]]\npackage = \"pnpmonly\"\nfamily = \"cargo\"\nlicense = \"AGPL-3.0-only\"\nversions = \"1.0.0\"\ntext_present = false\n[[inventory]]\npackage = \"yarnonly\"\nfamily = \"cargo\"\nlicense = \"AGPL-3.0-only\"\nversions = \"3.0.0\"\ntext_present = false\n",
    );
    write_advisory(&harness, "npm", &advisories);
    {
        let (command, report, driver) = ("security", "vuln.sarif", "vuln");
        let invocation = parse(&[
            command.to_owned(),
            "--offline".to_owned(),
            "//:demo".to_owned(),
            format!("--report=sarif={report}"),
        ])
        .expect("parse");
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = execute(&invocation, harness.env(&runner, &mut out, &mut err));
        let out_text = String::from_utf8(out).expect("stdout");
        let err_text = String::from_utf8(err).expect("stderr");
        assert_eq!(code, 1i32, "{command}: {out_text}{err_text}");
        let by_package = sarif_paths(&harness, report, driver);
        assert_eq!(
            by_package.get("pnpmonly").map(String::as_str),
            dx_ecosystems::Ecosystem::Npm
                .lockfiles()
                .first()
                .map(String::as_str),
            "{command}: {by_package:?}"
        );
    }
}

#[test]
fn audit_live_unowned_scope_fails_usage() {
    let harness = Harness::new("audit-unowned");
    let (code, _out, err) = harness.run(&["security", "docs/cli/README.md"]);
    assert_eq!(code, 2i32, "{err}");
}

#[test]
fn audit_live_json_emits_per_family_lifecycle() {
    let runner = AuditRunner::clean();
    let (code, out, err) = run_with(&["security", "--output=json"], &runner, &|harness| {
        write_all_lock_families_with_advisories(harness);
    });
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert_eq!(
        event_kinds(&events),
        ["command_started", "notice", "command_finished"]
    );
    assert_eq!(finished_event(&events)["exit_code"], 0i32);
}

#[test]
fn audit_live_json_failure_emits_error_and_finished_one() {
    let sarif = r#"{"version": "2.1.0", "runs": [{"tool": {"driver": {"name": "gitleaks"}}, "results": [{"ruleId": "gitleaks/aws-key", "message": {"text": "AWS key"}}]}]}"#;
    let runner = AuditRunner::with_sarif(Some(1i32), sarif);
    let (code, out, err) = run_with(&["security", "--output=json"], &runner, &|harness| {
        write_all_lock_families_with_advisories(harness);
        write_cargo_inventory_licenses(harness);
    });
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "audit_failed",
            "audit security: 1 secret finding, 0 vulnerability findings, 0 uncovered files or hubs"
        )]
    );
    let events = json_events(&out);
    assert_eq!(
        event_kinds(&events),
        ["command_started", "diagnostic", "error", "command_finished"]
    );
    let gitleaks = finding(&events, "gitleaks");
    assert!(gitleaks.get("package").is_none(), "{gitleaks}");
    assert_eq!(
        event(&events, "error")["code"],
        serde_json::json!("audit_failed")
    );
    assert_eq!(
        events.last().expect("finished")["exit_code"],
        serde_json::json!(1i32)
    );
}

fn finding<'input>(events: &'input [serde_json::Value], tool: &str) -> &'input serde_json::Value {
    events
        .iter()
        .find(|event| event["event"] == "diagnostic" && event["tool"] == tool)
        .unwrap_or_else(|| panic!("missing {tool} diagnostic"))
}

fn go_vulnerability(harness: &Harness) {
    write_go_mod(harness);
    write_advisory(harness, "go", GO_ADVISORY);
}

fn denied_license(harness: &Harness) {
    write_demo_license(harness, "AGPL-3.0-only");
}

#[test]
fn audit_json_emits_each_vulnerability_and_license_finding() {
    let (code, out, err) = run_with(
        &["security", "--output=json", "//third_party/go:go"],
        &AuditRunner::clean(),
        &go_vulnerability,
    );
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let vuln = finding(&events, "vuln");
    assert_eq!(vuln["rule"], serde_json::json!("vuln/GHSA-go-test-0001"));
    assert_eq!(
        vuln["path"],
        serde_json::json!(format!(
            "third_party/go/{}",
            dx_ecosystems::Ecosystem::Go.manifest_name()
        ))
    );
    assert_eq!(
        vuln["message"],
        "github.com/google/go-cmp@v0.6.0 vulnerable to GHSA-go-test-0001 (severity high; fixed in v0.7.0)"
    );
    assert_eq!(
        vuln["package"],
        serde_json::json!({"name": "github.com/google/go-cmp", "version": "v0.6.0", "fixed": ["v0.7.0"]})
    );
    assert_eq!(
        event(&events, "error")["code"],
        serde_json::json!("audit_failed")
    );
    assert_eq!(
        event(&events, "command_finished")["diagnostics"]["error"],
        serde_json::json!(1i32),
        "{out}"
    );

    let (code_6, out_4, err_4) = run_with(
        &[
            "license",
            "--output=json",
            "//cc/private/tools/context:demo",
        ],
        &AuditRunner::clean(),
        &denied_license,
    );
    assert_eq!(code_6, 1i32, "{out_4}{err_4}");
    let events_2 = json_events(&out_4);
    let license = finding(&events_2, "license");
    assert_eq!(license["rule"], serde_json::json!("license/AGPL-3.0-only"));
    assert_eq!(
        license["path"],
        serde_json::json!(format!(
            "cc/private/tools/context/{}",
            dx_ecosystems::Ecosystem::Cargo.lockfiles()[0]
        ))
    );
    assert_eq!(
        license["message"],
        "demo@1.0.0 license AGPL-3.0-only denied in distributed"
    );
    assert_eq!(
        license["package"],
        serde_json::json!({"name": "demo", "version": "1.0.0", "license": "AGPL-3.0-only"})
    );
    assert_eq!(
        event(&events_2, "error")["code"],
        serde_json::json!("audit_failed")
    );
}

#[test]
fn audit_text_prints_one_line_per_vulnerability_and_license_finding() {
    let (code, out, err) = run_with(
        &["security", "//third_party/go:go"],
        &AuditRunner::clean(),
        &go_vulnerability,
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        (
            out.lines().map(str::to_owned).collect::<Vec<_>>(),
            err.lines().collect::<Vec<_>>()
        ),
        (
            vec![
                "Running audit security for //third_party/go:go (offline, cache-only)".to_owned(),
                format!(
                    "//third_party/go:go uses third_party/go/{} (set go) through //third_party/go:go",
                    dx_ecosystems::Ecosystem::Go.lockfile()
                ),
                format!(
                    "third_party/go/{}: error: github.com/google/go-cmp@v0.6.0 vulnerable to GHSA-go-test-0001 (severity high; fixed in v0.7.0) [vuln/GHSA-go-test-0001]",
                    dx_ecosystems::Ecosystem::Go.manifest_name()
                ),
                "dx security/license: 0 clean, 1 failed".to_owned()
            ],
            vec![
                "dx: audit_failed: audit security: 0 secret findings, 1 vulnerability finding, 0 uncovered files or hubs",
                ErrorCode::AuditFailed.explanation(),
                ErrorCode::AuditFailed.next()
            ]
        )
    );

    let (code_5, out_3, err_3) = run_with(
        &[
            "license",
            "//cc/private/tools/context:demo",
            "--report=sarif=-",
        ],
        &AuditRunner::clean(),
        &denied_license,
    );
    assert_eq!(code_5, 1i32, "{out_3}{err_3}");
    drop(serde_json::from_str::<serde_json::Value>(&out_3).expect("stdout stays SARIF"));
    assert_eq!(
        err_3.lines().map(str::to_owned).collect::<Vec<_>>(),
        [
            format!(
                "cc/private/tools/context/{}: error: demo@1.0.0 license AGPL-3.0-only denied in distributed [license/AGPL-3.0-only]",
                dx_ecosystems::Ecosystem::Cargo.lockfiles()[0]
            ),
            "dx: audit_failed: audit license: 1 license finding".to_owned(),
            ErrorCode::AuditFailed.explanation().to_owned(),
            ErrorCode::AuditFailed.next().to_owned()
        ]
    );
}

#[test]
fn audit_reports_sarif_to_file() {
    use dx_plan::args::parse;
    let runner = AuditRunner::clean();
    let harness = Harness::new("audit-reports-cargo");
    write_hubs(&harness);
    write_cargo_license_set(&harness);
    let invocation = parse(&[
        "license".to_owned(),
        "//cc/private/tools/context:hello".to_owned(),
        "--report=sarif=out.sarif".to_owned(),
    ])
    .expect("parse");
    let (code, out_text, err_text) = harness.execute_with(&invocation, &runner);
    assert_eq!(runner.calls.borrow().len(), 0);
    assert_eq!(code, 0i32, "{out_text}{err_text}");
    let sarif = fs::read_to_string(harness.workspace.join("out.sarif")).expect("sarif");
    let value: serde_json::Value = serde_json::from_str(&sarif).expect("sarif JSON");
    assert_eq!(value["version"], serde_json::json!("2.1.0"));
    assert_eq!(
        value["$schema"],
        serde_json::json!("https://json.schemastore.org/sarif-2.1.0.json")
    );
    let runs = value["runs"].as_array().expect("runs");
    assert_eq!(runs.len(), 1, "{value}");
    assert_eq!(
        runs[0]["tool"]["driver"]["name"],
        serde_json::json!("license")
    );
    assert_eq!(runs[0]["results"], serde_json::json!([]));
    assert_eq!(runs[0]["tool"]["driver"]["rules"], serde_json::json!([]));
    assert!(
        runs[0].get("invocations").is_none(),
        "complete run carries no unsuccessful invocation: {value}"
    );
    let typed: Sarif = serde_json::from_str(&sarif).expect("typed SARIF");
    assert_eq!(typed.runs.len(), 1);
    assert_eq!(typed.runs[0].tool.driver.name, "license");
}

#[test]
fn audit_sarif_run_shape_pins_family_tools_and_ordering() {
    use dx_plan::args::parse;
    let runner = AuditRunner::clean();
    let harness = Harness::new("audit-sarif-license-shape");
    write_hubs(&harness);
    write_cargo_license_set(&harness);
    let invocation = parse(&[
        "license".to_owned(),
        "//cc/private/tools/context:hello".to_owned(),
        "--report=sarif=out.sarif".to_owned(),
    ])
    .expect("parse");
    let (code, out_text, err_text) = harness.execute_with(&invocation, &runner);
    assert_eq!(code, 0i32, "{out_text}{err_text}");
    let sarif = fs::read_to_string(harness.workspace.join("out.sarif")).expect("sarif");
    let value: serde_json::Value = serde_json::from_str(&sarif).expect("sarif JSON");
    let names: Vec<&str> = value["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .map(|run| run["tool"]["driver"]["name"].as_str().expect("driver"))
        .collect();
    assert_eq!(names, vec!["license"]);
    let runner_3 = AuditRunner::clean();
    let harness_3 = Harness::new("audit-sarif-security-shape");
    write_hubs(&harness_3);
    write_all_lock_families_with_advisories(&harness_3);
    let invocation_2 =
        parse(&offline_security(&["security", "--report=sarif=out.sarif"])).expect("parse");
    let (code_4, out_text_2, err_text_2) = harness_3.execute_with(&invocation_2, &runner_3);
    assert_eq!(code_4, 0i32, "{out_text_2}{err_text_2}");
    let sarif_2 = fs::read_to_string(harness_3.workspace.join("out.sarif")).expect("sarif");
    let value_2: serde_json::Value = serde_json::from_str(&sarif_2).expect("sarif JSON");
    assert_eq!(value_2["version"], serde_json::json!("2.1.0"));
    let runs = value_2["runs"].as_array().expect("runs");
    assert_eq!(runs.len(), 3, "{value_2}");
    assert_eq!(
        runs[0]["tool"]["driver"]["name"],
        serde_json::json!("gitleaks")
    );
    assert_eq!(
        runs[1]["tool"]["driver"]["name"],
        serde_json::json!("trivy")
    );
    assert_eq!(runs[2]["tool"]["driver"]["name"], serde_json::json!("vuln"));
    for run in runs {
        assert_eq!(run["results"], serde_json::json!([]), "{value_2}");
        assert!(run.get("invocations").is_none(), "complete: {value_2}");
    }
    let sarif_text = r#"{"version": "2.1.0", "runs": [{"tool": {"driver": {"name": "gitleaks"}}, "results": [{"ruleId": "gitleaks/aws-key", "message": {"text": "AWS key"}}]}]}"#;
    let runner_2 = AuditRunner::with_sarif(Some(1i32), sarif_text);
    let (code_3, _out, _err) = run_with(&["security"], &runner_2, &|harness_2| {
        write_all_lock_families_with_advisories(harness_2);
    });
    assert_eq!(code_3, 1i32);
}

#[test]
fn audit_sarif_partial_marks_unsuccessful_while_retaining_findings() {
    use dx_plan::args::parse;
    let github = format!("{}{}", "ghp_", "a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8");
    let sarif_in = format!(
        "{{\"version\": \"2.1.0\", \"runs\": [{{\"tool\": {{\"driver\": {{\"name\": \"gitleaks\"}}}}, \"results\": [{{\"ruleId\": \"gitleaks/aws-key\", \"message\": {{\"text\": \"leaked {github}\"}}, \"locations\": [{{\"physicalLocation\": {{\"artifactLocation\": {{\"uri\": \"src/app.py\"}}}}}}]}}]}}]}}"
    );
    let runner = AuditRunner::with_sarif(Some(1i32), &sarif_in);
    let harness = Harness::new("audit-sarif-partial");
    write_hubs(&harness);
    write_all_lock_families(&harness);
    let invocation =
        parse(&["security".to_owned(), "--report=sarif=out.sarif".to_owned()]).expect("parse");
    let (code, out_text, err_text) = harness.execute_with(&invocation, &runner);
    assert_eq!(code, 1i32, "{out_text}{err_text}");
    let sarif = fs::read_to_string(harness.workspace.join("out.sarif")).expect("sarif");
    let value: serde_json::Value = serde_json::from_str(&sarif).expect("sarif JSON");
    assert_eq!(value["version"], serde_json::json!("2.1.0"));
    let runs = value["runs"].as_array().expect("runs");
    assert_eq!(runs.len(), 3, "{value}");
    assert_eq!(
        runs[0]["tool"]["driver"]["name"],
        serde_json::json!("gitleaks")
    );
    assert_eq!(
        runs[1]["tool"]["driver"]["name"],
        serde_json::json!("trivy")
    );
    assert_eq!(runs[2]["tool"]["driver"]["name"], serde_json::json!("vuln"));
    let gitleaks_results = runs[0]["results"].as_array().expect("results");
    assert_eq!(gitleaks_results.len(), 1, "{value}");
    assert_eq!(
        gitleaks_results[0]["ruleId"],
        serde_json::json!("gitleaks/aws-key")
    );
    assert!(!sarif.contains(&github), "{sarif}");
    for run in runs {
        assert_eq!(
            run["invocations"],
            serde_json::json!([{"executionSuccessful": false}]),
            "partial run must mark unsuccessful: {value}"
        );
    }
    assert_eq!(
        runs[0]["tool"]["driver"]["rules"],
        serde_json::json!([{"id": "gitleaks/aws-key"}])
    );
    assert_eq!(
        gitleaks_results[0]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        serde_json::json!("src/app.py")
    );
}

#[test]
fn audit_partial_reports_are_not_authoritative() {
    let runner = AuditRunner::clean();
    let (code, out, err) = run_with(
        &["security", "--output=json", "--report=sarif=out.sarif"],
        &runner,
        &|harness| {
            write_cargo_lock(harness);
        },
    );
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let report = event(&events, "report");
    assert_eq!(report["format"], serde_json::json!("sarif"));
    assert_eq!(report["results_complete"], serde_json::json!(false));
    let finished = events.last().expect("finished");
    assert_eq!(finished["event"], serde_json::json!("command_finished"));
    assert_eq!(finished["results_complete"], serde_json::json!(false));
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
}

#[test]
fn audit_errors_stay_typed_with_stable_display() {
    use core::error::Error as _;
    use dx_exec_audit::AuditError;
    let read = AuditError::Read {
        rel: dx_ecosystems::Ecosystem::Npm.lockfiles()[0].clone(),
        error: io::Error::new(ErrorKind::NotFound, "boom"),
    };
    assert_eq!(
        read.to_string(),
        format!(
            "could not read {}: boom",
            dx_ecosystems::Ecosystem::Npm.lockfiles()[0]
        )
    );
    assert!(read.source().is_some());
    assert_eq!(
        AuditError::NotUtf8 {
            rel: dx_ecosystems::Ecosystem::Npm.lockfiles()[0].clone(),
        }
        .to_string(),
        format!(
            "could not read {}: not valid UTF-8",
            dx_ecosystems::Ecosystem::Npm.lockfiles()[0]
        )
    );
    assert_eq!(
        AuditError::Advisory(AdvisoryLoadError::Unsupported {
            set: "cargo".to_owned(),
        })
        .to_string(),
        "could not obtain current advisory data for cargo: unsupported set"
    );
    assert_eq!(
        AuditError::Advisory(AdvisoryLoadError::Utf8 {
            set: "cargo".to_owned(),
            rel: ".cache/dx/advisory/cargo.json".to_owned(),
        })
        .to_string(),
        "could not obtain current advisory data for cargo: .cache/dx/advisory/cargo.json is not valid UTF-8"
    );
    assert_eq!(
        AuditError::Advisory(AdvisoryLoadError::Parse {
            set: "cargo".to_owned(),
            detail: "boom".to_owned(),
        })
        .to_string(),
        "could not obtain current advisory data for cargo: boom"
    );
    assert_eq!(
        AuditError::LockMissing {
            rel: dx_ecosystems::Ecosystem::Npm.lockfiles()[0].clone(),
        }
        .to_string(),
        format!(
            "could not read {}: no such file",
            dx_ecosystems::Ecosystem::Npm.lockfiles()[0]
        )
    );
    assert_eq!(
        AuditError::LockParse {
            rel: dx_ecosystems::Ecosystem::Npm.lockfiles()[0].clone(),
            detail: dx_error::DxError::failure("boom"),
        }
        .to_string(),
        format!(
            "could not parse {}: boom",
            dx_ecosystems::Ecosystem::Npm.lockfiles()[0]
        )
    );
}

#[test]
fn audit_security_and_offline_errors_are_typed() {
    use dx_exec_audit::AuditError;
    let security = AuditError::SecurityInvalid(SecurityProblem::InvalidToml {
        line: None,
        message: "unknown field `extends`".to_owned(),
    });
    assert_eq!(
        security.to_string(),
        "security.toml is invalid: unknown field `extends`"
    );
    let harness = Harness::new("audit-typed-missing");
    let missing = AuditError::from(
        load_advisories(&harness.workspace, "cargo", "cargo", true, None)
            .expect_err("offline without data fails"),
    );
    assert!(matches!(
        missing,
        AuditError::Advisory(AdvisoryLoadError::OfflineRequired { .. })
    ));
    assert_eq!(
        missing.to_string(),
        "no advisory data on disk for cargo: no cargo advisories under .cache/dx/advisory (run once without --offline to download it)"
    );
    let lock_missing = AuditError::LockMissing {
        rel: dx_ecosystems::Ecosystem::Cargo.lockfiles()[0].clone(),
    };
    assert_eq!(missing.code(), ErrorCode::OfflineRequired);
    assert_eq!(lock_missing.code(), ErrorCode::AuditFailed);
    assert_eq!(security.code(), ErrorCode::AuditFailed);
    assert_eq!(
        AuditError::Advisory(AdvisoryLoadError::OfflineRequired {
            set: "cargo".to_owned(),
            detail: missing.to_string(),
        })
        .code(),
        ErrorCode::OfflineRequired
    );
}

#[test]
fn audit_sarif_write_failures_are_fail_closed() {
    use dx_plan::args::parse;
    {
        let (format, path) = ("sarif", "missing-dir/out.sarif");
        let runner = AuditRunner::clean();
        let harness = Harness::new(&format!("audit-report-fail-{format}"));
        write_hubs(&harness);
        write_cargo_license_set(&harness);
        let invocation = parse(&[
            "license".to_owned(),
            "//cc/private/tools/context:hello".to_owned(),
            format!("--report={format}={path}"),
        ])
        .expect("parse");
        let (code, out_text, err_text) = harness.execute_with(&invocation, &runner);
        assert_eq!(code, 1i32, "{out_text}{err_text} {format}");
        let parent = harness.workspace.join("missing-dir");
        assert_eq!(
            stderr_diagnostics(&err_text),
            [(
                "report_failed",
                format!(
                    "failed to write sarif report to {}: parent directory {} does not exist",
                    parent.join("out.sarif").display(),
                    parent.display()
                )
                .as_str()
            )]
        );
        assert!(
            !parent.exists(),
            "missing parent is never created: {format}"
        );
    }
}

#[test]
fn audit_report_write_failure_json_reports_error_event() {
    use dx_plan::args::parse;
    let runner = AuditRunner::clean();
    let harness = Harness::new("audit-report-fail-json");
    write_hubs(&harness);
    write_cargo_license_set(&harness);
    let invocation = parse(&[
        "license".to_owned(),
        "//cc/private/tools/context:hello".to_owned(),
        "--report=sarif=missing-dir/out.sarif".to_owned(),
        "--output=json".to_owned(),
    ])
    .expect("parse");
    let (code, out_text, err_text) = harness.execute_with(&invocation, &runner);
    assert_eq!(code, 1i32, "{out_text}{err_text}");
    let events = json_events(&out_text);
    assert_eq!(
        event_codes(&events),
        ["report_failed", "audit_license_clean"]
    );
    let finished = finished_event(&events);
    assert_eq!(finished["exit_code"], 1i32, "{out_text}");
    assert_eq!(finished["results_complete"], false, "{out_text}");
}

#[test]
fn a_failed_report_write_still_says_why_the_audit_is_incomplete() {
    let argv = [
        "security",
        "--offline",
        "--report=sarif=missing-dir/out.sarif",
    ];
    let (code, out, err) = run_with(&argv, &AuditRunner::clean(), &write_cargo_lock);
    let mut codes: Vec<&str> = stderr_diagnostics(&err)
        .into_iter()
        .map(|(diagnostic, _)| diagnostic)
        .collect();
    codes.dedup();
    assert_eq!(
        (code, codes),
        (1i32, vec!["report_failed", "offline_required"]),
        "{out}{err}"
    );
    let (code_json, out_json, err_json) = run_with(
        &[argv[0], argv[1], argv[2], "--output=json"],
        &AuditRunner::clean(),
        &write_cargo_lock,
    );
    assert_eq!(code_json, 1i32, "{out_json}{err_json}");
    let events = json_events(&out_json);
    let mut json_codes = event_codes(&events);
    json_codes.dedup();
    assert_eq!(json_codes, ["report_failed", "offline_required"]);
    assert_eq!(
        finished_event(&events)["results_complete"],
        false,
        "{out_json}"
    );
}

#[test]
fn offline_live_missing_advisory_fails_with_offline_required() {
    let message = "audit security: failed to assess cargo: no advisory data on disk for cargo: no cargo advisories under .cache/dx/advisory (run once without --offline to download it)";
    let (code, out, err) = run_with(
        &["security", "--offline"],
        &AuditRunner::clean(),
        &|harness| {
            write_cargo_lock(harness);
        },
    );
    assert_eq!(
        (code, stderr_diagnostics(&err).first()),
        (1i32, Some(&("offline_required", message))),
        "{out}{err}"
    );
    let (code_json, out_json, err_json) = run_with(
        &["security", "--offline", "--output=json"],
        &AuditRunner::clean(),
        &|harness| {
            write_cargo_lock(harness);
        },
    );
    let events = json_events(&out_json);
    let errors: Vec<(&str, &str)> = events_of_kind(&events, "error")
        .iter()
        .map(|event| {
            (
                event["code"].as_str().unwrap_or_default(),
                event["message"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    let first_lines: Vec<(&str, Option<&str>)> = errors
        .iter()
        .map(|&(kind, text)| (kind, text.lines().next()))
        .collect();
    assert_eq!(
        (code_json, first_lines),
        (1i32, vec![("offline_required", Some(message))]),
        "{out_json}{err_json}"
    );
}
