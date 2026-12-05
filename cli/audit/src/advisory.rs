use std::fs;
use std::env;
use std::path::{Path, PathBuf};

/// The code advisory refresh failed.
pub const CODE_ADVISORY_REFRESH_FAILED: &str = "advisory_refresh_failed";

/// The cache rel.
pub const CACHE_REL: &str = ".dx/local/advisory";

pub(in crate) const SOURCE_BASE_ENV: &str = "DX_ADVISORY_BASE";

pub(in crate) const TRIVY_DIR: &str = "trivy";

/// The pypi family.
pub const PYPI_FAMILY: &str = "pypi";

#[must_use]
/// Advisory family.
#[inline]
pub fn advisory_family(set: &str) -> Option<&'static str> {
    match set {
        "npm-adopt" | "npm-adopt-polyglot" | "npm-tools" => Some("npm"),
        "ruby" => Some("rubygems"),
        "cran" => Some("cran"),
        _ => dx_ecosystems::advisory_family_named(set),
    }
}

#[must_use]
/// Yanked family.
#[inline]
pub fn yanked_family(set: &str) -> Option<&'static str> {
    match set {
        "cargo" => Some("cargo-yanked"),
        PYPI_FAMILY => Some("pypi-yanked"),
        _ => None,
    }
}

#[must_use]
/// Advisory source.
#[inline]
pub fn advisory_source(family: &str) -> Option<&'static str> {
    match family {
        "cran" => Some("https://osv-vulnerabilities.storage.googleapis.com/CRAN/all.zip"),
        _ => dx_ecosystems::osv_source_of_family(family),
    }
}

#[must_use]
/// Source base.
#[inline]
pub fn source_base() -> Option<String> {
    env::var(SOURCE_BASE_ENV)
        .ok()
        .filter(|base| !base.trim().is_empty())
}

#[must_use]
/// Source url.
#[inline]
pub fn source_url(url: &str, base: Option<&str>) -> String {
    match (base, url.strip_prefix("https://")) {
        (Some(base), Some(rest)) => format!("{}/{rest}", base.trim().trim_end_matches('/')),
        _ => url.to_owned(),
    }
}

#[must_use]
pub(in crate) fn is_accepted_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("file://")) && url::Url::parse(url).is_ok()
}

#[must_use]
/// File url path.
#[inline]
pub fn file_url_path(url: &str) -> Option<PathBuf> {
    url::Url::parse(url).ok()?.to_file_path().ok()
}

/// File url.
#[inline]
pub fn file_url(path: &Path) -> Option<String> {
    url::Url::from_file_path(path).ok().map(String::from)
}

#[must_use]
/// Day dir.
#[inline]
pub fn day_dir(workspace: &Path, date: &str) -> PathBuf {
    workspace.join(CACHE_REL).join(date)
}

#[must_use]
/// Newest day with.
#[inline]
pub fn newest_day_with(workspace: &Path, rel: &str) -> Option<PathBuf> {
    let root = workspace.join(CACHE_REL);
    let mut days: Vec<String> = fs::read_dir(&root)
        .ok()?
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_audit_date(name))
        .collect();
    days.sort_unstable();
    days.into_iter()
        .rev()
        .map(|day| root.join(day))
        .find(|day| day.join(rel).exists())
}

/// Prune other days.
#[inline]
pub fn prune_other_days(workspace: &Path, today: &str, name: &str) {
    let root = workspace.join(CACHE_REL);
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(day) = entry.file_name().into_string() else {
            continue;
        };
        if day == today || !is_audit_date(&day) {
            continue;
        }
        let stale = entry.path().join(name);
        if stale.is_dir() {
            dx_atomic_fs::discard_dir(&stale);
        } else {
            dx_atomic_fs::discard_file(&stale);
        }
        drop(fs::remove_dir(entry.path()));
    }
}

#[must_use]
pub(in crate) fn is_audit_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vuln;
    use std::fs;

    #[test]
    fn refresh_failure_code_is_pinned() {
        assert_eq!(CODE_ADVISORY_REFRESH_FAILED, "advisory_refresh_failed");
    }

    #[test]
    fn advisory_sources_are_https_database_downloads_without_inventory() {
        for (set, ecosystem) in [
            ("cargo", "crates.io"),
            ("npm", "npm"),
            ("maven", "Maven"),
            ("nuget", "NuGet"),
            ("go", "Go"),
            ("rubygems", "RubyGems"),
            ("pypi", "PyPI"),
            ("hex", "Hex"),
            ("pub", "Pub"),
            ("packagist", "Packagist"),
            ("hackage", "Hackage"),
            ("swifturl", "SwiftURL"),
            ("julia", "Julia"),
            ("opam", "opam"),
            ("cran", "CRAN"),
        ] {
            let url = advisory_source(set).unwrap_or_else(|| panic!("{set} needs a source"));
            assert!(url.starts_with("https://"), "{set} must be https");
            assert!(
                url.contains(ecosystem) && url.ends_with("/all.zip"),
                "{set} must name its OSV ecosystem bucket"
            );
            assert!(!url.contains('?'), "{set} must carry no query");
        }
        assert_eq!(advisory_source("unknown-set"), None);
        assert_eq!(advisory_source(""), None);
    }

    #[test]
    fn sets_map_to_their_advisory_family() {
        for set in ["npm", "npm-adopt", "npm-adopt-polyglot", "npm-tools"] {
            assert_eq!(advisory_family(set), Some("npm"), "{set} is npm");
        }
        assert_eq!(advisory_family("cargo"), Some("cargo"));
        for key in ["ruby", "rubygems"] {
            assert_eq!(advisory_family(key), Some("rubygems"), "{key}");
        }
        assert_eq!(advisory_family("powershell"), None);
        assert_eq!(advisory_source("powershell"), None);
        assert_eq!(
            advisory_source("ruby"),
            None,
            "sets must map to a family first"
        );
        assert_eq!(advisory_family("cpan"), Some("cpan"));
        assert!(
            advisory_source("cpan")
                .is_some_and(|url| url.ends_with("/cpan-security-advisory.json"))
        );
        assert_eq!(advisory_family("uv"), None);
        assert_eq!(yanked_family("cargo"), Some("cargo-yanked"));
        assert_eq!(yanked_family("pypi"), Some("pypi-yanked"));
        assert_eq!(yanked_family("npm"), None);
        assert_eq!(advisory_family("unknown-set"), None);
    }

    #[test]
    fn osv_only_sets_are_their_own_family() {
        for set in vuln::VERSION_FAMILIES {
            assert_eq!(advisory_family(set), Some(*set));
        }
    }

    #[test]
    fn a_source_base_moves_the_host_under_the_base() {
        let url = "https://osv-vulnerabilities.storage.googleapis.com/crates.io/all.zip";
        assert_eq!(source_url(url, None), url);
        assert_eq!(
            source_url(url, Some("file:///srv/mirror/")),
            "file:///srv/mirror/osv-vulnerabilities.storage.googleapis.com/crates.io/all.zip"
        );
    }

    #[test]
    fn only_https_and_file_urls_are_fetched() {
        assert!(is_accepted_url("https://osv.dev/all.zip"));
        assert!(is_accepted_url("file:///opt/mirror/all.zip"));
        assert!(!is_accepted_url("http://osv.dev/all.zip"));
        assert!(!is_accepted_url(""));
    }

    #[test]
    fn the_newest_day_holding_a_file_wins_and_other_days_are_pruned() {
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = dir.path();
        for (day, file) in [
            ("2026-01-01", "cargo.json"),
            ("2026-01-03", "npm.json"),
            ("2026-01-02", "cargo.json"),
        ] {
            let path = day_dir(workspace, day).join(file);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(&path, "[]").expect("write");
        }
        fs::create_dir_all(workspace.join(CACHE_REL).join("not-a-day")).expect("mkdir");
        assert_eq!(
            newest_day_with(workspace, "cargo.json"),
            Some(day_dir(workspace, "2026-01-02"))
        );
        assert_eq!(newest_day_with(workspace, "go.json"), None);
        prune_other_days(workspace, "2026-01-03", "cargo.json");
        assert_eq!(newest_day_with(workspace, "cargo.json"), None);
        assert!(!day_dir(workspace, "2026-01-01").exists());
        assert!(day_dir(workspace, "2026-01-03").join("npm.json").is_file());
    }

    #[test]
    fn audit_dates_are_strict() {
        assert!(is_audit_date("2026-09-18"));
        for bad in ["2026-9-18", "2026/09/18", "2026-13-01", "2026-0X-18", "x"] {
            assert!(!is_audit_date(bad), "{bad}");
        }
    }
}
