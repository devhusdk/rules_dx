use alloc::collections::BTreeMap;
use dx_error::DxError;
use dx_lockfiles::pnpm;

use crate::vuln::LockedPackage;
use std::path::Path;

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
            !package.version.starts_with("link:") && !package.version.starts_with("file:")
        })
        .collect();
    packages.sort_by(|left, right| {
        (&left.name, &left.version, &left.resolution).cmp(&(
            &right.name,
            &right.version,
            &right.resolution,
        ))
    });
    packages.dedup();
    Ok(packages)
}

#[inline]
pub fn parse_pnpm_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut out: Vec<LockedPackage> = pnpm_packages(text)?
        .into_iter()
        .map(|package| LockedPackage {
            is_git: is_npm_git_reference(&package.version)
                || pnpm_resolution_is_git(&package.resolution),
            ..LockedPackage::new("npm", package.name, package.version)
        })
        .collect();
    out.sort_by(|left, right| {
        (&left.name, &left.version, left.is_git).cmp(&(&right.name, &right.version, right.is_git))
    });
    out.dedup_by(|later, earlier| {
        earlier.name == later.name
            && earlier.version == later.version
            && earlier.is_git == later.is_git
    });
    Ok(out)
}
