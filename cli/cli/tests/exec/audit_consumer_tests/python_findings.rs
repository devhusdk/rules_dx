use super::{NO_ADVISORIES, clean_runner, consumer_harness, run_with, uv_module};
use crate::audit_live_tests::{write_advisory, write_cached};
use crate::test_support::{event_kinds, json_events};
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::Ecosystem;
use std::fs;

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
) -> (i32, String, String) {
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
    (code, format!("{out}{sarif}"), err)
}

#[test]
fn consumer_security_with_current_advisories_is_clean_with_no_coverage_gap() {
    let harness = consumer_harness("bare", &uv_module(), true);
    write_advisory(&harness, "pypi", NO_ADVISORIES);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("audit_security_clean"), "{out}");
    assert!(!out.contains("no advisory coverage"), "{out}");
    for phantom in [
        "cargo",
        "pnpm",
        "maven",
        "nuget",
        "examples/",
        "third_party/",
    ] {
        assert!(!out.contains(phantom), "phantom {phantom} in {out}");
    }
    assert_eq!(err, "", "{err}");
}

#[test]
fn consumer_detects_a_vulnerable_direct_package() {
    let lock = lock_with(&registry_package("django", "3.2.0"));
    let (code, out, err) = audited("direct", &lock, Some(DJANGO_ADVISORY), &[]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(out.contains("1 vulnerability findings"), "{out}");
    assert!(out.contains("vuln/PYSEC-2021-0001"), "{out}");
    assert!(
        out.contains("django@3.2.0 vulnerable to PYSEC-2021-0001"),
        "{out}"
    );
    assert!(out.contains("fixed in 3.2.5"), "{out}");
    assert!(
        out.contains(&format!("apps/frontend/{}", Ecosystem::Uv.lockfile())),
        "{out}"
    );
}

#[test]
fn consumer_detects_a_vulnerable_transitive_package() {
    let packages = format!(
        "{}{}",
        registry_package("django", "3.2.5"),
        registry_package("sqlparse", "0.4.1")
    );
    let (code, out, err) = audited(
        "transitive",
        &lock_with(&packages),
        Some(SQLPARSE_ADVISORY),
        &[],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        out.contains("sqlparse@0.4.1 vulnerable to PYSEC-2021-0002"),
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
    let (code, out, err) = audited("patched", &lock_with(&packages), Some(&combined), &[]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("audit_security_clean"), "{out}");
    assert!(!out.contains("vuln/"), "{out}");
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
    let all = format!("{out}{err}");
    assert_ne!(code, 0i32, "{all}");
    assert!(all.contains("vuln/PYSEC-2021-0001"), "{all}");
    assert!(!all.contains("audit_security_clean"), "{all}");
}

#[test]
fn consumer_missing_advisories_fail_and_name_the_offline_requirement() {
    let lock = lock_with(&registry_package("django", "3.2.5"));
    let (code, out, err) = audited("missing", &lock, None, &["--offline"]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(out.contains("failed to assess pypi-frontend"), "{out}{err}");
    assert!(out.contains("offline_required"), "{out}{err}");
    assert!(out.contains("pypi advisories"), "{out}{err}");
}

#[test]
fn consumer_malformed_lock_is_incomplete() {
    let (code, out, err) = audited("malformed", "version = [", Some(NO_ADVISORIES), &[]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(out.contains(Ecosystem::Uv.lockfile()), "{out}{err}");
    assert!(!out.contains("audit_security_clean"), "{out}");
}

#[test]
fn consumer_unassessed_sources_are_incomplete_not_clean() {
    for (case, source, reason) in [
        (
            "git",
            "{ git = \"https://example.com/x.git?rev=abc#abc\" }",
            "unsupported git revision",
        ),
        (
            "path",
            "{ path = \"vendor/x-1.0.tar.gz\" }",
            "unidentified private package",
        ),
        (
            "private",
            "{ registry = \"https://pypi.corp.example/simple\" }",
            "unidentified private package",
        ),
    ] {
        let packages = format!(
            "[[package]]\nname = \"x\"\nversion = \"1.0\"\nsource = {source}\n\n{}",
            registry_package("django", "3.2.5")
        );
        let (code, out, err) = audited(case, &lock_with(&packages), Some(NO_ADVISORIES), &[]);
        assert_ne!(code, 0i32, "{case}: {out}{err}");
        assert!(out.contains(reason), "{case}: {out}{err}");
        assert!(!out.contains("audit_security_clean"), "{case}: {out}");
    }
}

#[test]
fn consumer_unparseable_locked_version_is_incomplete() {
    let lock = lock_with(&registry_package("django", "banana"));
    let (code, out, err) = audited("version", &lock, Some(DJANGO_ADVISORY), &[]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(out.contains("unsupported version syntax"), "{out}{err}");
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
        "schema_version = 1\n[[exception]]\nadvisory = \"PYSEC-2021-0001\"\n\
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
    assert!(!out.contains("vuln/PYSEC"), "{out}");
}

#[test]
fn accept_writes_an_exception_that_covers_the_finding_and_is_a_no_op_twice() {
    let harness = consumer_harness("accept", &uv_module(), true);
    harness.write_source(
        &format!("apps/frontend/{}", Ecosystem::Uv.lockfile()),
        &lock_with(&registry_package("django", "3.2.0")),
    );
    write_advisory(&harness, "pypi", DJANGO_ADVISORY);
    let before = "# keep this comment\nschema_version = 1\n";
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
    assert!(written.contains("versions = \"=3.2.0\""), "{written}");
    let (code_19, out_18, err_18) = run_with(
        &["security", "--output=json", "pypi-frontend"],
        &runner,
        &harness,
    );
    assert_eq!(code_19, 0i32, "{out_18}{err_18}");
    assert!(!out_18.contains("vuln/PYSEC"), "{out_18}");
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
    assert!(!out.contains("PYSEC"), "{out}");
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
    assert!(
        sarif.contains(&format!("services/worker/{}", Ecosystem::Uv.lockfile())),
        "{sarif}"
    );
    assert!(!sarif.contains("apps/frontend"), "{sarif}");
}

#[test]
fn consumer_unknown_and_unowned_scopes_fail_closed() {
    let harness = consumer_harness("unknown", &uv_module(), true);
    let runner = clean_runner();
    let (code, _, err) = run_with(&["security", "cargo"], &runner, &harness);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("no owning dependency set"), "{err}");
    let runner_4 = clean_runner();
    let (code_16, _, err_15) = run_with(&["security", "docs/cli/README.md"], &runner_4, &harness);
    assert_eq!(code_16, 2i32, "{err_15}");
    assert!(err_15.contains("no owning dependency set"), "{err_15}");
}

#[test]
fn consumer_missing_lock_is_incomplete_in_both_families() {
    let harness = consumer_harness("missing-lock", &uv_module(), false);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json"], &runner, &harness);
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(err.contains("failed to assess pypi-frontend"), "{err}");
    assert!(
        err.contains(&format!("apps/frontend/{}", Ecosystem::Uv.lockfile())),
        "{err}"
    );
    let runner_3 = clean_runner();
    let (code_15, _, err_14) = run_with(&["license", "pypi-worker"], &runner_3, &harness);
    assert_ne!(code_15, 0i32, "{err_14}");
    assert!(err_14.contains("failed to assess pypi-worker"), "{err_14}");
    assert!(
        err_14.contains(&format!("services/worker/{}", Ecosystem::Uv.lockfile())),
        "{err_14}"
    );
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
    let (code, out, err) = run_with(&["security", "pypi-frontend"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("failed to assess pypi-frontend"), "{err}");
    assert!(
        err.contains(&format!("apps/frontend/{}", Ecosystem::Uv.lockfile())),
        "{err}"
    );
    assert!(err.contains("leaves the workspace"), "{err}");
    let runner_2 = clean_runner();
    let (code_14, out_15, err_13) = run_with(&["license", "pypi-worker"], &runner_2, &harness);
    assert_eq!(code_14, 1i32, "{out_15}{err_13}");
    assert!(err_13.contains("failed to assess pypi-worker"), "{err_13}");
    assert!(
        err_13.contains(&format!("services/worker/{}", Ecosystem::Uv.lockfile())),
        "{err_13}"
    );
    assert!(err_13.contains("leaves the workspace"), "{err_13}");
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
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(err, "", "{err}");
}

#[test]
fn consumer_license_reports_no_packages_and_exits_zero() {
    let harness = consumer_harness("license", &uv_module(), true);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["license", "--output=json"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let kinds = event_kinds(&events);
    assert!(kinds.contains(&"notice"), "{out}");
    assert_eq!(err, "", "{err}");
}

#[test]
fn configured_and_builtin_selection_agree_on_names_and_scopes() {
    let registry = dependency_sets::discover(&uv_module(), &|rel| Err(rel.to_owned()))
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
        let audit =
            dx_exec_audit::resolve_configured_audit_sets(&registry, &[selector.to_owned()], &[])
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
fn excluded_sets_and_secret_paths_are_skipped_unless_named() {
    let registry = dependency_sets::discover(&uv_module(), &|rel| Err(rel.to_owned()))
        .expect("registry")
        .expect("present");
    let excludes = vec!["//services/...".to_owned()];
    let names = |selector: &str| -> Vec<String> {
        dx_exec_audit::resolve_configured_audit_sets(&registry, &[selector.to_owned()], &excludes)
            .expect("audit resolves")
            .into_iter()
            .map(|set| set.name)
            .collect()
    };
    assert_eq!(names("//..."), ["pypi-frontend"]);
    assert_eq!(names("pypi-worker"), ["pypi-worker"]);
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
