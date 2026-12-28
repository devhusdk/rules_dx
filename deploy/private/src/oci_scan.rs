use crate::Env;
use crate::run::{PUBLISH_CHILD_ENV_KEEP, run_publish, scrubbed_command};
use crate::signing::ImageSigning;
use dx_atomic_fs::path_io;
use dx_audit::advisory::SOURCE_BASE_ENV;
use dx_audit::exception::{SecurityProblem, load_security, validate_exception};
use dx_audit::image_scan::{
    ImageFinding, covers, parse_report, severity_list, trivy_args, trivy_cache,
    trivy_database_version, trivy_download_args,
};
use dx_error::DxError;
use dx_error::stdio::counted;
use dx_process_core::capture::RunError;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::io::Write as _;
use std::path::{Path, PathBuf};

const TRIVY_CHILD_ENV_EXTRA: &[&str] = &["XDG_CACHE_HOME", "TRIVY_"];

#[derive(Debug, thiserror::Error)]
pub(crate) enum ScanError {
    #[error("{0}")]
    Audit(#[source] DxError),
    #[error("{0}")]
    Policy(#[source] SecurityProblem),
    #[error("cannot run {}: {source}", .binary.display())]
    Run { binary: PathBuf, source: RunError },
    #[error("trivy failed: {stderr}")]
    TrivyFailed { stderr: String },
}

#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ScanMode {
    Fail,
    #[default]
    Off,
    Warn,
}

impl ScanMode {
    #[inline]
    #[must_use]
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "off" => Some(Self::Off),
            "warn" => Some(Self::Warn),
            "fail" => Some(Self::Fail),
            _ => None,
        }
    }
}

#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct OciChecks {
    pub label: String,
    pub scan: ScanMode,
    pub scan_severity: String,
    pub signing: ImageSigning,
}

impl Default for OciChecks {
    #[inline]
    fn default() -> Self {
        Self {
            scan: ScanMode::Off,
            scan_severity: "HIGH".to_owned(),
            label: String::new(),
            signing: ImageSigning::default(),
        }
    }
}

pub(crate) fn apply_exceptions(
    findings: Vec<ImageFinding>,
    label: &str,
    security_toml: Option<&str>,
    today: &str,
) -> Result<Vec<ImageFinding>, ScanError> {
    let policy = load_security(security_toml).map_err(ScanError::Policy)?;
    let label_next = (!label.is_empty()).then_some(label);
    let live: Vec<_> = policy
        .exceptions
        .iter()
        .filter(|exception| validate_exception(exception, today).is_ok())
        .collect();
    Ok(findings
        .into_iter()
        .filter(|found| {
            !live
                .iter()
                .any(|exception| covers(exception, label_next, found))
        })
        .collect())
}

pub(crate) fn summary(findings: &[ImageFinding], floor: &str) -> Vec<String> {
    let mut lines = vec![format!(
        "image scan: {} at or above {floor}",
        counted(findings.len(), "vulnerability", "vulnerabilities")
    )];
    for found in findings.iter().take(5) {
        let fixed = if found.fixed.is_empty() {
            "none"
        } else {
            &found.fixed
        };
        lines.push(format!(
            "  {} {} installed {} fixed {}",
            found.id, found.package, found.installed, fixed
        ));
    }
    lines
}

pub(crate) fn scan_layout(
    layout: &Path,
    floor: &str,
    label: &str,
    workspace: Option<&Path>,
    advisory_base: Option<&str>,
    run: impl Fn(&[OsString]) -> Result<String, ScanError>,
) -> Result<Vec<ImageFinding>, ScanError> {
    let severities = severity_list(floor).map_err(ScanError::Audit)?;
    let download = |stage: &Path| {
        run(&trivy_download_args(stage))
            .map(drop)
            .map_err(|error| DxError::infra(format!("trivy database download: {error}")))
    };
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let version = || trivy_database_version(advisory_base);
    let cache = trivy_cache(workspace, false, &version, &download).map_err(ScanError::Audit)?;
    let report = run(&trivy_args(layout, &severities, cache.as_deref(), None))?;
    let findings = parse_report(&report).map_err(ScanError::Audit)?;
    let toml = security_toml(workspace)?;
    apply_exceptions(findings, label, toml.as_deref(), &today)
}

fn security_toml(workspace: Option<&Path>) -> Result<Option<String>, ScanError> {
    let Some(path) = workspace.map(|root| root.join("security.toml")) else {
        return Ok(None);
    };
    path_io::if_exists(fs::read_to_string(&path)).map_err(|error| {
        ScanError::Audit(DxError::from_io(
            format!("cannot read {}: {error}", path.display()),
            &error,
        ))
    })
}

pub(crate) fn run_trivy(env: &Env, args: &[OsString]) -> Result<String, ScanError> {
    let binary = env
        .var_os("DX_TRIVY_BIN")
        .map_or_else(|| "trivy".into(), OsStr::to_os_string);
    let mut cmd = scrubbed_command(
        env,
        Path::new(&binary),
        &[PUBLISH_CHILD_ENV_KEEP, TRIVY_CHILD_ENV_EXTRA],
        &[],
    );
    let output = run_publish(cmd.args(args)).map_err(|source| ScanError::Run {
        binary: PathBuf::from(&binary),
        source,
    })?;
    if !output.success() {
        return Err(ScanError::TrivyFailed {
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(crate) fn scan_and_report(
    env: &Env,
    layout: &Path,
    checks: &OciChecks,
    run: impl Fn(&[OsString]) -> Result<String, ScanError>,
) -> i32 {
    if checks.scan == ScanMode::Off {
        return 0;
    }
    let workspace = env.var_os("BUILD_WORKSPACE_DIRECTORY").map(PathBuf::from);
    let advisory_base = env
        .var_os(SOURCE_BASE_ENV)
        .and_then(OsStr::to_str)
        .filter(|base| !base.trim().is_empty());
    match scan_layout(
        layout,
        &checks.scan_severity,
        &checks.label,
        workspace.as_deref(),
        advisory_base,
        run,
    ) {
        Ok(findings) => {
            for line in summary(&findings, &checks.scan_severity) {
                drop(writeln!(io::stdout(), "oci_deploy: {line}"));
            }
            i32::from(checks.scan == ScanMode::Fail && !findings.is_empty())
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "oci_deploy: image scan: {error}"));
            i32::from(checks.scan == ScanMode::Fail)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::scratch_dir;

    const REPORT: &str = r#"{"Results":[{"Vulnerabilities":[
        {"VulnerabilityID":"CVE-2024-0001","PkgName":"openssl","InstalledVersion":"1.0","FixedVersion":"1.1","Severity":"HIGH"},
        {"VulnerabilityID":"CVE-2024-0002","PkgName":"zlib","InstalledVersion":"1.2","Severity":"CRITICAL"}]},
        {"Target":"empty"}]}"#;

    const DEBIAN_REPORT: &str = r#"{"SchemaVersion":2,"ArtifactType":"container_image","Results":[
        {"Target":"layout (debian 11.6)","Class":"os-pkgs","Type":"debian","Vulnerabilities":[
        {"VulnerabilityID":"CVE-2022-3602","PkgName":"libssl1.1","InstalledVersion":"1.1.1n-0+deb11u3","FixedVersion":"1.1.1n-0+deb11u4","Severity":"HIGH"},
        {"VulnerabilityID":"CVE-2023-0286","PkgName":"libssl1.1","InstalledVersion":"1.1.1n-0+deb11u3","FixedVersion":"1.1.1n-0+deb11u4","Severity":"HIGH"}]}]}"#;

    fn exception(advisory: &str, package: &str, expires: &str) -> String {
        format!(
            "[[exception]]\nadvisory = \"{advisory}\"\npackage = \"{package}\"\nscanner = \"oci\"\nversions = \"*\"\nreason = \"base image\"\nexpires = \"{expires}\"\n"
        )
    }

    #[test]
    fn the_summary_names_count_and_fix() {
        let lines = summary(&parse_report(REPORT).expect("report"), "HIGH");
        assert_eq!(lines[0], "image scan: 2 vulnerabilities at or above HIGH");
        assert_eq!(lines[1], "  CVE-2024-0001 openssl installed 1.0 fixed 1.1");
        assert_eq!(lines[2], "  CVE-2024-0002 zlib installed 1.2 fixed none");
    }

    #[test]
    fn an_exception_covers_one_finding() {
        let found = parse_report(REPORT).expect("report");
        let toml = exception("CVE-2024-0001", "openssl", "2999-01-01");
        let left = apply_exceptions(found, "", Some(&toml), "2026-01-01").expect("policy");
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "CVE-2024-0002");
    }

    #[test]
    fn an_exception_matches_scanner_and_version() {
        let found = parse_report(REPORT).expect("report");
        let pinned = |target: &str, versions: &str| {
            exception("CVE-2024-0001", "openssl", "2999-01-01")
                .replace("scanner = \"oci\"", target)
                .replace("versions = \"*\"", &format!("versions = \"{versions}\""))
        };
        let run = |toml: String| {
            apply_exceptions(found.clone(), "", Some(&toml), "2026-01-01")
                .expect("policy")
                .len()
        };
        assert_eq!(run(pinned("scanner = \"oci\"", "1.0")), 1);
        assert_eq!(run(pinned("scanner = \"oci\"", "2.0")), 2);
        assert_eq!(run(pinned("set = \"oci\"", "*")), 2);
    }

    #[test]
    fn a_label_pattern_exception_covers_the_deployment() {
        let found = parse_report(REPORT).expect("report");
        let toml = exception("CVE-2024-0001", "openssl", "2999-01-01");
        let run = |target: &str, label: &str| {
            let toml_owned = toml.replace("scanner = \"oci\"", target);
            apply_exceptions(found.clone(), label, Some(&toml_owned), "2026-01-01")
                .expect("policy")
                .len()
        };
        assert_eq!(run("path = \"//app/...\"", "//app:image"), 1);
        assert_eq!(run("path = \"//app:image\"", "//app:image"), 1);
        assert_eq!(run("path = \"//other/...\"", "//app:image"), 2);
        assert_eq!(run("path = \"//app/...\"", ""), 2);
        assert_eq!(run("scanner = \"oci\"", "//app:image"), 1);
    }

    #[test]
    fn an_expired_exception_covers_nothing() {
        let found = parse_report(REPORT).expect("report");
        let toml = exception("CVE-2024-0001", "openssl", "2020-01-01");
        let left = apply_exceptions(found, "", Some(&toml), "2026-01-01").expect("policy");
        assert_eq!(left.len(), 2);
    }

    #[test]
    fn fail_mode_exits_one_on_findings_only() {
        let checks = OciChecks {
            scan: ScanMode::Fail,
            ..OciChecks::default()
        };
        let layout = Path::new("layout");
        assert_eq!(
            scan_and_report(&Env::default(), layout, &checks, |_| Ok(REPORT.to_owned())),
            1i32
        );
        assert_eq!(
            scan_and_report(&Env::default(), layout, &checks, |_| Ok("{}".to_owned())),
            0i32
        );
        assert_eq!(
            scan_and_report(&Env::default(), layout, &checks, |_| Err(
                ScanError::TrivyFailed {
                    stderr: "no trivy".to_owned()
                }
            )),
            1i32
        );
        let warn = OciChecks {
            scan: ScanMode::Warn,
            ..checks
        };
        assert_eq!(
            scan_and_report(&Env::default(), layout, &warn, |_| Ok(REPORT.to_owned())),
            0i32
        );
    }

    fn scan_recorded(security: Option<&str>) -> Vec<ImageFinding> {
        let scratch = scratch_dir();
        let dir = scratch.path();
        if let Some(text) = security {
            fs::write(dir.join("security.toml"), text).expect("security.toml");
        }
        let mirrored = Some("file:///dx-test-advisory-mirror-absent");
        let found = scan_layout(
            Path::new("layout"),
            "HIGH",
            "",
            Some(dir),
            mirrored,
            |args| {
                let text: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
                if text.contains(&"--download-db-only".into()) {
                    let cache = Path::new(args.last().expect("cache dir"));
                    fs::create_dir_all(cache.join("db")).expect("db");
                    fs::write(cache.join("db/metadata.json"), "{}").expect("metadata");
                    return Ok(String::new());
                }
                assert!(text.contains(&"HIGH,CRITICAL".into()));
                assert!(text.contains(&"--cache-dir".into()));
                Ok(DEBIAN_REPORT.to_owned())
            },
        );
        found.expect("scan")
    }

    #[test]
    fn a_recorded_report_with_real_cves_fails_until_excepted() {
        let found = scan_recorded(None);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].id, "CVE-2022-3602");
        let toml = format!(
            "{}\n[[exception]]\nadvisory = \"CVE-2023-0286\"\npackage = \"libssl1.1\"\nscanner = \"oci\"\nversions = \"1.1.1n-0+deb11u3\"\nreason = \"base image\"\nexpires = \"2999-01-01\"\n",
            exception("CVE-2022-3602", "libssl1.1", "2999-01-01")
        );
        assert_eq!(scan_recorded(Some(&toml)), []);
    }

    #[test]
    fn trivy_runs_without_the_registry_credentials() {
        use crate::test_support::{fake_env, stub_tool};
        let scratch = scratch_dir();
        let tool = stub_tool(scratch.path(), "env-dump");
        let env = fake_env(&[
            ("DX_TRIVY_BIN", tool.to_str()),
            ("OCI_API_TOKEN", Some("fake-oci-token")),
            ("GH_TOKEN", Some("fake-gh-token")),
            ("TRIVY_PASSWORD", Some("fake-trivy-password")),
            ("TRIVY_INSECURE", Some("false")),
            ("XDG_CACHE_HOME", Some("/cache")),
            ("PATH", Some("/fake/bin")),
        ]);
        let dump = run_trivy(&env, &[]).expect("fake trivy");
        assert!(!dump.contains("fake-"), "{dump}");
        assert!(dump.contains("TRIVY_INSECURE=false\n"), "{dump}");
        assert!(dump.contains("XDG_CACHE_HOME=/cache\n"), "{dump}");
        assert!(dump.contains("PATH=/fake/bin\n"), "{dump}");
    }

    #[test]
    fn a_failing_trivy_is_an_error_and_no_empty_report() {
        use crate::test_support::{fake_env, stub_tool};
        let scratch = scratch_dir();
        let tool = stub_tool(scratch.path(), "fail");
        let env = fake_env(&[("DX_TRIVY_BIN", tool.to_str())]);
        let error = run_trivy(&env, &[]).expect_err("trivy failed");
        assert!(matches!(error, ScanError::TrivyFailed { .. }), "{error}");
    }
}
