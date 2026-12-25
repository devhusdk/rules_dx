use alloc::collections::BTreeMap;
use dx_error::DxError;
use dx_lockfiles::pnpm;

use crate::locks;
use crate::vuln::LockedPackage;
use std::path::Path;
use url::Url;

#[must_use]
pub(crate) fn is_npm_git_reference(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("git+")
        || lower.contains("git://")
        || lower.starts_with("git@")
        || lower.contains("://git@")
    {
        return true;
    }
    for prefix in [
        "github:",
        "gitlab:",
        "bitbucket:",
        "gist:",
        "git://",
        "git+",
    ] {
        if lower.starts_with(prefix) {
            return true;
        }
    }
    if lower.contains("codeload.github.com") || lower.contains("/tarball/") {
        return true;
    }
    let without_fragment = lower.split(['#', '?']).next().unwrap_or(&lower);
    if Path::new(without_fragment)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("git"))
        || without_fragment.contains(".git/")
    {
        return true;
    }
    false
}

fn pnpm_resolution_is_git(resolution: &BTreeMap<String, String>) -> bool {
    let field = |name: &str| resolution.get(name).map_or("", |value| value.trim());
    field("type").eq_ignore_ascii_case("git")
        || !field("commit").is_empty()
        || is_npm_git_reference(field("repo"))
        || is_npm_git_reference(field("tarball"))
}

#[inline]
pub fn pnpm_packages(text: &str) -> Result<Vec<pnpm::Package>, DxError> {
    let lock =
        pnpm::lock(text).map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    let mut packages: Vec<pnpm::Package> = lock
        .into_iter()
        .flat_map(|found| found.packages)
        .filter(|package| {
            !package.reference.starts_with("link:") && !package.resolution.contains_key("directory")
        })
        .collect();
    packages.sort();
    packages.dedup();
    Ok(packages)
}

#[inline]
#[must_use]
pub fn pnpm_purl_source(package: &pnpm::Package) -> Option<(&'static str, String)> {
    if package.is_from_registry() {
        return None;
    }
    let field = |name: &str| package.resolution.get(name);
    if let (Some(repo), Some(commit)) = (field("repo"), field("commit")) {
        let repo = remote_url(repo.strip_prefix("git+").unwrap_or(repo))?;
        return Some(("vcs_url", format!("git+{repo}@{commit}")));
    }
    let tarball = field("tarball").unwrap_or(&package.reference);
    let url = remote_url(tarball).filter(|url| matches!(url.scheme(), "http" | "https"))?;
    Some(("download_url", url.into()))
}

fn remote_url(text: &str) -> Option<Url> {
    let mut url = if text.contains("://") {
        Url::parse(text).ok()?
    } else {
        let (host, path) = text
            .split_once(':')
            .filter(|(host, _)| host.contains('@'))?;
        Url::parse(&format!("ssh://{host}/{path}")).ok()?
    };
    if matches!(url.scheme(), "http" | "https") {
        url.set_username("").ok()?;
        url.set_password(None).ok()?;
    }
    Some(url)
}

#[inline]
pub fn parse_pnpm_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut out: Vec<LockedPackage> = pnpm_packages(text)?
        .into_iter()
        .map(|package| {
            let is_git = is_npm_git_reference(&package.reference)
                || pnpm_resolution_is_git(&package.resolution);
            LockedPackage {
                is_git,
                is_private: !is_git && !package.is_from_registry(),
                ..LockedPackage::new("npm", package.name, package.version.unwrap_or_default())
            }
        })
        .collect();
    locks::sort_unique(&mut out);
    Ok(out)
}
