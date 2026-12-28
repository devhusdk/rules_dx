use crate::locks::sort_unique;
use crate::registry::{all_sources, download_source};
use crate::terraform_provider;
use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_lockfiles::hub;

const HEX: &str = "https://repo.hex.pm";
const NUGET: &str = "https://api.nuget.org";

#[inline]
pub fn parse_dx_lock(set: &str, text: &str) -> Result<Vec<LockedPackage>, DxError> {
    locked(set, text, |_| vec![PackageSource::Registry])
}

#[inline]
pub fn parse_hex_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    locked("hex", text, |package| {
        archive_sources(package, HEX)
            .into_iter()
            .map(|source| match source {
                PackageSource::PrivateRegistry(url) if is_commit_archive(&url) => {
                    PackageSource::Git(url)
                }
                other => other,
            })
            .collect()
    })
}

fn is_commit_archive(url: &str) -> bool {
    url.starts_with("https://github.com/") && url.contains("/archive/")
}

#[inline]
pub fn parse_nuget_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    locked("nuget", text, |package| archive_sources(package, NUGET))
}

#[inline]
pub fn parse_terraform_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    locked("terraform", text, |package| {
        vec![match terraform_provider::private_host(&package.name) {
            Some(host) => PackageSource::PrivateRegistry(host.to_owned()),
            None => PackageSource::Registry,
        }]
    })
}

fn archive_sources(package: &hub::Package, public: &str) -> Vec<PackageSource> {
    all_sources(
        package
            .urls
            .iter()
            .map(|url| download_source(url, &[public])),
    )
}

fn locked(
    set: &str,
    text: &str,
    sources: fn(&hub::Package) -> Vec<PackageSource>,
) -> Result<Vec<LockedPackage>, DxError> {
    let packages = hub::packages(text)
        .map_err(|error| DxError::failure(format!("invalid {set} lock: {error}")))?;
    let mut out = Vec::new();
    for package in packages {
        for source in sources(&package) {
            out.push(LockedPackage {
                source,
                ..LockedPackage::new(set, package.name.as_str(), package.version.as_str())
            });
        }
    }
    sort_unique(&mut out);
    Ok(out)
}
