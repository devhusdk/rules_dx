#[cfg(test)]
mod tests {
    use super::super::audit_live_tests::{AuditRunner, seed_yanked, write_advisory, write_cached};
    use super::super::test_support::Harness;
    use super::super::test_support::{LAST_EVENT, encode_bep, write_bep_artifact};
    use super::super::test_support::{event_kinds, json_events};
    use dx_adopt::dependency_sets;
    use dx_adopt::dependency_sets::Ecosystem;
    use dx_adopt::lock_hubs;
    use dx_audit::advisory_fetch;
    use dx_plan::args;
    use std::fs;
    use std::path::Path;

    const PYPROJECT: &str = r#"
[project]
name = "project"
version = "0.1.0"
requires-python = ">=3.9"
dependencies = ["anyio>=4"]
"#;
    const UV_LOCK: &str = r#"
version = 1
requires-python = ">=3.9"

[[package]]
name = "anyio"
version = "4.0.0"
source = { registry = "https://pypi.org/simple" }
"#;
    const NO_ADVISORIES: &str = "[]";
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
    const REACT_LOCK: &str = "lockfileVersion: '9.0'\n\npackages:\n\n  'react@18.2.0':\n    resolution: {integrity: sha512-abc}\n";
    const REACT_ADVISORY: &str = r#"[{
        "id": "GHSA-react-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "npm", "name": "react"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "18.0.0"}, {"fixed": "18.3.0"}]}]
        }]
    }]"#;
    const GEMFILE_LOCK: &str = "GEM\n  remote: https://rubygems.org/\n  specs:\n    rack (2.2.0)\n\nPLATFORMS\n  ruby\n\nDEPENDENCIES\n  rack\n";
    const RACK_ADVISORY: &str = r#"[{
        "id": "GHSA-rack-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "RubyGems", "name": "rack"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "2.0.0"}, {"fixed": "2.2.8"}]}]
        }]
    }]"#;
    const COMPOSER_MODULE: &str = "composer = use_extension(\"@rules_dx//php:extensions.bzl\", \"composer\")\ncomposer.lock(name = \"vendor\", lock = \"//apps/php:vendor.lock.json\")\n";
    const COMPOSER_LOCK: &str = r#"{"packages": [{"name": "psr/http-message", "version": "v2.0", "dist": {"reference": "402d35bc"}}], "packages-dev": []}"#;
    const COMPOSER_ADVISORY: &str = r#"[{
        "id": "GHSA-psr-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "Packagist", "name": "psr/http-message"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "1.0.0"}, {"fixed": "2.1.0"}]}]
        }]
    }]"#;
    const OPAM_ADVISORY: &str = r#"[{
        "id": "OSV-OPAM-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "opam", "name": "astring"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"fixed": "0.8.6"}]}]
        }]
    }]"#;
    const SMALLVEC_LOCK: &str = "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\ndependencies = [\"smallvec\"]\n\n[[package]]\nname = \"smallvec\"\nversion = \"1.6.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"fe0f37c9e8f3c5a4a66ad655a93c74daac4ad00c441533bf5c6e7990bb42604e\"\n";
    const SMALLVEC_ADVISORY: &str = r#"[{
        "id": "RUSTSEC-2021-0003",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "crates.io", "name": "smallvec"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "1.6.0"}, {"fixed": "1.6.1"}]}]
        }]
    }]"#;
    const PUB_ADVISORY: &str = r#"[{
        "id": "GHSA-pub-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "Pub", "name": "http"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "0.13.3"}]}]
        }]
    }]"#;
    const SWIFT_MODULE: &str = "swiftpm = use_extension(\"@rules_dx//swift:extensions.bzl\", \"swiftpm\")\nswiftpm.lock(name = \"swiftpm\", lock = \"//apps/swift:deps.lock.json\")\n";
    const SWIFT_ADVISORY: &str = r#"[{
        "id": "GHSA-swift-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "SwiftURL", "name": "github.com/apple/swift-argument-parser"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "1.8.3"}]}]
        }]
    }]"#;
    const HEX_ADVISORY: &str = r#"[{
        "id": "GHSA-hex-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "Hex", "name": "plug"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "1.15.1"}]}]
        }]
    }]"#;
    const MAVEN_ADVISORY: &str = r#"[{
        "id": "GHSA-maven-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "Maven", "name": "com.example:lib"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "1.0"}, {"fixed": "1.2"}]}]
        }]
    }]"#;
    const NUGET_ADVISORY: &str = r#"[{
        "id": "GHSA-nuget-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "NuGet", "name": "Example.Lib"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "1.0"}, {"fixed": "1.2"}]}]
        }]
    }]"#;
    const GO_ADVISORY: &str = r#"[{
        "id": "GHSA-go-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "Go", "name": "github.com/example/lib"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "1.2.0"}]}]
        }]
    }]"#;
    const CPANSA: &str = "{\"Mojolicious\":{\"distribution\":\"Mojolicious\",\"advisories\":[{\"id\":\"CPANSA-Mojolicious-2018-03\",\"affected_versions\":[\">=7.0,<7.58\"],\"fixed_versions\":[\">=7.58\"],\"severity\":\"high\"}]}}";
    const HACKAGE_ADVISORY: &str = r#"[{
        "id": "HSEC-2026-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "Hackage", "name": "safe"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"fixed": "0.3.22"}]}]
        }]
    }]"#;
    const DEBIAN_REPORT: &str = r#"{"SchemaVersion":2,"ArtifactType":"container_image","Results":[
        {"Target":"layout (debian 11.6)","Class":"os-pkgs","Type":"debian","Vulnerabilities":[
        {"VulnerabilityID":"CVE-2022-3602","PkgName":"libssl1.1","InstalledVersion":"1.1.1n-0+deb11u3","FixedVersion":"1.1.1n-0+deb11u4","Severity":"HIGH"},
        {"VulnerabilityID":"CVE-2023-0286","PkgName":"libssl1.1","InstalledVersion":"1.1.1n-0+deb11u3","FixedVersion":"1.1.1n-0+deb11u4","Severity":"HIGH"}]}]}"#;
    const MEDIUM_REPORT: &str = r#"{"Results":[{"Vulnerabilities":[
        {"VulnerabilityID":"CVE-2024-0003","PkgName":"zlib1g","InstalledVersion":"1.2.11","Severity":"MEDIUM"}]}]}"#;

    fn manifest_of(ecosystem: Ecosystem) -> &'static str {
        ecosystem.manifest_name()
    }

    fn named(ecosystem: Ecosystem, part: &str) -> &'static str {
        ecosystem
            .registry_names()
            .into_iter()
            .find(|name| name.contains(part))
            .expect("registry name")
    }

    fn uv_module() -> String {
        let v0 = manifest_of(Ecosystem::Uv);
        let v1 = Ecosystem::Uv.lockfile();
        format!(
            "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi\", pyproject = \"//apps/frontend:{v0}\", lock = \"//apps/frontend:{v1}\")\nuv.project(hub_name = \"pypi\", pyproject = \"//services/worker:{v0}\", lock = \"//services/worker:{v1}\")\n"
        )
    }

    fn consumer_harness(name: &str, module: &str, with_locks: bool) -> Harness {
        use core::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let harness = Harness::new(&format!("audit-consumer-{name}-{id}"));
        harness.write_source("MODULE.bazel", module);
        harness.write_source("dx.toml", "schema_version = 1\n");
        seed_yanked(&harness, "pypi", &["anyio", "django", "sqlparse"]);
        harness.write_source(
            &format!("apps/frontend/{}", manifest_of(Ecosystem::Uv)),
            PYPROJECT,
        );
        harness.write_source(
            &format!("services/worker/{}", manifest_of(Ecosystem::Uv)),
            PYPROJECT,
        );
        if with_locks {
            harness.write_source(
                &format!("apps/frontend/{}", Ecosystem::Uv.lockfile()),
                UV_LOCK,
            );
            harness.write_source(
                &format!("services/worker/{}", Ecosystem::Uv.lockfile()),
                UV_LOCK,
            );
        }
        harness
    }

    fn run_with(argv: &[&str], runner: &AuditRunner, harness: &Harness) -> (i32, String, String) {
        let words: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
        let invocation = args::parse(&words).expect("parse");
        harness.execute_with(&invocation, runner)
    }

    fn clean_runner() -> AuditRunner {
        AuditRunner::clean()
    }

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
        let again =
            fs::read_to_string(harness.workspace.join("security.toml")).expect("security.toml");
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
        let (code_16, _, err_15) =
            run_with(&["security", "docs/cli/README.md"], &runner_4, &harness);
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
        fs::write(&outside, UV_LOCK).unwrap();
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
        harness.write_source(&format!("locks/{}", Ecosystem::Uv.lockfile()), UV_LOCK);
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
            let update = dependency_sets::resolve(&registry, &[selector.to_owned()])
                .expect("update resolves");
            let audit = dx_exec_audit::resolve_configured_audit_sets(
                &registry,
                &[selector.to_owned()],
                &[],
            )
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
            dx_exec_audit::resolve_configured_audit_sets(
                &registry,
                &[selector.to_owned()],
                &excludes,
            )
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

    fn npm_module() -> String {
        let v0 = Ecosystem::Npm.lockfile();
        format!(
            "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"frontend\", pnpm_lock = \"//apps/web:{v0}\")\n"
        )
    }

    fn npm_harness(name: &str) -> Harness {
        let harness = consumer_harness(name, &npm_module(), false);
        harness.write_source(&format!("apps/web/{}", manifest_of(Ecosystem::Npm)), "{}\n");
        harness.write_source(
            &format!("apps/web/{}", Ecosystem::Npm.lockfile()),
            REACT_LOCK,
        );
        harness
    }

    #[test]
    fn consumer_npm_set_reads_its_lock_and_the_npm_snapshot() {
        let harness = npm_harness("npm-vuln");
        write_advisory(&harness, "npm", REACT_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) = run_with(
            &["security", "--output=json", "frontend"],
            &runner,
            &harness,
        );
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("vuln/GHSA-react-0001"), "{out}");
        assert!(
            out.contains(&format!("apps/web/{}", Ecosystem::Npm.lockfile())),
            "{out}"
        );
        assert!(!out.contains("pypi"), "{out}");
        harness.write_source(
            "security.toml",
            "schema_version = 1\n[[exception]]\nadvisory = \"GHSA-react-0001\"\n\
             package = \"react\"\nset = \"frontend\"\nversions = \">=18.0.0\"\n\
             reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
        );
        let (code_13, out_14, err_12) = run_with(
            &["security", "--output=json", "frontend"],
            &runner,
            &harness,
        );
        assert_eq!(code_13, 0i32, "{out_14}{err_12}");
        assert!(!out_14.contains("vuln/GHSA"), "{out_14}");
    }

    #[test]
    fn consumer_npm_missing_snapshot_fails_and_is_never_clean() {
        let harness = npm_harness("npm-missing");
        write_advisory(&harness, "pypi", NO_ADVISORIES);
        let runner = clean_runner();
        let (code, out, err) = run_with(
            &["security", "--output=json", "--offline", "frontend"],
            &runner,
            &harness,
        );
        assert_ne!(code, 0i32, "{out}{err}");
        assert!(out.contains("failed to assess frontend"), "{out}{err}");
        assert!(out.contains("npm advisories"), "{out}{err}");
        assert!(!out.contains("no advisory coverage"), "{out}");
        assert!(!out.contains("audit_security_clean"), "{out}");
    }

    #[test]
    fn consumer_npm_license_reports_unknown_until_inventoried() {
        let harness = npm_harness("npm-license");
        let runner = clean_runner();
        let (code, out, err) =
            run_with(&["license", "--output=json", "frontend"], &runner, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("react"), "{code} {out}{err}");
        assert!(out.contains("UNKNOWN"), "{out}");
        harness.write_source(
            "license.toml",
            "schema_version = 1\n[policy.distributed]\nallow = [\"MIT\", \"Apache-2.0\"]\nreview = []\ndeny = []\n\n\
             [[inventory]]\npackage = \"react\"\nset = \"npm\"\nlicense = \"MIT\"\n\
             versions = \"18.2.0\"\ntext_present = true\n",
        );
        let (code_12, out_13, err_11) =
            run_with(&["license", "--output=json", "frontend"], &runner, &harness);
        assert_eq!(code_12, 0i32, "{out_13}{err_11}");
        assert!(!out_13.contains("UNKNOWN"), "{out_13}");
    }

    fn pinned_module() -> String {
        let lock = lock_hubs::lock_of("ruby").expect("ruby lock");
        format!(
            "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"gems\", lock = \"//apps/rb:{lock}\")\n"
        )
    }

    fn pinned_harness(name: &str) -> Harness {
        let harness = consumer_harness(name, &pinned_module(), false);
        harness.write_source(
            &format!("apps/rb/{}", manifest_of(Ecosystem::Ruby)),
            "source \"https://rubygems.org\"\ngem \"rack\"\n",
        );
        harness.write_source(
            &format!(
                "apps/rb/{}",
                dependency_sets::gemfile_lock().expect("state")
            ),
            GEMFILE_LOCK,
        );
        harness.write_source(
            &format!("apps/rb/{}", lock_hubs::lock_of("ruby").expect("ruby lock")),
            "{\"ecosystem\": \"ruby\", \"packages\": []}\n",
        );
        harness
    }

    #[test]
    fn consumer_ruby_set_reads_its_gemfile_lock_and_the_rubygems_snapshot() {
        let harness = pinned_harness("ruby-vuln");
        write_advisory(&harness, "rubygems", RACK_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) = run_with(&["security", "--output=json", "gems"], &runner, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("vuln/GHSA-rack-0001"), "{out}");
        assert!(
            out.contains(&format!(
                "apps/rb/{}",
                dependency_sets::gemfile_lock().expect("state")
            )),
            "{out}"
        );
        assert!(!out.contains("pypi"), "{out}");
        harness.write_source(
            "security.toml",
            "schema_version = 1\n[[exception]]\nadvisory = \"GHSA-rack-0001\"\n\
             package = \"rack\"\nset = \"gems\"\nversions = \">= 2.0.0\"\n\
             reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
        );
        let (code_11, out_12, err_10) =
            run_with(&["security", "--output=json", "gems"], &runner, &harness);
        assert_eq!(code_11, 0i32, "{out_12}{err_10}");
        assert!(!out_12.contains("vuln/GHSA"), "{out_12}");
    }

    #[test]
    fn consumer_composer_set_reads_its_composer_lock_and_the_packagist_snapshot() {
        let harness = consumer_harness("composer-vuln", COMPOSER_MODULE, false);
        harness.write_source(
            &format!(
                "apps/php/{}",
                dependency_sets::composer_lock().expect("hub")
            ),
            COMPOSER_LOCK,
        );
        harness.write_source("apps/php/vendor.lock.json", "{}");
        write_advisory(&harness, "packagist", COMPOSER_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) =
            run_with(&["security", "--output=json", "vendor"], &runner, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("vuln/GHSA-psr-0001"), "{out}");
        assert!(
            out.contains(&format!(
                "apps/php/{}",
                dependency_sets::composer_lock().expect("hub")
            )),
            "{out}"
        );
    }

    fn opam_module() -> String {
        format!(
            "opam = use_extension(\"//ocaml:extensions.bzl\", \"opam\")\nopam.lock(name = \"ocaml_app\", lock = \"//apps/ml:{}\")\n",
            named(Ecosystem::Opam, ".json")
        )
    }

    #[test]
    fn consumer_opam_set_reads_its_opam_locked_and_the_opam_snapshot() {
        let harness = consumer_harness("opam-vuln", &opam_module(), false);
        harness.write_source("apps/ml/ocaml_app.opam", "opam-version: \"2.0\"\n");
        harness.write_source(
            &format!("apps/ml/{}", named(Ecosystem::Opam, ".json")),
            r#"{"ecosystem": "opam", "inputs": {"ocaml_app.opam": "00", "ocaml_app.opam.locked": "11"}, "packages": []}"#,
        );
        harness.write_source(
            "apps/ml/ocaml_app.opam.locked",
            "opam-version: \"2.0\"\ndepends: [\n  \"astring\" {= \"0.8.5\"}\n]\n",
        );
        write_advisory(&harness, "opam", OPAM_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) = run_with(
            &["security", "--output=json", "ocaml_app"],
            &runner,
            &harness,
        );
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("vuln/OSV-OPAM-0001"), "{out}");
        assert!(out.contains("apps/ml/ocaml_app.opam.locked"), "{out}");
    }

    #[test]
    fn consumer_ruby_missing_snapshot_fails_and_is_never_clean() {
        for extra in [None, Some("--offline")] {
            let harness = pinned_harness("ruby-missing");
            write_advisory(&harness, "pypi", NO_ADVISORIES);
            let runner = clean_runner();
            let mut argv = vec!["security", "--output=json"];
            argv.extend(extra);
            argv.push("gems");
            let (code, out, err) = run_with(&argv, &runner, &harness);
            assert_ne!(code, 0i32, "{extra:?} {out}{err}");
            assert!(out.contains("failed to assess gems"), "{out}{err}");
            assert!(out.contains("rubygems advisories"), "{out}{err}");
            assert!(!out.contains("no advisory coverage"), "{out}");
            assert!(!out.contains("audit_security_clean"), "{out}");
            if extra.is_some() {
                assert!(out.contains("offline_required"), "{out}{err}");
            }
        }
    }

    #[test]
    fn consumer_pinned_license_uses_the_ecosystem_inventory_keys() {
        let harness = pinned_harness("pinned-license");
        let runner = clean_runner();
        let (_, out, err) = run_with(&["license", "--output=json"], &runner, &harness);
        assert!(out.contains("rack"), "{out}{err}");
        assert!(out.contains("UNKNOWN"), "{out}");
        assert!(!out.contains("failed to assess"), "{out}");
        harness.write_source(
            "license.toml",
            "schema_version = 1\n[policy.distributed]\nallow = [\"MIT\", \"Apache-2.0\"]\nreview = []\ndeny = []\n\n\
             [[inventory]]\npackage = \"rack\"\nset = \"ruby\"\nlicense = \"MIT\"\n\
             versions = \"2.2.0\"\ntext_present = true\n",
        );
        let (code, out_11, err_9) = run_with(&["license", "--output=json"], &runner, &harness);
        assert_eq!(code, 0i32, "{out_11}{err_9}");
        assert!(!out_11.contains("UNKNOWN"), "{out_11}");
    }

    fn cargo_module() -> String {
        let v0 = Ecosystem::Cargo.lockfile();
        let v1 = manifest_of(Ecosystem::Cargo);
        format!(
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//apps/rs:{v0}\", cargo_toml = \"//apps/rs:{v1}\")\nuse_repo(crate, \"crates\")\n"
        )
    }

    fn cargo_harness(name: &str) -> Harness {
        let harness = consumer_harness(name, &cargo_module(), false);
        harness.write_source(
            &format!("apps/rs/{}", manifest_of(Ecosystem::Cargo)),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        );
        harness.write_source(
            &format!("apps/rs/{}", Ecosystem::Cargo.lockfile()),
            SMALLVEC_LOCK,
        );
        seed_yanked(&harness, "cargo", &["smallvec"]);
        harness
    }

    #[test]
    fn consumer_cargo_set_reads_only_its_cargo_lock_and_the_cargo_snapshot() {
        let harness = cargo_harness("cargo-vuln");
        harness.write_source(Ecosystem::Cargo.lockfile(), "not a lock\n");
        write_advisory(&harness, "cargo", SMALLVEC_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) =
            run_with(&["security", "--output=json", "crates"], &runner, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("vuln/RUSTSEC-2021-0003"), "{out}");
        assert!(
            out.contains(&format!("apps/rs/{}", Ecosystem::Cargo.lockfile())),
            "{out}"
        );
        assert!(!out.contains("pypi"), "{out}");
        harness.write_source(
            "security.toml",
            "schema_version = 1\n[[exception]]\nadvisory = \"RUSTSEC-2021-0003\"\n\
             package = \"smallvec\"\nset = \"crates\"\nversions = \">=1.6.0\"\n\
             reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
        );
        let (code_10, out_10, err_8) =
            run_with(&["security", "--output=json", "crates"], &runner, &harness);
        assert_eq!(code_10, 0i32, "{out_10}{err_8}");
        assert!(!out_10.contains("vuln/RUSTSEC"), "{out_10}");
    }

    #[test]
    fn consumer_cargo_missing_snapshot_fails_and_is_never_clean() {
        for extra in [None, Some("--offline")] {
            let harness = cargo_harness("cargo-missing");
            write_advisory(&harness, "pypi", NO_ADVISORIES);
            let runner = clean_runner();
            let mut argv = vec!["security", "--output=json"];
            argv.extend(extra);
            argv.push("crates");
            let (code, out, err) = run_with(&argv, &runner, &harness);
            assert_ne!(code, 0i32, "{extra:?} {out}{err}");
            assert!(out.contains("failed to assess crates"), "{out}{err}");
            assert!(out.contains("cargo advisories"), "{out}{err}");
            assert!(!out.contains("no advisory coverage"), "{out}");
            assert!(!out.contains("audit_security_clean"), "{out}");
            if extra.is_some() {
                assert!(out.contains("offline_required"), "{out}{err}");
            }
        }
    }

    #[test]
    fn consumer_cargo_license_comes_from_the_inventory() {
        let harness = cargo_harness("cargo-license");
        let runner = clean_runner();
        let (_, unknown, _) = run_with(&["license", "--output=json", "crates"], &runner, &harness);
        assert!(unknown.contains("UNKNOWN"), "{unknown}");
        harness.write_source(
            "license.toml",
            "schema_version = 1\n[[inventory]]\npackage = \"smallvec\"\nset = \"cargo\"\nlicense = \"MIT OR Apache-2.0\"\nversions = \"1.6.0\"\n",
        );
        let (_, out, err) = run_with(&["license", "--output=json", "crates"], &runner, &harness);
        assert!(out.contains("smallvec"), "{out}{err}");
        assert!(out.contains("MIT OR Apache-2.0"), "{out}{err}");
        assert!(!out.contains("UNKNOWN"), "{out}");
        assert!(!out.contains("failed to assess"), "{out}");
    }

    #[test]
    fn consumer_cargo_license_comes_from_the_cached_crate_manifest() {
        let harness = cargo_harness("cargo-cached-license");
        let checksum = "fe0f37c9e8f3c5a4a66ad655a93c74daac4ad00c441533bf5c6e7990bb42604e";
        let mut tar = dx_archive::TarWriter::new();
        tar.add_file(
            "smallvec-1.6.0/Cargo.toml",
            b"[package]\nname = \"smallvec\"\nversion = \"1.6.0\"\nlicense = \"MIT OR Apache-2.0\"\n",
            0o644,
        )
        .expect("manifest");
        let cache = harness.workspace.join("repo_cache");
        let entry = cache.join("content_addressable/sha256").join(checksum);
        fs::create_dir_all(&entry).expect("cache entry");
        fs::write(entry.join("file"), tar.finish().expect("archive")).expect("crate");
        harness.write_source(
            ".bazelrc",
            &format!("common --repository_cache={}\n", cache.display()),
        );
        let runner = clean_runner();
        let (_, out, err) = run_with(&["license", "--output=json", "crates"], &runner, &harness);
        assert!(out.contains("MIT OR Apache-2.0"), "{out}{err}");
        assert!(!out.contains("UNKNOWN"), "{out}");
    }

    #[test]
    fn consumer_cargo_license_is_built_through_bazel_without_a_cached_crate() {
        let harness = cargo_harness("cargo-built-license");
        let env = write_bep_artifact(
            &harness,
            "cargo_toml_env_vars.env",
            b"CARGO_PKG_NAME=smallvec\nCARGO_PKG_VERSION=1.6.0\nCARGO_PKG_LICENSE=MIT OR Apache-2.0\n",
        );
        let events = [
            serde_json::json!({"id": {"namedSet": {"id": "env"}}, "namedSetOfFiles": {"files": [{"name": "cargo_toml_env_vars.env", "uri": env}]}}),
            serde_json::json!({
                "id": {"targetCompleted": {"label": "@crates//smallvec-1.6.0:smallvec-1.6.0"}},
                "completed": {"success": true, "outputGroup": [
                    {"name": "dx_crate_licenses", "fileSets": [{"id": "env"}]},
                ]},
            }),
        ]
        .map(|event| event.to_string());
        let runner = AuditRunner {
            bep: Some(
                encode_bep(&[events.join("\n"), LAST_EVENT.to_owned()].join("\n"))
                    .expect("build events"),
            ),
            ..clean_runner()
        };
        let (_, out, err) = run_with(&["license", "--output=json", "crates"], &runner, &harness);
        assert!(out.contains("MIT OR Apache-2.0"), "{out}{err}");
        assert!(!out.contains("UNKNOWN"), "{out}");
        assert!(!out.contains("failed to read crate licenses"), "{out}");
        let builds = runner.calls.borrow();
        let build = builds
            .iter()
            .find(|argv| argv.iter().any(|arg| arg.starts_with("--aspects=")))
            .expect("crate license build");
        assert!(
            build.contains(&"@crates//smallvec-1.6.0".to_owned()),
            "{build:?}"
        );
    }

    fn pub_module() -> String {
        let v0 = Ecosystem::Pub.lockfile();
        format!(
            "pub = use_extension(\"@rules_dart//dart/pub:extensions.bzl\", \"pub\")\npub.from_lock(name = \"dart_deps\", lock = \"//apps/dart:{v0}\")\n"
        )
    }

    fn pub_harness(name: &str, version: &str) -> Harness {
        let harness = consumer_harness(name, &pub_module(), false);
        harness.write_source(
            &format!("apps/dart/{}", manifest_of(Ecosystem::Pub)),
            "name: app\ndependencies:\n  http: ^0.13.0\n",
        );
        harness.write_source(
            &format!("apps/dart/{}", Ecosystem::Pub.lockfile()),
            &format!(
                "packages:\n  http:\n    dependency: \"direct main\"\n    description:\n      name: http\n      url: \"https://pub.dev\"\n    source: hosted\n    version: \"{version}\"\n"
            ),
        );
        harness
    }

    #[test]
    fn consumer_pub_set_reports_a_vulnerable_lock_and_passes_the_fixed_one() {
        let harness = pub_harness("pub-vuln", "0.13.2");
        write_advisory(&harness, "pub", PUB_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) = run_with(
            &["security", "--output=json", "dart_deps"],
            &runner,
            &harness,
        );
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("vuln/GHSA-pub-0001"), "{out}");
        assert!(
            out.contains(&format!("apps/dart/{}", Ecosystem::Pub.lockfile())),
            "{out}"
        );
        let fixed = pub_harness("pub-fixed", "0.13.3");
        write_advisory(&fixed, "pub", PUB_ADVISORY);
        let (code_9, out_9, err_7) =
            run_with(&["security", "--output=json", "dart_deps"], &runner, &fixed);
        assert_eq!(code_9, 0i32, "{out_9}{err_7}");
        assert!(!out_9.contains("vuln/GHSA"), "{out_9}");
    }

    fn swift_harness(name: &str, version: &str) -> Harness {
        let harness = consumer_harness(name, SWIFT_MODULE, false);
        harness.write_source(
            &format!("apps/swift/{}", manifest_of(Ecosystem::SwiftPm)),
            "// swift-tools-version: 6.0\nimport PackageDescription\nlet package = Package(name: \"app\", dependencies: [.package(url: \"https://github.com/apple/swift-argument-parser\", exact: \"1.8.2\")], targets: [])\n",
        );
        harness.write_source("apps/swift/deps.lock.json", "{}");
        harness.write_source(
            &format!("apps/swift/{}", Ecosystem::SwiftPm.lockfile()),
            &format!(
                "{{\"pins\":[{{\"identity\":\"swift-argument-parser\",\"kind\":\"remoteSourceControl\",\"location\":\"https://github.com/apple/swift-argument-parser\",\"state\":{{\"revision\":\"abc\",\"version\":\"{version}\"}}}}],\"version\":3}}"
            ),
        );
        harness
    }

    fn hex_module() -> String {
        let v0 = Ecosystem::Hex.lockfile();
        format!(
            "hex = use_extension(\"//elixir:extensions.bzl\", \"hex\")\nhex.lock(name = \"deps\", lock = \"//third_party/elixir:{v0}\")\n"
        )
    }

    fn hex_harness(name: &str, version: &str) -> Harness {
        let harness = consumer_harness(name, &hex_module(), false);
        harness.write_source(
            &format!("third_party/elixir/{}", manifest_of(Ecosystem::Hex)),
            "defmodule App do\nend\n",
        );
        harness.write_source(
            &format!("third_party/elixir/{}", Ecosystem::Hex.lockfile()),
            &format!(
                "{{\"ecosystem\":\"hex\",\"packages\":[{{\"name\":\"plug\",\"version\":\"{version}\"}}]}}"
            ),
        );
        harness
    }

    #[test]
    fn consumer_swiftpm_set_reports_a_vulnerable_pin_and_passes_the_fixed_one() {
        let harness = swift_harness("swift-vuln", "1.8.2");
        write_advisory(&harness, "swifturl", SWIFT_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) =
            run_with(&["security", "--output=json", "swiftpm"], &runner, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("vuln/GHSA-swift-0001"), "{out}");
        assert!(
            out.contains(&format!("apps/swift/{}", Ecosystem::SwiftPm.lockfile())),
            "{out}"
        );
        let fixed = swift_harness("swift-fixed", "1.8.3");
        write_advisory(&fixed, "swifturl", SWIFT_ADVISORY);
        let (code_8, out_8, err_6) =
            run_with(&["security", "--output=json", "swiftpm"], &runner, &fixed);
        assert_eq!(code_8, 0i32, "{out_8}{err_6}");
        assert!(!out_8.contains("vuln/GHSA"), "{out_8}");
    }

    #[test]
    fn consumer_hex_set_reports_a_vulnerable_lock_and_passes_the_fixed_one() {
        let harness = hex_harness("hex-vuln", "1.15.0");
        write_advisory(&harness, "hex", HEX_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) = run_with(&["security", "--output=json", "deps"], &runner, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("vuln/GHSA-hex-0001"), "{out}");
        assert!(
            out.contains(&format!("third_party/elixir/{}", Ecosystem::Hex.lockfile())),
            "{out}"
        );
        let fixed = hex_harness("hex-fixed", "1.15.1");
        write_advisory(&fixed, "hex", HEX_ADVISORY);
        let (code_7, out_7, err_5) =
            run_with(&["security", "--output=json", "deps"], &runner, &fixed);
        assert_eq!(code_7, 0i32, "{out_7}{err_5}");
        assert!(!out_7.contains("GHSA-hex"), "{out_7}");
    }

    fn maven_module() -> String {
        let v0 = Ecosystem::Maven.lockfile();
        format!(
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(lock_file = \"//third_party:{v0}\")\nuse_repo(maven, \"maven\")\n"
        )
    }

    fn maven_harness(name: &str) -> Harness {
        let harness = consumer_harness(name, &maven_module(), false);
        harness.write_source(
            &format!("third_party/{}", Ecosystem::Maven.lockfile()),
            "{\"__INPUT_ARTIFACTS_HASH\":1,\"__RESOLVED_ARTIFACTS_HASH\":2,\"artifacts\":{\"com.example:lib\":{\"shasums\":{\"jar\":\"x\"},\"version\":\"1.1\"}}}\n",
        );
        harness
    }

    #[test]
    fn consumer_maven_set_reads_its_declared_lock_and_the_maven_snapshot() {
        let harness = maven_harness("maven-vuln");
        write_advisory(&harness, "maven", MAVEN_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) = run_with(&["security", "--output=json", "maven"], &runner, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("GHSA-maven-0001"), "{out}");
        assert!(
            out.contains(&format!("third_party/{}", Ecosystem::Maven.lockfile())),
            "{out}"
        );
        harness.write_source(
            "security.toml",
            "schema_version = 1\n[[exception]]\nadvisory = \"GHSA-maven-0001\"\n\
             package = \"com.example:lib\"\nset = \"maven\"\nversions = \"1.1\"\n\
             reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
        );
        let (code_6, out_6, err_4) =
            run_with(&["security", "--output=json", "maven"], &runner, &harness);
        assert_eq!(code_6, 0i32, "{out_6}{err_4}");
        assert!(!out_6.contains("vuln/GHSA"), "{out_6}");
    }

    #[test]
    fn consumer_maven_missing_snapshot_fails_and_is_never_clean() {
        for extra in [None, Some("--offline")] {
            let harness = maven_harness("maven-missing");
            write_advisory(&harness, "pypi", NO_ADVISORIES);
            let runner = clean_runner();
            let mut argv = vec!["security", "--output=json"];
            argv.extend(extra);
            argv.push("maven");
            let (code, out, err) = run_with(&argv, &runner, &harness);
            assert_ne!(code, 0i32, "{extra:?} {out}{err}");
            assert!(out.contains("failed to assess maven"), "{out}{err}");
            assert!(out.contains("maven advisories"), "{out}{err}");
            assert!(!out.contains("audit_security_clean"), "{out}");
            if extra.is_some() {
                assert!(out.contains("offline_required"), "{out}{err}");
            }
        }
    }

    fn nuget_module() -> String {
        format!(
            "nuget = use_extension(\"//csharp:extensions.bzl\", \"nuget\")\nnuget.lock(name = \"nuget\", lock = \"//dn:{}\")\n",
            Ecosystem::Nuget.lockfiles()[0]
        )
    }

    fn nuget_harness(name: &str) -> Harness {
        let harness = consumer_harness(name, &nuget_module(), false);
        harness.write_source(&format!("dn/{}", Ecosystem::Nuget.lockfiles()[0]), "{}\n");
        harness.write_source(
            &format!("dn/{}", manifest_of(Ecosystem::Nuget)),
            "source https://api.nuget.org/v3/index.json\nnuget Example.Lib\n",
        );
        harness.write_source(
            &format!("dn/{}", lock_hubs::state_of("nuget").expect("hub")),
            "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    Example.Lib (1.1)\n",
        );
        harness
    }

    #[test]
    fn consumer_nuget_set_reads_its_paket_lock_and_the_nuget_snapshot() {
        let harness = nuget_harness("nuget-vuln");
        write_advisory(&harness, "nuget", NUGET_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) = run_with(&["security", "--output=json", "nuget"], &runner, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("GHSA-nuget-0001"), "{out}");
        assert!(
            out.contains(&format!(
                "dn/{}",
                lock_hubs::state_of("nuget").expect("hub")
            )),
            "{out}"
        );
    }

    #[test]
    fn consumer_nuget_missing_snapshot_fails_and_is_never_clean() {
        let harness = nuget_harness("nuget-missing");
        write_advisory(&harness, "pypi", NO_ADVISORIES);
        let runner = clean_runner();
        let (code, out, err) = run_with(&["security", "--output=json", "nuget"], &runner, &harness);
        assert_ne!(code, 0i32, "{out}{err}");
        assert!(out.contains("failed to assess nuget"), "{out}{err}");
        assert!(out.contains("nuget advisories"), "{out}{err}");
        assert!(!out.contains("audit_security_clean"), "{out}");
    }

    fn go_module() -> String {
        let v0 = manifest_of(Ecosystem::Go);
        format!(
            "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//g:{v0}\")\n"
        )
    }

    fn go_harness(name: &str) -> Harness {
        let harness = consumer_harness(name, &go_module(), false);
        harness.write_source(
            &format!("g/{}", manifest_of(Ecosystem::Go)),
            "module example.com/m\n\ngo 1.22\n\nrequire github.com/example/lib v1.1.0\n",
        );
        harness.write_source(
            &format!("g/{}", Ecosystem::Go.lockfile()),
            "github.com/example/lib v1.1.0 h1:abc=\n",
        );
        harness
    }

    #[test]
    fn consumer_go_set_reads_its_go_mod_and_the_go_snapshot() {
        let harness = go_harness("go-vuln");
        write_advisory(&harness, "go", GO_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) = run_with(&["security", "--output=json", "go"], &runner, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("GHSA-go-0001"), "{out}");
        assert!(
            out.contains(&format!("g/{}", manifest_of(Ecosystem::Go))),
            "{out}"
        );
        harness.write_source(
            "security.toml",
            "schema_version = 1\n[[exception]]\nadvisory = \"GHSA-go-0001\"\n\
             package = \"github.com/example/lib\"\nset = \"go\"\nversions = \"1.1.0\"\n\
             reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
        );
        let (code_5, out_5, err_3) =
            run_with(&["security", "--output=json", "go"], &runner, &harness);
        assert_eq!(code_5, 0i32, "{out_5}{err_3}");
        assert!(!out_5.contains("vuln/GHSA"), "{out_5}");
    }

    #[test]
    fn consumer_go_missing_snapshot_fails_and_is_never_clean() {
        for extra in [None, Some("--offline")] {
            let harness = go_harness("go-missing");
            write_advisory(&harness, "pypi", NO_ADVISORIES);
            let runner = clean_runner();
            let mut argv = vec!["security", "--output=json"];
            argv.extend(extra);
            argv.push("go");
            let (code, out, err) = run_with(&argv, &runner, &harness);
            assert_ne!(code, 0i32, "{extra:?} {out}{err}");
            assert!(out.contains("failed to assess go"), "{out}{err}");
            assert!(out.contains("go advisories"), "{out}{err}");
            assert!(!out.contains("audit_security_clean"), "{out}");
            if extra.is_some() {
                assert!(out.contains("offline_required"), "{out}{err}");
            }
        }
    }

    fn cpan_lock() -> String {
        dx_families::hub("cpan")
            .and_then(|hub| hub.lock.clone())
            .expect("cpan has a lock")
    }

    fn cpan_module() -> String {
        format!(
            "cpan = use_extension(\"@rules_dx//perl:extensions.bzl\", \"cpan\")\ncpan.lock(name = \"perl_app_cpan\", lock = \"//perl/third_party:{}\")\n",
            cpan_lock()
        )
    }

    fn cpan_harness(name: &str, release: &str) -> Harness {
        let harness = consumer_harness(name, &cpan_module(), false);
        harness.write_source(
            &format!("perl/third_party/{}", manifest_of(Ecosystem::Cpan)),
            "requires 'Mojolicious';\n",
        );
        harness.write_source(
            &format!("perl/third_party/{}", Ecosystem::Cpan.lockfile()),
            &format!(
                "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  {release}\n    pathname: S/SR/SRI/{release}.tar.gz\n    provides:\n      Mojolicious {}\n",
                release.trim_start_matches("Mojolicious-")
            ),
        );
        harness.write_source(
            &format!("perl/third_party/{}", cpan_lock()),
            &format!("{{\"packages\":[{{\"name\":\"Mojolicious\",\"archives\":[{{\"strip_prefix\":\"{release}\"}}]}}]}}\n"),
        );
        let records =
            advisory_fetch::cpan_records(&format!("{{\"dists\":{CPANSA}}}")).expect("cpan records");
        write_cached(
            &harness,
            "cpan",
            super::super::test_support::TEST_AUDIT_TODAY,
            core::str::from_utf8(&records).expect("utf8"),
        );
        harness
    }

    #[test]
    fn consumer_cpan_set_reads_its_snapshot_and_the_cpansa_advisories() {
        let harness = cpan_harness("cpan-vuln", "Mojolicious-7.57");
        let runner = clean_runner();
        let (code, out, err) = run_with(
            &["security", "--output=json", "perl_app_cpan"],
            &runner,
            &harness,
        );
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("vuln/CPANSA-Mojolicious-2018-03"), "{out}");
        assert!(
            out.contains(&format!("perl/third_party/{}", Ecosystem::Cpan.lockfile())),
            "{out}"
        );
        assert!(!out.contains("no advisory coverage"), "{out}");
    }

    #[test]
    fn consumer_cpan_set_with_the_patched_release_is_clean() {
        let harness = cpan_harness("cpan-clean", "Mojolicious-7.58");
        let runner = clean_runner();
        let (code, out, err) = run_with(
            &["security", "--output=json", "perl_app_cpan"],
            &runner,
            &harness,
        );
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(!out.contains("vuln/CPANSA"), "{out}");
    }

    fn cabal_module() -> String {
        let v0 = named(Ecosystem::Cabal, "lock.json");
        format!(
            "cabal = use_extension(\"//haskell:extensions.bzl\", \"cabal\")\ncabal.lock(name = \"hackage\", lock = \"//hs:{v0}\")\n"
        )
    }

    #[test]
    fn consumer_cabal_set_reads_its_freeze_and_the_hackage_snapshot() {
        let harness = consumer_harness("cabal-vuln", &cabal_module(), false);
        harness.write_source(
            &format!("hs/{}", manifest_of(Ecosystem::Cabal)),
            "packages: .\n",
        );
        harness.write_source(
            &format!("hs/{}", Ecosystem::Cabal.lockfile()),
            "constraints: any.base ==4.20.2.0,\n             any.safe ==0.3.21\nindex-state: hackage.haskell.org 2026-09-30T23:43:34Z\n",
        );
        harness.write_source(
            &format!("hs/{}", named(Ecosystem::Cabal, "lock.json")),
            "{\"packages\":[{\"name\":\"base\",\"version\":\"4.20.2.0\"},{\"name\":\"safe\",\"version\":\"0.3.21\"}]}\n",
        );
        write_advisory(&harness, "hackage", HACKAGE_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) =
            run_with(&["security", "--output=json", "hackage"], &runner, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("vuln/HSEC-2026-0001"), "{out}");
        assert!(
            out.contains(&format!("hs/{}", Ecosystem::Cabal.lockfile())),
            "{out}"
        );
    }

    fn audit_image(
        name: &str,
        report: &str,
        security: Option<&str>,
        extra: &[&str],
    ) -> (i32, String, AuditRunner, Harness) {
        let harness = consumer_harness(name, &uv_module(), true);
        write_advisory(&harness, "pypi", NO_ADVISORIES);
        if let Some(text) = security {
            harness.write_source("security.toml", text);
        }
        harness.query.script_images("//app:image_config\n");
        harness
            .query
            .script_images("bazel-out/k8-fastbuild/bin/app/image.tar\n");
        harness
            .query
            .script_info(&harness.temp.join("execroot").to_string_lossy());
        let runner = AuditRunner {
            trivy_report: Some(report.to_owned()),
            ..clean_runner()
        };
        let mut argv = vec!["security"];
        argv.extend_from_slice(extra);
        let (code, out, err) = run_with(&argv, &runner, &harness);
        (code, format!("{out}{err}"), runner, harness)
    }

    #[test]
    fn consumer_security_prints_one_row_per_image_and_fails_on_high() {
        let (code, out, runner, harness) = audit_image("image-row", DEBIAN_REPORT, None, &[]);
        assert_eq!(code, 1i32, "{out}");
        assert!(
            out.contains("image //app:image: 0 critical, 2 high, 0 medium, 0 low"),
            "{out}"
        );
        let calls = runner.calls.borrow();
        let build = calls
            .iter()
            .find(|argv| argv.iter().any(|arg| arg == "build"))
            .expect("build");
        assert!(
            build
                .iter()
                .any(|arg| arg == "--output_groups=dx_oci_image")
        );
        assert!(build.iter().any(|arg| arg == "//app:image_config"));
        let trivy = calls
            .iter()
            .find(|argv| {
                argv[0] == super::super::audit_live_tests::hermetic_trivy()
                    && argv.iter().any(|arg| arg == "--input")
            })
            .expect("trivy");
        let cache = harness.workspace.join(format!(
            ".dx/local/advisory/{}/trivy",
            super::super::test_support::TEST_AUDIT_TODAY
        ));
        assert!(
            trivy
                .windows(2)
                .any(|pair| matches!(pair, [flag, value] if flag == "--cache-dir" && Path::new(value) == cache)),
            "{trivy:?}"
        );
        assert!(
            calls
                .iter()
                .any(|argv| argv.iter().any(|arg| arg == "--download-db-only")),
            "{calls:?}"
        );
        let image = trivy.last().expect("image");
        assert!(
            image.ends_with("image.tar") && image.contains("execroot"),
            "{trivy:?}"
        );
        let expressions = harness.query.expressions.borrow();
        assert!(
            expressions
                .iter()
                .any(|expression| expression == "kind(\"_oci_config\", //...)"),
            "{expressions:?}"
        );
    }

    #[test]
    fn consumer_security_passes_bazel_options_to_the_image_build() {
        let (code, out, runner, _) = audit_image(
            "image-options",
            MEDIUM_REPORT,
            None,
            &["--fail-on=error", "--", "--config=ci", "--jobs=3"],
        );
        assert_eq!(code, 0i32, "{out}");
        let calls = runner.calls.borrow();
        let build = calls
            .iter()
            .find(|argv| argv.iter().any(|arg| arg == "build"))
            .expect("build");
        let position = |word: &str| build.iter().position(|arg| arg == word);
        let label = position("//app:image_config").expect("label");
        for option in ["--config=ci", "--jobs=3"] {
            assert!(
                position(option).is_some_and(|at| at < label),
                "{option}: {build:?}"
            );
        }
    }

    #[test]
    fn consumer_image_findings_below_fail_on_pass() {
        let (code, out, _, _) = audit_image("image-medium", MEDIUM_REPORT, None, &[]);
        assert_eq!(code, 1i32, "{out}");
        let (code_4, out_4, _, _) =
            audit_image("image-fail-on", MEDIUM_REPORT, None, &["--fail-on=error"]);
        assert_eq!(code_4, 0i32, "{out_4}");
        assert!(
            out_4.contains("image //app:image: 0 critical, 0 high, 1 medium, 0 low"),
            "{out_4}"
        );
    }

    #[test]
    fn consumer_a_label_pattern_exception_covers_image_findings() {
        let entry = |advisory: &str| {
            format!(
                "[[exception]]\nadvisory = \"{advisory}\"\npackage = \"libssl1.1\"\nset = \"//app/...\"\nversions = \"*\"\nreason = \"base image\"\nexpires = \"2999-01-01\"\n"
            )
        };
        let security = format!(
            "schema_version = 1\n{}{}",
            entry("CVE-2022-3602"),
            entry("CVE-2023-0286")
        );
        let (code, out, _, _) = audit_image("image-excepted", DEBIAN_REPORT, Some(&security), &[]);
        assert_eq!(code, 0i32, "{out}");
        assert!(
            out.contains("image //app:image: 0 critical, 0 high, 0 medium, 0 low"),
            "{out}"
        );
    }

    #[test]
    fn consumer_accept_writes_an_exception_for_an_image_finding() {
        let accept = [
            "--accept",
            "CVE-2022-3602:libssl1.1",
            "--reason",
            "reviewed",
            "--expires",
            "2999-01-01",
        ];
        let (code, out, runner, harness) =
            audit_image("image-accept", DEBIAN_REPORT, None, &accept);
        assert_eq!(code, 0i32, "{out}");
        let path = harness.workspace.join("security.toml");
        let written = fs::read_to_string(&path).expect("security.toml");
        assert!(
            written.contains("advisory = \"CVE-2022-3602\""),
            "{written}"
        );
        assert!(written.contains("set = \"//app:image\""), "{written}");
        assert!(
            written.contains("versions = \"1.1.1n-0+deb11u3\""),
            "{written}"
        );
        assert!(!written.contains("CVE-2023-0286"), "{written}");

        let rescript = || {
            harness.query.script_images("//app:image_config\n");
            harness
                .query
                .script_images("bazel-out/k8-fastbuild/bin/app/image.tar\n");
        };
        rescript();
        let (code_3, out_3, err) = run_with(&["security"], &runner, &harness);
        assert!(
            !format!("{out_3}{err}").contains("CVE-2022-3602"),
            "{out_3}{err}"
        );
        assert!(
            format!("{out_3}{err}").contains("CVE-2023-0286"),
            "{out_3}{err}"
        );
        assert_ne!(code_3, 0i32);

        rescript();
        let mut again = vec!["security"];
        again.extend_from_slice(&accept);
        let (code_2, out_2, err_2) = run_with(&again, &runner, &harness);
        assert_eq!(code_2, 0i32, "{out_2}{err_2}");
        assert_eq!(fs::read_to_string(&path).expect("security.toml"), written);
    }

    #[test]
    fn consumer_without_oci_deploy_builds_nothing() {
        let harness = consumer_harness("no-image", &uv_module(), true);
        write_advisory(&harness, "pypi", NO_ADVISORIES);
        let runner = clean_runner();
        let (code, out, err) = run_with(&["security"], &runner, &harness);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(!out.contains("image"), "{out}");
        assert!(
            !runner
                .calls
                .borrow()
                .iter()
                .any(|argv| argv.iter().any(|arg| arg == "build")),
            "{:?}",
            runner.calls.borrow()
        );
    }
}
