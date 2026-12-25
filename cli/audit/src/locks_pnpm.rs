use dx_error::DxError;
use dx_lockfiles::npm_registries::NpmRegistry;
use dx_lockfiles::pnpm;

use crate::locks;
use crate::registry::{download_source, registry_source};
use crate::vuln::{LockedPackage, PackageSource};
use std::path::Path;
use url::Url;

const NPMJS: &str = "https://registry.npmjs.org";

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

fn pnpm_source(package: &pnpm::Package) -> PackageSource {
    let field = |name: &str| {
        package
            .resolution
            .get(name)
            .map_or("", |value| value.trim())
    };
    let reference = package.reference.as_str();
    if let Some(path) = package.resolution.get("directory") {
        return PackageSource::Directory(path.clone());
    }
    if let Some(path) = reference.strip_prefix("link:") {
        return PackageSource::Directory(path.to_owned());
    }
    let is_git = field("type").eq_ignore_ascii_case("git")
        || !field("commit").is_empty()
        || [reference, field("repo"), field("tarball")]
            .into_iter()
            .any(is_npm_git_reference);
    let location = [field("repo"), field("tarball"), reference]
        .into_iter()
        .find(|text| !text.is_empty())
        .unwrap_or_default();
    if is_git {
        PackageSource::Git(location.strip_prefix("git+").unwrap_or(location).to_owned())
    } else if package.is_from_registry() {
        match field("tarball") {
            "" => PackageSource::Registry,
            url => download_source(url, &[NPMJS]),
        }
    } else if let Some(path) = location.strip_prefix("file:") {
        PackageSource::Archive(path.to_owned())
    } else {
        PackageSource::Url(location.to_owned())
    }
}

fn pnpm_revision(package: &pnpm::Package) -> Option<String> {
    let field = |name: &str| package.resolution.get(name).map(String::as_str);
    let commit_of = |location: &str| {
        location
            .rsplit(['/', '#'])
            .next()
            .filter(|part| part.len() == 40 && part.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .map(str::to_owned)
    };
    field("commit")
        .or_else(|| field("integrity"))
        .map(str::to_owned)
        .or_else(|| commit_of(field("tarball").unwrap_or(&package.reference)))
}

fn linked_directory(link: &pnpm::Link) -> String {
    if dx_path::is_absolute(&link.path) {
        return link.path.clone();
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in link.importer.split('/').chain(link.path.split('/')) {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                let _parent = parts.pop();
            }
            _ => parts.push(part),
        }
    }
    if parts.is_empty() {
        return ".".to_owned();
    }
    parts.join("/")
}

fn locked_pnpm(text: &str) -> Result<(Vec<pnpm::Package>, Vec<pnpm::Link>), DxError> {
    let lock =
        pnpm::lock(text).map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    let (mut packages, links) =
        lock.map_or_else(Default::default, |found| (found.packages, found.links));
    packages.sort();
    packages.dedup();
    Ok((packages, links))
}

#[inline]
pub fn pnpm_packages(text: &str) -> Result<Vec<pnpm::Package>, DxError> {
    let (mut packages, _) = locked_pnpm(text)?;
    packages.retain(|package| !matches!(pnpm_source(package), PackageSource::Directory(_)));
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
#[must_use]
pub fn configured_npm_sources(name: &str, registries: &[NpmRegistry]) -> Vec<PackageSource> {
    let of_scope = |scope: Option<&str>| -> Vec<PackageSource> {
        registries
            .iter()
            .filter(|registry| registry.scope.as_deref() == scope)
            .map(|registry| registry_source(&registry.url, &[NPMJS]))
            .collect()
    };
    let scope = name.split_once('/').map(|(scope, _)| scope);
    let mut sources = of_scope(scope);
    if sources.is_empty() {
        sources = of_scope(None);
    }
    if sources.is_empty() {
        sources.push(PackageSource::Registry);
    }
    sources
}

#[inline]
pub fn parse_pnpm_lock(
    text: &str,
    registries: &[NpmRegistry],
) -> Result<Vec<LockedPackage>, DxError> {
    let (packages, links) = locked_pnpm(text)?;
    let mut out = Vec::new();
    for package in packages {
        let is_named = package.resolution.contains_key("tarball");
        let sources = match pnpm_source(&package) {
            PackageSource::Registry if !is_named => {
                configured_npm_sources(&package.name, registries)
            }
            source => vec![source],
        };
        let version = package.version.as_deref().unwrap_or_default();
        for source in sources {
            out.push(LockedPackage {
                revision: pnpm_revision(&package),
                source,
                ..LockedPackage::new("npm", package.name.as_str(), version)
            });
        }
    }
    out.extend(links.iter().map(|link| LockedPackage {
        source: PackageSource::Directory(linked_directory(link)),
        ..LockedPackage::new("npm", link.name.as_str(), "")
    }));
    locks::sort_unique(&mut out);
    Ok(out)
}
