use dx_error::DxError;
use dx_error::code::ErrorCode;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::advisory::{CACHE_REL, TRIVY_DIR};
use crate::exception::{ExceptionTarget, RiskException, Scanner};
use crate::vuln;
use core::time::Duration;
use dx_atomic_fs::commit;
use dx_atomic_fs::lease;
use dx_path::pattern::pattern_covers;

const FETCH_TIMEOUT: Duration = Duration::from_mins(15);
const LOCK_NAME: &str = "trivy.lock";
const STAMP_NAME: &str = "dx-manifest";
const DB_REPOSITORY: &str = "mirror.gcr.io/aquasec/trivy-db:2";
const DB_MANIFEST_URL: &str = "https://mirror.gcr.io/v2/aquasec/trivy-db/manifests/2";
const DB_MANIFEST_TYPES: &str = "application/vnd.oci.image.manifest.v1+json";
pub const SEVERITIES: [&str; 4] = ["LOW", "MEDIUM", "HIGH", "CRITICAL"];

pub const IMAGE_SET: &str = "oci";

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ImageFinding {
    pub fixed: String,
    pub id: String,
    pub installed: String,
    pub package: String,
    pub severity: String,
}

#[derive(Deserialize)]
struct Report {
    #[serde(rename = "Results", default, deserialize_with = "null_as_empty")]
    results: Vec<ReportResult>,
}

#[derive(Deserialize)]
struct ReportResult {
    #[serde(
        rename = "Vulnerabilities",
        default,
        deserialize_with = "null_as_empty"
    )]
    vulnerabilities: Vec<ReportVulnerability>,
}

#[derive(Deserialize)]
struct ReportVulnerability {
    #[serde(rename = "FixedVersion", default)]
    fixed: String,
    #[serde(rename = "VulnerabilityID", default)]
    id: String,
    #[serde(rename = "InstalledVersion", default)]
    installed: String,
    #[serde(rename = "PkgName", default)]
    package: String,
    #[serde(rename = "Severity", default)]
    severity: String,
}

fn null_as_empty<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default())
}

#[inline]
pub fn severity_list(floor: &str) -> Result<String, DxError> {
    let at = SEVERITIES
        .iter()
        .position(|name| *name == floor)
        .ok_or_else(|| {
            DxError::usage(format!(
                "scan_severity '{floor}': want LOW, MEDIUM, HIGH or CRITICAL"
            ))
        })?;
    Ok(SEVERITIES
        .iter()
        .skip(at)
        .copied()
        .collect::<Vec<_>>()
        .join(","))
}

#[must_use]
#[inline]
pub fn trivy_args(
    image: &Path,
    severities: &str,
    cache: Option<&Path>,
    output: Option<&Path>,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "image",
        "--format",
        "json",
        "--quiet",
        "--exit-code",
        "0",
        "--scanners",
        "vuln",
        "--skip-db-update",
        "--skip-check-update",
        "--offline-scan",
        "--disable-telemetry",
        "--skip-version-check",
        "--severity",
        severities,
    ]
    .iter()
    .map(OsString::from)
    .collect();
    if let Some(cache_dir) = cache {
        args.push("--cache-dir".into());
        args.push(cache_dir.into());
    }
    if let Some(output_path) = output {
        args.push("--output".into());
        args.push(output_path.into());
    }
    args.push("--input".into());
    args.push(image.into());
    args
}

#[inline]
pub fn parse_report(json: &str) -> Result<Vec<ImageFinding>, DxError> {
    let report: Report = serde_json::from_str(json)
        .map_err(|error| DxError::failure(format!("trivy report: {error}")))?;
    Ok(report
        .results
        .into_iter()
        .flat_map(|result| result.vulnerabilities)
        .map(|found| ImageFinding {
            fixed: found.fixed,
            id: found.id,
            installed: found.installed,
            package: found.package,
            severity: found.severity,
        })
        .collect())
}

#[must_use]
#[inline]
pub fn covers(exception: &RiskException, label: Option<&str>, found: &ImageFinding) -> bool {
    let target_matches = match &exception.target {
        ExceptionTarget::Path(pattern) => label.is_some_and(|name| pattern_covers(pattern, name)),
        ExceptionTarget::Scanner(scanner) => *scanner == Scanner::Oci,
        ExceptionTarget::Set(_) => false,
    };
    target_matches
        && exception.advisory == found.id
        && exception.package == found.package
        && (exception.versions.trim() == "*"
            || vuln::version_affected(IMAGE_SET, &exception.versions, &found.installed))
}

#[must_use]
#[inline]
pub fn trivy_download_args(cache: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "image",
        "--download-db-only",
        "--no-progress",
        "--quiet",
        "--disable-telemetry",
        "--skip-version-check",
        "--db-repository",
        DB_REPOSITORY,
        "--cache-dir",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    args.push(cache.into());
    args
}

#[inline]
pub fn trivy_database_version(base: Option<&str>) -> Result<Option<String>, DxError> {
    if base.is_some() {
        return Ok(None);
    }
    let failed = |detail: String| {
        DxError::infra(format!(
            "{}: could not ask {DB_MANIFEST_URL} for the trivy database version: {detail}",
            ErrorCode::AdvisoryRefreshFailed.name()
        ))
    };
    let headers = dx_http::Client::new(dx_http::Settings::default())
        .and_then(|client| client.head(DB_MANIFEST_URL, &[("Accept", DB_MANIFEST_TYPES)]))
        .map_err(|error| failed(error.to_string()))?;
    headers
        .get("docker-content-digest")
        .and_then(|value| value.to_str().ok())
        .map(|digest| Some(digest.to_owned()))
        .ok_or_else(|| failed("the reply named no manifest digest".to_owned()))
}

#[inline]
pub fn trivy_cache(
    workspace: Option<&Path>,
    offline: bool,
    version: &dyn Fn() -> Result<Option<String>, DxError>,
    download: &dyn Fn(&Path) -> Result<(), DxError>,
) -> Result<Option<PathBuf>, DxError> {
    let Some(root) = workspace else {
        return Ok(None);
    };
    let parent = root.join(CACHE_REL);
    let cache = parent.join(TRIVY_DIR);
    if offline {
        return if installed(&cache) {
            Ok(Some(cache))
        } else {
            Err(DxError::infra(format!(
                "{}: no trivy database under {} and --offline forbids downloading one; run once without --offline",
                ErrorCode::AdvisoryRefreshFailed.name(),
                parent.display()
            )))
        };
    }
    fs::create_dir_all(&parent)
        .map_err(|error| DxError::infra(format!("{}: {error}", parent.display())))?;
    let lock = parent.join(LOCK_NAME);
    let _lock = lease::acquire_exclusive_at(&lock, FETCH_TIMEOUT)
        .map_err(|error| DxError::infra(format!("{}: {error}", lock.display())))?;
    let current = version()?;
    if installed(&cache)
        && current.is_some()
        && fs::read_to_string(cache.join(STAMP_NAME)).ok() == current
    {
        return Ok(Some(cache));
    }
    let swap = commit::TreeSwap {
        current: cache.clone(),
        retired: parent.join("trivy.prev"),
        stage: parent.join("trivy.part"),
    };
    let result = install(&swap, current.as_deref(), download);
    dx_atomic_fs::discard_dir(&swap.stage);
    dx_atomic_fs::discard_dir(&swap.retired);
    result?;
    Ok(Some(cache))
}

fn installed(cache: &Path) -> bool {
    cache.join("db").join("metadata.json").is_file()
}

fn install(
    swap: &commit::TreeSwap,
    version: Option<&str>,
    download: &dyn Fn(&Path) -> Result<(), DxError>,
) -> Result<(), DxError> {
    dx_atomic_fs::discard_dir(&swap.stage);
    dx_atomic_fs::discard_dir(&swap.retired);
    fs::create_dir_all(&swap.stage)
        .map_err(|error| DxError::infra(format!("{}: {error}", swap.stage.display())))?;
    download(&swap.stage)?;
    if !installed(&swap.stage) {
        return Err(DxError::infra(format!(
            "{}: the trivy database download left no db/metadata.json in {}",
            ErrorCode::AdvisoryRefreshFailed.name(),
            swap.stage.display()
        )));
    }
    if let Some(version) = version {
        let stamp = swap.stage.join(STAMP_NAME);
        dx_atomic_fs::write_atomic(&stamp, version.as_bytes())
            .map_err(|error| DxError::infra(format!("{}: {error}", stamp.display())))?;
    }
    commit::publish_tree_swap(swap)
        .map_err(|error| DxError::infra(format!("{}: {error}", swap.current.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPORT: &str = r#"{"Results":[{"Vulnerabilities":[
        {"VulnerabilityID":"CVE-2024-0001","PkgName":"openssl","InstalledVersion":"1.0","FixedVersion":"1.1","Severity":"HIGH"},
        {"VulnerabilityID":"CVE-2024-0002","PkgName":"zlib","InstalledVersion":"1.2","Severity":"CRITICAL"}]},
        {"Target":"empty"}]}"#;

    fn exception(target: ExceptionTarget, versions: &str) -> RiskException {
        RiskException {
            advisory: "CVE-2024-0001".to_owned(),
            package: "openssl".to_owned(),
            target,
            versions: versions.to_owned(),
            reason: "base image".to_owned(),
            expires: "2999-01-01".to_owned(),
            line: 1,
        }
    }

    #[test]
    fn severities_run_from_the_floor_up() {
        assert_eq!(severity_list("HIGH").as_deref(), Ok("HIGH,CRITICAL"));
        drop(severity_list("high").unwrap_err());
    }

    #[test]
    fn the_report_lists_findings() {
        let found = parse_report(REPORT).expect("report");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].package, "openssl");
        assert_eq!(found[1].fixed, "");
    }

    #[test]
    fn the_arguments_are_offline_and_name_the_image() {
        let args = trivy_args(
            Path::new("l"),
            "HIGH,CRITICAL",
            Some(Path::new("c")),
            Some(Path::new("r.json")),
        );
        let text: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
        assert!(text.contains(&"--offline-scan".into()));
        assert!(text.contains(&"--skip-db-update".into()));
        assert!(text.contains(&"--skip-version-check".into()));
        assert!(text.windows(2).any(|pair| pair == ["--output", "r.json"]));
        assert_eq!(text[text.len() - 2..], ["--input", "l"]);
    }

    #[test]
    fn an_exception_matches_scanner_label_and_version() {
        let oci = || ExceptionTarget::Scanner(Scanner::Oci);
        let path = |pattern: &str| ExceptionTarget::Path(pattern.to_owned());
        let found = &parse_report(REPORT).expect("report")[0];
        let label = Some("//app:image");
        assert!(covers(&exception(oci(), "*"), label, found));
        assert!(covers(&exception(oci(), "1.0"), None, found));
        assert!(!covers(&exception(oci(), "2.0"), label, found));
        assert!(covers(&exception(path("//app/..."), "*"), label, found));
        assert!(covers(&exception(path("//app:image"), "*"), label, found));
        assert!(!covers(&exception(path("//other/..."), "*"), label, found));
        assert!(!covers(&exception(path("//app/..."), "*"), None, found));
        for other in [
            ExceptionTarget::Set("//app/...".to_owned()),
            ExceptionTarget::Set("oci".to_owned()),
            ExceptionTarget::Scanner(Scanner::TrivyConfig),
        ] {
            assert!(!covers(&exception(other, "*"), label, found));
        }
        for other in [
            ImageFinding {
                id: "CVE-2024-0002".to_owned(),
                ..found.clone()
            },
            ImageFinding {
                package: "zlib".to_owned(),
                ..found.clone()
            },
        ] {
            assert!(!covers(&exception(oci(), "*"), label, &other), "{other:?}");
        }
    }

    fn version(name: &'static str) -> impl Fn() -> Result<Option<String>, DxError> {
        move || Ok(Some(name.to_owned()))
    }

    fn unknown() -> Result<Option<String>, DxError> {
        Ok(None)
    }

    #[test]
    fn a_download_starts_clean_after_an_interrupted_one() {
        let dir = dx_test_scratch::tempdir("dx-audit-");
        let parent = dir.path().join(CACHE_REL);
        for left in ["trivy.part", "trivy.prev"] {
            fs::create_dir_all(parent.join(left)).expect("directory");
            fs::write(parent.join(left).join("half"), "half").expect("file");
        }
        let cache = trivy_cache(Some(dir.path()), false, &version("a"), &|stage| {
            assert!(!stage.join("half").exists(), "stage keeps old files");
            fake_download(stage)
        })
        .expect("downloads")
        .expect("cache");
        assert!(installed(&cache));
        assert!(!cache.join("half").exists());
        assert!(!parent.join("trivy.part").exists());
        assert!(!parent.join("trivy.prev").exists());
    }

    fn fake_download(stage: &Path) -> Result<(), DxError> {
        fs::create_dir_all(stage.join("db"))
            .map_err(|error| DxError::infra(format!("db: {error}")))?;
        fs::write(stage.join("db/metadata.json"), "{}")
            .map_err(|error| DxError::infra(format!("metadata: {error}")))?;
        Ok(())
    }

    fn never_download(_: &Path) -> Result<(), DxError> {
        Err(DxError::failure("must not download"))
    }

    #[test]
    fn the_trivy_database_is_downloaded_again_only_when_it_changed() {
        let dir = dx_test_scratch::tempdir("dx-audit-");
        let root = dir.path();
        let first = trivy_cache(Some(root), false, &version("a"), &fake_download)
            .expect("downloads")
            .expect("cache");
        let again = trivy_cache(Some(root), false, &version("a"), &never_download)
            .expect("reuses")
            .expect("cache");
        assert_eq!(again, first);
        let changed = trivy_cache(Some(root), false, &version("b"), &never_download)
            .expect_err("a new version is downloaded");
        assert!(
            changed.to_string().contains("must not download"),
            "{changed}"
        );
        let blind = trivy_cache(Some(root), false, &unknown, &never_download)
            .expect_err("an unknown version is downloaded");
        assert!(blind.to_string().contains("must not download"), "{blind}");
        let error = trivy_cache(
            Some(root),
            false,
            &|| Err(DxError::infra("unreachable")),
            &never_download,
        )
        .expect_err("an unreachable source fails");
        assert!(error.to_string().contains("unreachable"), "{error}");
    }

    #[test]
    fn offline_uses_the_database_on_disk_or_fails() {
        let dir = dx_test_scratch::tempdir("dx-audit-");
        let root = dir.path();
        let never_ask = || Err(DxError::failure("must not ask"));
        let error = trivy_cache(Some(root), true, &never_ask, &never_download)
            .expect_err("nothing on disk");
        assert!(error.to_string().contains("--offline"), "{error}");
        let first = trivy_cache(Some(root), false, &version("a"), &fake_download)
            .expect("downloads")
            .expect("cache");
        let cache = trivy_cache(Some(root), true, &never_ask, &never_download)
            .expect("offline")
            .expect("cache");
        assert_eq!(cache, first);
    }

    #[test]
    fn a_download_without_a_database_is_refused() {
        let dir = dx_test_scratch::tempdir("dx-audit-");
        let error = trivy_cache(Some(dir.path()), false, &version("a"), &|_| Ok(()))
            .expect_err("empty download");
        assert!(error.to_string().contains("db/metadata.json"), "{error}");
        assert!(!installed(&dir.path().join(CACHE_REL).join("trivy")));
    }

    #[test]
    fn without_a_workspace_trivy_keeps_its_own_cache() {
        assert_eq!(
            trivy_cache(None, false, &unknown, &never_download),
            Ok(None)
        );
    }

    #[test]
    fn the_download_fetches_only_the_vulnerability_database() {
        let args = trivy_download_args(Path::new("/c"));
        assert_eq!(
            args[..2],
            [OsString::from("image"), "--download-db-only".into()]
        );
        assert_eq!(args.last(), Some(&OsString::from("/c")));
    }

    #[test]
    fn report_with_null_lists_has_no_findings() {
        for json in [
            r#"{"Results":null}"#,
            r#"{"Results":[{"Vulnerabilities":null}]}"#,
            "{}",
        ] {
            assert_eq!(parse_report(json).expect(json), []);
        }
    }
}
