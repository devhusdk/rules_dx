use crate::vuln;
use crate::vuln::{LockedPackage, PackageSource, bare_url};
use dx_error::DxError;
use dx_lockfiles::paket::{self, Entry};

#[inline]
pub fn parse_paket_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let entries = paket::entries(input)
        .map_err(|error| DxError::failure(format!("invalid paket.lock: {error}")))?;
    let mut out = Vec::new();
    let mut origin = "";
    for (_, entry) in entries {
        let (source, name, version) = match entry {
            Entry::Dependency(_) | Entry::Files(_) | Entry::Group(_) => continue,
            Entry::Remote(section, remote) => {
                origin = remote;
                let Some(source) = file_source(section, remote) else {
                    continue;
                };
                (source, bare_url(remote), "")
            }
            Entry::Git(name, version) => (
                PackageSource::Git(origin.to_owned()),
                bare_url(name),
                version,
            ),
            Entry::Package(name, version) => (PackageSource::Registry, name.to_owned(), version),
        };
        out.push(LockedPackage {
            source,
            ..LockedPackage::new("nuget", name, version)
        });
    }
    out.sort_by_cached_key(|package| {
        (
            vuln::package_identity("nuget", &package.name),
            package.name.clone(),
            package.version.clone(),
            package.source.clone(),
        )
    });
    out.dedup_by(|later, earlier| {
        earlier.source == later.source
            && earlier.version == later.version
            && vuln::package_identity("nuget", &earlier.name)
                == vuln::package_identity("nuget", &later.name)
    });
    Ok(out)
}

fn file_source(section: &str, remote: &str) -> Option<PackageSource> {
    match section {
        "GIST" => Some(PackageSource::Git(format!(
            "https://gist.github.com/{remote}"
        ))),
        "GITHUB" => Some(PackageSource::Git(format!("https://github.com/{remote}"))),
        "HTTP" => Some(PackageSource::Url(remote.to_owned())),
        _ => None,
    }
}
