#[cfg(unix)]
use super::package_licenses;
use super::{
    NO_ADVISORIES, assert_unassessed, clean_runner, consumer_harness, error_event, findings,
    results_complete, run_with, sarif_results, uv_module, vuln_packages,
};
use crate::audit_live_tests::{seed_yanked, write_advisory, write_cached};
use crate::test_support::{event_codes, event_kinds, json_events};
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::Ecosystem;
use std::fs;
use std::io::ErrorKind;

fn frontend_lock() -> String {
    format!("apps/frontend/{}", Ecosystem::Uv.lockfile())
}

fn codes(out: &str) -> Vec<String> {
    event_codes(&json_events(out))
        .into_iter()
        .map(str::to_owned)
        .collect()
}

const DJANGO_ADVISORY: &str = r#"[{
        "id": "PYSEC-2021-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "PyPI", "name": "Django"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "3.2"}, {"fixed": "3.2.5"}]}]
        }]
    }]"#;
const SQLPARSE_ADVISORY: &str = r#"[{
        "id": "PYSEC-2021-0002",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "PyPI", "name": "SQLParse"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"fixed": "0.4.4"}]}]
        }]
    }]"#;

fn lock_with(packages: &str) -> String {
    format!(
        "version = 1\nrequires-python = \">=3.9\"\n\n\
         [[package]]\nname = \"project\"\nversion = \"0.1.0\"\n\
         source = {{ virtual = \".\" }}\ndependencies = [{{ name = \"django\" }}]\n\n{packages}"
    )
}

fn registry_package(name: &str, version: &str) -> String {
    format!(
        "[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n\
         source = {{ registry = \"https://pypi.org/simple\" }}\n\n"
    )
}

fn audited(
    name: &str,
    lock: &str,
    advisories: Option<&str>,
    extra: &[&str],
) -> (i32, String, String, String) {
    let harness = consumer_harness(name, &uv_module(), true);
    harness.write_source(&format!("apps/frontend/{}", Ecosystem::Uv.lockfile()), lock);
    if let Some(json) = advisories {
        write_advisory(&harness, "pypi", json);
    }
    let runner = clean_runner();
    let mut argv = vec!["security", "--output=json", "pypi-frontend"];
    argv.extend_from_slice(extra);
    argv.extend_from_slice(&["--report", "sarif=audit.sarif"]);
    let (code, out, err) = run_with(&argv, &runner, &harness);
    let sarif = fs::read_to_string(harness.workspace.join("audit.sarif")).unwrap_or_default();
    (code, out, sarif, err)
}

#[test]
fn consumer_security_with_current_advisories_is_clean_with_no_coverage_gap() {
    let harness = consumer_harness("bare", &uv_module(), true);
    write_advisory(&harness, "pypi", NO_ADVISORIES);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert_eq!(
        event_kinds(&events),
        ["command_started", "notice", "command_finished"],
        "{out}"
    );
    assert_eq!(events[1]["code"], "audit_security_clean", "{out}");
    assert_eq!(events[1]["message"], "clean", "{out}");
    assert_eq!(err, "", "{err}");
}

#[test]
fn consumer_detects_a_vulnerable_direct_package() {
    let lock = lock_with(&registry_package("django", "3.2.0"));
    let (code, out, sarif, err) = audited("direct", &lock, Some(DJANGO_ADVISORY), &[]);
    assert_eq!(code, 1i32, "{out}{err}");
    let found = [("vuln/PYSEC-2021-0001".to_owned(), frontend_lock())];
    assert_eq!(findings(&out), found, "{out}");
    assert_eq!(sarif_results(&sarif), found, "{sarif}");
    assert_eq!(
        vuln_packages(&out),
        [serde_json::json!({"name": "django", "version": "3.2.0", "fixed": ["3.2.5"]})],
        "{out}"
    );
    assert_eq!(codes(&out), ["audit_failed"], "{out}");
}

#[test]
fn consumer_detects_a_vulnerable_transitive_package() {
    let packages = format!(
        "{}{}",
        registry_package("django", "3.2.5"),
        registry_package("sqlparse", "0.4.1")
    );
    let (code, out, _, err) = audited(
        "transitive",
        &lock_with(&packages),
        Some(SQLPARSE_ADVISORY),
        &[],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [("vuln/PYSEC-2021-0002".to_owned(), frontend_lock())],
        "{out}"
    );
    assert_eq!(
        vuln_packages(&out),
        [serde_json::json!({"name": "sqlparse", "version": "0.4.1", "fixed": ["0.4.4"]})],
        "{out}"
    );
}

#[test]
fn consumer_accepts_the_patched_version() {
    let packages = format!(
        "{}{}",
        registry_package("django", "3.2.5"),
        registry_package("sqlparse", "0.4.4")
    );
    let combined = format!(
        "{},{}",
        DJANGO_ADVISORY.trim_end_matches(']'),
        SQLPARSE_ADVISORY.trim_start_matches('[')
    );
    let (code, out, sarif, err) = audited("patched", &lock_with(&packages), Some(&combined), &[]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(codes(&out), ["audit_security_clean"], "{out}");
    assert_eq!(findings(&out), [], "{out}");
    assert_eq!(sarif_results(&sarif), [], "{sarif}");
}

#[test]
fn consumer_offline_reports_findings_from_older_cached_advisories() {
    let harness = consumer_harness("stale", &uv_module(), true);
    let lock = lock_with(&registry_package("django", "3.2.0"));
    harness.write_source(
        &format!("apps/frontend/{}", Ecosystem::Uv.lockfile()),
        &lock,
    );
    write_cached(&harness, "pypi", "2020-01-01", DJANGO_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(
        &["security", "--output=json", "--offline", "pypi-frontend"],
        &runner,
        &harness,
    );
    assert_ne!(code, 0i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [("vuln/PYSEC-2021-0001".to_owned(), frontend_lock())],
        "{out}"
    );
    assert_eq!(codes(&out), ["audit_failed"], "{out}");
}

#[test]
fn consumer_missing_advisories_fail_and_name_the_offline_requirement() {
    let lock = lock_with(&registry_package("django", "3.2.5"));
    let (code, out, _, err) = audited("missing", &lock, None, &["--offline"]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert_unassessed(&out, "pypi-frontend", "pypi", true);
}

#[test]
fn consumer_malformed_lock_is_incomplete() {
    let (code, out, _, err) = audited("malformed", "version = [", Some(NO_ADVISORIES), &[]);
    assert_ne!(code, 0i32, "{out}{err}");
    let (error_code, message) = error_event(&out);
    assert_eq!(error_code, "audit_failed", "{out}");
    assert!(
        message.starts_with(&format!(
            "audit security: could not parse {}: ",
            frontend_lock()
        )),
        "{out}"
    );
    assert!(!results_complete(&out), "{out}");
}

#[test]
fn consumer_unassessed_sources_are_incomplete_not_clean() {
    for (case, source, kind, address, revision) in [
        (
            "git",
            "{ git = \"https://github.com/o/x.git?rev=main#4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e\" }",
            "Git repository",
            "https://github.com/o/x.git",
            "4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e",
        ),
        (
            "path",
            "{ path = \"vendor/x-1.0.tar.gz\" }",
            "archive",
            "vendor/x-1.0.tar.gz",
            "1.0",
        ),
        (
            "directory",
            "{ directory = \"../../..\" }",
            "directory",
            "../../..",
            "1.0",
        ),
        (
            "url",
            "{ url = \"https://made:up@example.com/made-up/x-1.0.tar.gz?sig=made-up\" }",
            "URL",
            "https://example.com#5366eddf90639c8e305a690dda504bf8",
            "1.0",
        ),
        (
            "private",
            "{ registry = \"https://pypi.corp.example/made-up/simple\" }",
            "private registry",
            "https://pypi.corp.example#e3ce0dd6b47fb71e0516607684cc9134",
            "1.0",
        ),
    ] {
        let packages = format!(
            "[[package]]\nname = \"x\"\nversion = \"1.0\"\nsource = {source}\n\n{}",
            registry_package("django", "3.2.5")
        );
        let (code, out, _, err) = audited(case, &lock_with(&packages), Some(NO_ADVISORIES), &[]);
        assert_ne!(code, 0i32, "{case}: {out}{err}");
        let mirror = if case == "private" {
            " add the address of a registry that only mirrors the public one to `registry_mirrors` in security.toml,"
        } else {
            ""
        };
        assert_eq!(
            error_event(&out),
            (
                "audit_failed".to_owned(),
                format!(
                    "audit security: incomplete assessment: x in pypi-frontend comes from the {kind} {address} at {revision}\nadvisories cover only registry releases; use a release from the registry,{mirror} or accept a package you have reviewed: dx security --accept 'package:pypi-frontend:x:{address}:{revision}' --reason '<reason>' --expires <YYYY-MM-DD>"
                )
            ),
            "{case}: {out}"
        );
        assert!(!results_complete(&out), "{case}: {out}");
    }
}

#[test]
fn consumer_local_packages_inside_the_workspace_are_left_out() {
    for kind in ["directory", "editable"] {
        let packages = format!(
            "[[package]]\nname = \"x\"\nversion = \"1.0\"\nsource = {{ {kind} = \"../../libs/x\" }}\n\n{}",
            registry_package("django", "3.2.5")
        );
        let harness = consumer_harness(kind, &uv_module(), true);
        harness.write_source(&frontend_lock(), &lock_with(&packages));
        harness.write_source("libs/x/pyproject.toml", "");
        write_advisory(&harness, "pypi", NO_ADVISORIES);
        let argv = ["security", "--output=json", "pypi-frontend"];
        let (code, out, err) = run_with(&argv, &clean_runner(), &harness);
        assert_eq!(code, 0i32, "{kind}: {out}{err}");
    }
}

fn git_package(name: &str) -> String {
    format!(
        "[[package]]\nname = \"{name}\"\nversion = \"1.0\"\n\
         source = {{ git = \"https://github.com/o/{name}.git?rev=main#4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e\" }}\n\n"
    )
}

fn accept_entry(package: &str, expires: &str) -> String {
    format!(
        "[[exception]]\nset = \"pypi-frontend\"\npackage = \"{package}\"\nsource = \"https://github.com/o/{package}.git\"\nrevision = \"4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e\"\nreason = \"Reviewed.\"\nexpires = \"{expires}\"\n"
    )
}

#[test]
fn a_package_exception_accepts_that_package_until_it_expires() {
    let live = "2999-01-01";
    let git = git_package("x");
    let two = [git.clone(), git_package("y")].concat();
    let quoted = git_package("it's");
    let fixed = registry_package("x", "1.0");
    let accepted_x = accept_entry("x", live);
    let moved = git.replace(
        "#4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e",
        "#0e9d8c7b6a5f4e3d2c1b6a8f5e3c9d7a0b1e2c4f",
    );
    let forked = git.replace("/o/x", "/other/x");
    let obsolete = "matches no package from outside a registry; remove it explicitly";
    for (case, packages, policy, problem) in [
        ("accepted", &git, accepted_x.clone(), None),
        (
            "expired",
            &git,
            accept_entry("x", "2000-01-01"),
            Some(
                "pypi-frontend:x:https://github.com/o/x.git:4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e: risk exception expired 2000-01-01",
            ),
        ),
        (
            "second",
            &two,
            accepted_x.clone(),
            Some(
                "dx security --accept 'package:pypi-frontend:y:https://github.com/o/y.git:4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e'",
            ),
        ),
        (
            "quoted",
            &quoted,
            accepted_x.clone(),
            Some(
                "dx security --accept 'package:pypi-frontend:it'\\''s:https://github.com/o/it'\\''s.git:4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e'",
            ),
        ),
        (
            "other_commit",
            &moved,
            accepted_x.clone(),
            Some(
                "dx security --accept 'package:pypi-frontend:x:https://github.com/o/x.git:0e9d8c7b6a5f4e3d2c1b6a8f5e3c9d7a0b1e2c4f'",
            ),
        ),
        ("stale_commit", &moved, accepted_x.clone(), Some(obsolete)),
        (
            "other_source",
            &forked,
            accepted_x.clone(),
            Some(
                "dx security --accept 'package:pypi-frontend:x:https://github.com/other/x.git:4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e'",
            ),
        ),
        ("stale_source", &forked, accepted_x.clone(), Some(obsolete)),
        ("obsolete", &fixed, accepted_x, Some(obsolete)),
    ] {
        let harness = consumer_harness(case, &uv_module(), true);
        harness.write_source(&frontend_lock(), &lock_with(packages));
        harness.write_source("security.toml", &policy);
        write_advisory(&harness, "pypi", NO_ADVISORIES);
        seed_yanked(&harness, "pypi", &["x"]);
        let argv = ["security", "--output=json", "pypi-frontend"];
        let (code, out, err) = run_with(&argv, &clean_runner(), &harness);
        match problem {
            None => assert_eq!(code, 0i32, "{case}: {out}{err}"),
            Some(want) => {
                assert_eq!(code, 1i32, "{case}: {out}{err}");
                let (_, message) = error_event(&out);
                assert!(message.contains(want), "{case}: {message}");
            }
        }
    }
}

#[test]
fn a_package_exception_fits_only_the_exact_private_registry() {
    let from = |address: &str| {
        lock_with(&registry_package("x", "1.0").replace("https://pypi.org/simple", address))
    };
    let accepted = "https://nexus.example.com/team-a/simple";
    let harness = consumer_harness("exact-registry", &uv_module(), true);
    harness.write_source(&frontend_lock(), &from(accepted));
    write_advisory(&harness, "pypi", NO_ADVISORIES);
    let audit = || run_with(&["security", "--output=json"], &clean_runner(), &harness);
    let (code, out, err) = audit();
    assert_eq!(code, 1i32, "{out}{err}");
    let (_, message) = error_event(&out);
    let spec = message
        .split_once("--accept '")
        .and_then(|(_, rest)| rest.split_once('\''))
        .map(|(spec, _)| spec)
        .expect("a line to paste");
    let accept = [
        "security",
        "--output=json",
        "--accept",
        spec,
        "--reason",
        "Reviewed.",
        "--expires",
        "2999-01-01",
    ];
    let (accept_code, accept_out, accept_err) = run_with(&accept, &clean_runner(), &harness);
    assert_eq!(accept_code, 0i32, "{accept_out}{accept_err}");
    let policy = fs::read_to_string(harness.workspace.join("security.toml")).expect("policy");
    for text in [&message, &policy] {
        assert!(!text.contains("team-a"), "{text}");
    }
    for (address, exit) in [
        (accepted, 0i32),
        ("https://ci:made-up@nexus.example.com/team-a/simple", 0i32),
        ("https://nexus.example.com/team-b/simple", 1i32),
    ] {
        harness.write_source(&frontend_lock(), &from(address));
        let (found, found_out, found_err) = audit();
        assert_eq!(found, exit, "{address}: {found_out}{found_err}");
    }
}

#[test]
fn a_package_from_an_unreadable_address_cannot_be_accepted() {
    let git = git_package("x").replace("https://github.com/o/x.git", "https://[::1]:80a/made-up");
    let harness = consumer_harness("unreadable", &uv_module(), true);
    harness.write_source(&frontend_lock(), &lock_with(&git));
    write_advisory(&harness, "pypi", NO_ADVISORIES);
    let (code, out, err) = run_with(&["security", "--output=json"], &clean_runner(), &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        error_event(&out).1,
        "audit security: incomplete assessment: x in pypi-frontend comes from the Git repository an unreadable address at 4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e"
    );
}

#[test]
fn accept_writes_an_entry_for_an_unassessed_package_and_renews_it() {
    let harness = consumer_harness("accept", &uv_module(), true);
    harness.write_source(&frontend_lock(), &lock_with(&git_package("x")));
    write_advisory(&harness, "pypi", NO_ADVISORIES);
    let accept = |spec: &str, expires: &str| {
        let argv = [
            "security",
            "--output=json",
            "--accept",
            spec,
            "--reason",
            "Reviewed.",
            "--expires",
            expires,
        ];
        run_with(&argv, &clean_runner(), &harness)
    };
    let policy = harness.workspace.join("security.toml");
    let (missed, missed_out, _) = accept("package:pypi-frontend:x", "2999-01-01");
    assert_eq!(missed, 2i32, "{missed_out}");
    assert!(!policy.exists());
    for expires in ["2998-01-01", "2999-01-01"] {
        let (code, out, err) = accept(
            "package:pypi-frontend:x:https://github.com/o/x.git:4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e",
            expires,
        );
        assert_eq!(code, 0i32, "{out}{err}");
        let written = fs::read_to_string(&policy).expect("security.toml");
        assert_eq!(written.matches("[[exception]]").count(), 1, "{written}");
        for line in [
            "set = \"pypi-frontend\"",
            "package = \"x\"",
            "source = \"https://github.com/o/x.git\"",
            "revision = \"4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e\"",
            &format!("expires = \"{expires}\""),
        ] {
            assert!(written.contains(line), "{line}: {written}");
        }
        let (audit, audit_out, _) =
            run_with(&["security", "--output=json"], &clean_runner(), &harness);
        assert_eq!(audit, 0i32, "{audit_out}");
    }
}

#[test]
fn consumer_one_version_from_two_sources_is_assessed_for_each() {
    let public = registry_package("django", "3.2.0");
    let private = public.replace("pypi.org", "pypi.corp.example");
    for (order, packages) in [
        ("public_first", [public.as_str(), &private]),
        ("private_first", [private.as_str(), &public]),
    ] {
        let lock = lock_with(&packages.concat());
        let (code, out, _, err) = audited(order, &lock, Some(DJANGO_ADVISORY), &[]);
        assert_ne!(code, 0i32, "{order}: {out}{err}");
        assert_eq!(
            vuln_packages(&out),
            [serde_json::json!({"name": "django", "version": "3.2.0", "fixed": ["3.2.5"]})],
            "{order}: {out}"
        );
        assert!(
            out.contains(
                "django in pypi-frontend comes from the private registry https://pypi.corp.example#33af5c167627ef8c994721e2118716ca at 3.2.0"
            ),
            "{order}: {out}"
        );
    }
}

#[test]
fn consumer_unparsable_locked_version_is_incomplete() {
    let lock = lock_with(&registry_package("django", "banana"));
    let (code, out, _, err) = audited("version", &lock, Some(DJANGO_ADVISORY), &[]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert_eq!(
        error_event(&out),
        (
            "audit_failed".to_owned(),
            "audit security: incomplete assessment: django in pypi-frontend has an unsupported version syntax"
                .to_owned()
        ),
        "{out}"
    );
    assert!(!results_complete(&out), "{out}");
}

#[test]
fn consumer_a_broken_lock_is_reported_whether_its_set_is_audited_or_not() {
    let worker = format!("services/worker/{}", Ecosystem::Uv.lockfile());
    for (name, scope, code) in [
        ("audited", None, "audit_failed"),
        ("other", Some("pypi-frontend"), "invalid_config"),
    ] {
        let harness = consumer_harness(name, &uv_module(), true);
        harness.write_source(&worker, "version = 1\n[[package]]\nname = \"a\"\n");
        write_advisory(&harness, "pypi", NO_ADVISORIES);
        let mut argv = vec!["security", "--output=json"];
        argv.extend(scope);
        let (exit, out, err) = run_with(&argv, &clean_runner(), &harness);
        assert_ne!(exit, 0i32, "{name}: {out}{err}");
        let (found, message) = error_event(&out);
        assert_eq!(found, code, "{name}: {out}");
        assert!(message.contains(&worker), "{name}: {out}");
        assert!(message.contains("on line 2"), "{name}: {out}");
    }
}

#[test]
fn consumer_security_toml_exception_exempts_a_configured_set_finding() {
    let harness = consumer_harness("exception", &uv_module(), true);
    harness.write_source(
        &format!("apps/frontend/{}", Ecosystem::Uv.lockfile()),
        &lock_with(&registry_package("django", "3.2.0")),
    );
    write_advisory(&harness, "pypi", DJANGO_ADVISORY);
    harness.write_source(
        "security.toml",
        "[[exception]]\nadvisory = \"PYSEC-2021-0001\"\n\
         package = \"Django\"\nset = \"pypi-frontend\"\nversions = \">=3.2, <3.2.5\"\n\
         reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
    );
    let runner = clean_runner();
    let (code, out, err) = run_with(
        &["security", "--output=json", "pypi-frontend"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(findings(&out), [], "{out}");
}

#[test]
fn accept_writes_an_exception_that_covers_the_finding_and_is_a_no_op_twice() {
    let harness = consumer_harness("accept", &uv_module(), true);
    harness.write_source(
        &format!("apps/frontend/{}", Ecosystem::Uv.lockfile()),
        &lock_with(&registry_package("django", "3.2.0")),
    );
    write_advisory(&harness, "pypi", DJANGO_ADVISORY);
    let before = "# keep this comment\n";
    harness.write_source("security.toml", before);
    let runner = clean_runner();
    let accept = [
        "security",
        "--output=json",
        "pypi-frontend",
        "--accept",
        "PYSEC-2021-0001:Django",
        "--reason",
        "reviewed",
        "--expires",
        "2999-01-01",
    ];
    let (code, out, err) = run_with(&accept, &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    let written =
        fs::read_to_string(harness.workspace.join("security.toml")).expect("security.toml");
    assert!(written.starts_with(before), "{written}");
    let policy = dx_audit::exception::load_security(Some(&written)).expect("security.toml");
    let accepted: Vec<(&str, &str, (&str, &str), &str)> = policy
        .exceptions
        .iter()
        .map(|exception| {
            (
                exception.advisory.as_str(),
                exception.package.as_str(),
                exception.target.entry(),
                exception.versions.as_str(),
            )
        })
        .collect();
    assert_eq!(
        accepted,
        [(
            "PYSEC-2021-0001",
            "django",
            ("set", "pypi-frontend"),
            "=3.2.0"
        )],
        "{written}"
    );
    let (code_19, out_18, err_18) = run_with(
        &["security", "--output=json", "pypi-frontend"],
        &runner,
        &harness,
    );
    assert_eq!(code_19, 0i32, "{out_18}{err_18}");
    assert_eq!(findings(&out_18), [], "{out_18}");
    let (code_18, out_17, err_17) = run_with(&accept, &runner, &harness);
    assert_eq!(code_18, 0i32, "{out_17}{err_17}");
    let again = fs::read_to_string(harness.workspace.join("security.toml")).expect("security.toml");
    assert_eq!(again, written);
}

#[test]
fn accept_that_matches_no_finding_fails_and_leaves_the_file_alone() {
    let harness = consumer_harness("accept-none", &uv_module(), true);
    write_advisory(&harness, "pypi", NO_ADVISORIES);
    let runner = clean_runner();
    let (code, out, err) = run_with(
        &[
            "security",
            "--output=json",
            "pypi-frontend",
            "--accept",
            "PYSEC-2021-0001",
            "--reason",
            "reviewed",
            "--expires",
            "2999-01-01",
        ],
        &runner,
        &harness,
    );
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(!harness.workspace.join("security.toml").exists());
}

#[test]
fn consumer_name_and_scope_select_the_same_set() {
    let harness = consumer_harness("select", &uv_module(), true);
    write_advisory(&harness, "pypi", NO_ADVISORIES);
    harness.write_source(
        &format!("services/worker/{}", Ecosystem::Uv.lockfile()),
        &lock_with(&registry_package("django", "3.2.0")),
    );
    write_advisory(&harness, "pypi", DJANGO_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(
        &["security", "--output=json", "pypi-frontend"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(findings(&out), [], "{out}");
    let runner_5 = clean_runner();
    let (code_17, out_16, err_16) = run_with(
        &[
            "security",
            "--output=json",
            "services/worker/jobs",
            "--report",
            "sarif=select.sarif",
        ],
        &runner_5,
        &harness,
    );
    assert_eq!(code_17, 1i32, "{out_16}{err_16}");
    let sarif = fs::read_to_string(harness.workspace.join("select.sarif")).expect("sarif");
    assert_eq!(
        sarif_results(&sarif),
        [(
            "vuln/PYSEC-2021-0001".to_owned(),
            format!("services/worker/{}", Ecosystem::Uv.lockfile())
        )],
        "{sarif}"
    );
}

#[test]
fn consumer_unknown_and_unowned_scopes_fail_closed() {
    let harness = consumer_harness("unknown", &uv_module(), true);
    let runner = clean_runner();
    for scope in ["cargo", "docs/cli/README.md"] {
        let (code, out, err) = run_with(&["security", "--output=json", scope], &runner, &harness);
        assert_eq!(code, 2i32, "{out}{err}");
        let (error_code, message) = error_event(&out);
        assert_eq!(error_code, "invalid_arguments", "{out}");
        assert!(
            message.starts_with(&format!("no owning dependency set for \"{scope}\";")),
            "{out}"
        );
        assert!(
            runner.calls.borrow().is_empty(),
            "{:?}",
            runner.calls.borrow()
        );
    }
}

#[test]
fn consumer_missing_lock_is_incomplete_in_both_families() {
    let harness = consumer_harness("missing-lock", &uv_module(), false);
    let runner = clean_runner();
    for (family, set, dir) in [
        ("security", "pypi-frontend", "apps/frontend"),
        ("license", "pypi-worker", "services/worker"),
    ] {
        let (code, out, err) = run_with(&[family, "--output=json", set], &runner, &harness);
        assert_ne!(code, 0i32, "{out}{err}");
        assert_eq!(
            error_event(&out),
            (
                "audit_failed".to_owned(),
                format!(
                    "audit {family}: failed to assess {set}: could not read {dir}/{}: no such file",
                    Ecosystem::Uv.lockfile()
                )
            ),
            "{out}"
        );
    }
}

#[cfg(unix)]
#[test]
fn consumer_symlinked_lock_leaving_the_workspace_fails_in_both_families() {
    let harness = consumer_harness("escaping-lock", &uv_module(), false);
    let outside = harness.temp.join(Ecosystem::Uv.lockfile());
    fs::write(&outside, crate::test_support::UV_LOCK).unwrap();
    for rel in [
        &format!("apps/frontend/{}", Ecosystem::Uv.lockfile()),
        &format!("services/worker/{}", Ecosystem::Uv.lockfile()),
    ] {
        std::os::unix::fs::symlink(&outside, harness.workspace.join(rel)).unwrap();
    }
    let runner = clean_runner();
    for (family, set, dir) in [
        ("security", "pypi-frontend", "apps/frontend"),
        ("license", "pypi-worker", "services/worker"),
    ] {
        let (code, out, err) = run_with(&[family, "--output=json", set], &runner, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        let (error_code, message) = error_event(&out);
        assert_eq!(error_code, "audit_failed", "{out}");
        assert!(
            message.starts_with(&format!(
                "audit {family}: failed to assess {set}: could not read {dir}/{}: ",
                Ecosystem::Uv.lockfile()
            )),
            "{out}"
        );
        assert!(message.ends_with("leaves the workspace"), "{out}");
    }
}

#[cfg(unix)]
#[test]
fn consumer_symlinked_lock_inside_the_workspace_is_read() {
    let harness = consumer_harness("inside-lock", &uv_module(), false);
    harness.write_source(
        &format!("locks/{}", Ecosystem::Uv.lockfile()),
        crate::test_support::UV_LOCK,
    );
    for rel in [
        &format!("apps/frontend/{}", Ecosystem::Uv.lockfile()),
        &format!("services/worker/{}", Ecosystem::Uv.lockfile()),
    ] {
        std::os::unix::fs::symlink(
            harness
                .workspace
                .join(format!("locks/{}", Ecosystem::Uv.lockfile())),
            harness.workspace.join(rel),
        )
        .unwrap();
    }
    let runner = clean_runner();
    let (code, out, err) = run_with(&["license", "--output=json"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(results_complete(&out), "{out}");
    assert_eq!(
        package_licenses(&out),
        [("anyio".to_owned(), "UNKNOWN".to_owned())],
        "{out}"
    );
}

#[test]
fn configured_and_builtin_selection_agree_on_names_and_scopes() {
    let registry = dependency_sets::discover(&uv_module(), &|_| Err(ErrorKind::NotFound.into()))
        .expect("registry")
        .expect("present");
    for selector in [
        "pypi-frontend",
        "pypi-worker",
        "apps/frontend/app",
        "//...",
        "services/worker/...",
    ] {
        let update =
            dependency_sets::resolve(&registry, &[selector.to_owned()]).expect("update resolves");
        let audit = dx_exec_audit::resolve_configured_audit_sets(&registry, &[selector.to_owned()])
            .expect("audit resolves");
        let mut update_names: Vec<&str> = update
            .iter()
            .map(|target| target.set.name.as_str())
            .collect();
        update_names.sort_unstable();
        let mut audit_names: Vec<&str> = audit.iter().map(|set| set.name.as_str()).collect();
        audit_names.sort_unstable();
        assert_eq!(update_names, audit_names, "{selector}");
    }
}

#[test]
fn secret_scans_leave_out_only_whole_excluded_trees() {
    assert_eq!(
        dx_exec_audit::excluded_dirs(&[
            "//...".to_owned(),
            "//third_party/...".to_owned(),
            "//vendor/...:all".to_owned(),
            "//pkg:all".to_owned(),
        ]),
        ["third_party/", "vendor/"]
    );
    for pattern in [
        "//vendor/...",
        "//vendor/...:all",
        "//vendor/...:*",
        "//vendor/...:all-targets",
    ] {
        assert_eq!(
            dx_exec_audit::excluded_dirs(&[pattern.to_owned()]),
            ["vendor/"],
            "{pattern}"
        );
    }
}
