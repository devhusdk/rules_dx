use crate::ubuntu;
use alloc::borrow::Cow;
use std::env;
use std::path::{Path, PathBuf};

pub const CACHE_REL: &str = ".cache/dx/advisory";

pub const SOURCE_BASE_ENV: &str = "DX_ADVISORY_BASE";

pub(crate) const TRIVY_DIR: &str = "trivy";

pub const PYPI_FAMILY: &str = "pypi";

#[must_use]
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
#[inline]
pub fn yanked_family(set: &str) -> Option<&'static str> {
    match set {
        "cargo" => Some("cargo-yanked"),
        PYPI_FAMILY => Some("pypi-yanked"),
        _ => None,
    }
}

#[must_use]
#[inline]
pub fn advisory_source(family: &str) -> Option<Cow<'static, str>> {
    if family == "cran" {
        return Some("https://osv-vulnerabilities.storage.googleapis.com/CRAN/all.zip".into());
    }
    if let Some(release) = ubuntu::family_release(family) {
        return dx_ecosystems::osv_source_of_family(ubuntu::FAMILY)
            .map(|template| template.replace("{release}", release).into());
    }
    dx_ecosystems::osv_source_of_family(family).map(Cow::Borrowed)
}

#[must_use]
#[inline]
pub fn source_base() -> Option<String> {
    env::var(SOURCE_BASE_ENV)
        .ok()
        .filter(|base| !base.trim().is_empty())
}

#[must_use]
#[inline]
pub fn source_url(url: &str, base: Option<&str>) -> String {
    match (base, url.strip_prefix("https://")) {
        (Some(given), Some(rest)) => format!("{}/{rest}", given.trim().trim_end_matches('/')),
        _ => url.to_owned(),
    }
}

#[must_use]
pub(crate) fn is_accepted_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("file://")) && url::Url::parse(url).is_ok()
}

#[must_use]
#[inline]
pub fn file_url_path(url: &str) -> Option<PathBuf> {
    url::Url::parse(url).ok()?.to_file_path().ok()
}

#[inline]
pub fn file_url(path: &Path) -> Option<String> {
    url::Url::from_file_path(path).ok().map(String::from)
}

#[must_use]
#[inline]
pub fn cache_path(workspace: &Path, name: &str) -> PathBuf {
    workspace.join(CACHE_REL).join(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vuln;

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
            ("ubuntu-22.04", "Ubuntu%3A22.04%3ALTS"),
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
}
