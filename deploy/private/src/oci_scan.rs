use crate::run::{PUBLISH_CHILD_ENV_KEEP, run_publish, scrubbed_command};
use crate::signing::ImageSigning;
use alloc::fmt;
use core::error::Error;
use dx_audit::exception::{SecurityProblem, load_security, validate_exception};
use dx_audit::image_scan::{
    ImageFinding, covers, parse_report, severity_list, trivy_args, trivy_cache, trivy_download_args,
};
use dx_error::DxError;
use dx_process::capture::RunError;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time;
use std::time::SystemTime;

const TRIVY_CHILD_ENV_EXTRA: &[&str] = &["XDG_CACHE_HOME", "TRIVY_"];

#[derive(Debug)]
pub(crate) enum ScanError {
    Audit(DxError),
    Policy(SecurityProblem),
    Run { binary: PathBuf, source: RunError },
    TrivyFailed { stderr: String },
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Audit(ref source) => write!(f, "{source}"),
            Self::Run {
                ref binary,
                ref source,
            } => {
                write!(f, "cannot run {}: {source}", binary.display())
            }
            Self::TrivyFailed { ref stderr } => write!(f, "trivy failed: {stderr}"),
            Self::Policy(ref source) => write!(f, "{source}"),
        }
    }
}

impl Error for ScanError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Audit(ref source) => Some(source),
            Self::Run {
                ref source,
                binary: _,
            } => Some(source),
            Self::Policy(ref source) => Some(source),
            Self::TrivyFailed { stderr: _ } => None,
        }
    }
}

/// How a deploy reacts to image scan findings.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ScanMode {
    /// Findings fail the deploy.
    Fail,
    /// No scan runs.
    #[default]
    Off,
    /// Findings are reported but do not fail the deploy.
    Warn,
}

impl ScanMode {
    /// Parses `off`, `warn` or `fail`.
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

/// Image checks a deploy runs before it publishes.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct OciChecks {
    /// Label that selects policy exceptions.
    pub label: String,
    /// How scan findings are handled.
    pub scan: ScanMode,
    /// Lowest severity that counts.
    pub scan_severity: String,
    /// Image signing settings.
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
        "image scan: {} vulnerabilities at or above {floor}",
        findings.len()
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

pub(crate) fn today() -> String {
    let seconds = SystemTime::now()
        .duration_since(time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    civil_date(i64::try_from(seconds / 86_400).unwrap_or(i64::MAX))
}

fn civil_date(days: i64) -> String {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

pub(crate) fn scan_layout(
    layout: &Path,
    floor: &str,
    label: &str,
    workspace: Option<&Path>,
    run: impl Fn(&[OsString]) -> Result<String, ScanError>,
) -> Result<Vec<ImageFinding>, ScanError> {
    let severities = severity_list(floor).map_err(ScanError::Audit)?;
    let download = |stage: &Path| {
        run(&trivy_download_args(stage))
            .map(drop)
            .map_err(|error| DxError::infra(format!("trivy database download: {error}")))
    };
    let cache = trivy_cache(workspace, &today(), false, &download).map_err(ScanError::Audit)?;
    let report = run(&trivy_args(layout, &severities, cache.as_deref(), None))?;
    let findings = parse_report(&report).map_err(ScanError::Audit)?;
    let toml = workspace.and_then(|root| fs::read_to_string(root.join("security.toml")).ok());
    apply_exceptions(findings, label, toml.as_deref(), &today())
}

pub(crate) fn run_trivy(args: &[OsString]) -> Result<String, ScanError> {
    let binary = env::var_os("DX_TRIVY").unwrap_or_else(|| "trivy".into());
    let mut cmd = scrubbed_command(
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
    layout: &Path,
    checks: &OciChecks,
    run: impl Fn(&[OsString]) -> Result<String, ScanError>,
) -> i32 {
    if checks.scan == ScanMode::Off {
        return 0;
    }
    let workspace = env::var_os("BUILD_WORKSPACE_DIRECTORY").map(PathBuf::from);
    match scan_layout(
        layout,
        &checks.scan_severity,
        &checks.label,
        workspace.as_deref(),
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
    use std::process;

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
            "schema_version = 1\n[[exception]]\nadvisory = \"{advisory}\"\npackage = \"{package}\"\nset = \"oci\"\nversions = \"*\"\nreason = \"base image\"\nexpires = \"{expires}\"\n"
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
    fn an_exception_matches_set_and_version() {
        let found = parse_report(REPORT).expect("report");
        let pinned = |set: &str, versions: &str| {
            exception("CVE-2024-0001", "openssl", "2999-01-01")
                .replace("set = \"oci\"", &format!("set = \"{set}\""))
                .replace("versions = \"*\"", &format!("versions = \"{versions}\""))
        };
        let run = |toml: String| {
            apply_exceptions(found.clone(), "", Some(&toml), "2026-01-01")
                .expect("policy")
                .len()
        };
        assert_eq!(run(pinned("oci", "1.0")), 1);
        assert_eq!(run(pinned("oci", "2.0")), 2);
        assert_eq!(run(pinned("cargo", "*")), 2);
    }

    #[test]
    fn a_label_pattern_exception_covers_the_deployment() {
        let found = parse_report(REPORT).expect("report");
        let toml = exception("CVE-2024-0001", "openssl", "2999-01-01");
        let run = |set: &str, label: &str| {
            let toml_owned = toml.replace("set = \"oci\"", &format!("set = \"{set}\""));
            apply_exceptions(found.clone(), label, Some(&toml_owned), "2026-01-01")
                .expect("policy")
                .len()
        };
        assert_eq!(run("//app/...", "//app:image"), 1);
        assert_eq!(run("//app:image", "//app:image"), 1);
        assert_eq!(run("//other/...", "//app:image"), 2);
        assert_eq!(run("//app/...", ""), 2);
        assert_eq!(run("oci", "//app:image"), 1);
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
            scan_and_report(layout, &checks, |_| Ok(REPORT.to_owned())),
            1i32
        );
        assert_eq!(
            scan_and_report(layout, &checks, |_| Ok("{}".to_owned())),
            0i32
        );
        assert_eq!(
            scan_and_report(layout, &checks, |_| Err(ScanError::TrivyFailed {
                stderr: "no trivy".to_owned()
            })),
            1i32
        );
        let warn = OciChecks {
            scan: ScanMode::Warn,
            ..checks
        };
        assert_eq!(
            scan_and_report(layout, &warn, |_| Ok(REPORT.to_owned())),
            0i32
        );
    }

    fn scan_recorded(security: Option<&str>) -> Vec<ImageFinding> {
        let dir = env::temp_dir().join(format!("dx-oci-scan-{}", process::id()));
        fs::create_dir_all(&dir).expect("dir");
        if let Some(text) = security {
            fs::write(dir.join("security.toml"), text).expect("security.toml");
        }
        let found = scan_layout(Path::new("layout"), "HIGH", "", Some(&dir), |args| {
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
        });
        fs::remove_dir_all(&dir).expect("cleanup");
        found.expect("scan")
    }

    #[test]
    fn a_recorded_report_with_real_cves_fails_until_excepted() {
        let found = scan_recorded(None);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].id, "CVE-2022-3602");
        let toml = format!(
            "{}\n[[exception]]\nadvisory = \"CVE-2023-0286\"\npackage = \"libssl1.1\"\nset = \"oci\"\nversions = \"1.1.1n-0+deb11u3\"\nreason = \"base image\"\nexpires = \"2999-01-01\"\n",
            exception("CVE-2022-3602", "libssl1.1", "2999-01-01")
        );
        assert_eq!(
            scan_recorded(Some(&toml)),
            [] as [dx_audit::image_scan::ImageFinding; 0]
        );
    }

    #[cfg(unix)]
    #[test]
    fn trivy_runs_without_the_registry_credentials() {
        use crate::test_support::{env_test_in_child, scratch_dir, with_env};
        if env_test_in_child("oci_scan::tests::trivy_runs_without_the_registry_credentials") {
            return;
        }
        let scratch = scratch_dir();
        let tool = scratch.path().join("trivy");
        dx_testing::executable_script(&tool, "#!/bin/sh\nexec env\n");
        let env = with_env(
            &[
                ("DX_TRIVY", tool.to_str()),
                ("OCI_API_TOKEN", Some("fake-oci-token")),
                ("GH_TOKEN", Some("fake-gh-token")),
                ("TRIVY_PASSWORD", Some("fake-trivy-password")),
                ("TRIVY_INSECURE", Some("false")),
                ("XDG_CACHE_HOME", Some("/cache")),
            ],
            || run_trivy(&[]).expect("fake trivy"),
        );
        assert!(!env.contains("fake-"), "{env}");
        assert!(env.contains("TRIVY_INSECURE=false\n"), "{env}");
        assert!(env.contains("XDG_CACHE_HOME=/cache\n"), "{env}");
        assert!(env.contains("PATH="), "{env}");
    }

    #[test]
    fn civil_dates_follow_the_calendar() {
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(19_782), "2024-02-29");
    }
}
