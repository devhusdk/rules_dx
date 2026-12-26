use crate::registry::registry_source;
use crate::vuln;
use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_lockfiles::paket::{self, Entry};

const NUGET_ORG: [&str; 3] = [
    "https://api.nuget.org/v3/index.json",
    "https://nuget.org/api/v2",
    "https://www.nuget.org/api/v2",
];

#[inline]
pub fn parse_paket_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let entries = paket::entries(input)
        .map_err(|error| DxError::failure(format!("invalid paket.lock: {error}")))?;
    let mut out = Vec::new();
    let (mut section, mut origin) = ("", "");
    for (_, entry) in entries {
        let (source, name, version, revision) = match entry {
            Entry::Dependency(_) | Entry::Files(_) | Entry::Group(_) => continue,
            Entry::Remote(kind, remote) => {
                (section, origin) = (kind, remote);
                continue;
            }
            Entry::File(name, path) if section == "HTTP" => (
                PackageSource::Url(path.map_or_else(
                    || origin.to_owned(),
                    |path| {
                        format!(
                            "{}/{}",
                            origin.trim_end_matches('/'),
                            path.trim_start_matches('/')
                        )
                    },
                )),
                name.to_owned(),
                "",
                None,
            ),
            Entry::File(_, commit) => {
                let host = if section == "GIST" {
                    "gist.github.com"
                } else {
                    "github.com"
                };
                (
                    PackageSource::Git(format!("https://{host}/{origin}")),
                    origin.to_owned(),
                    "",
                    commit.map(str::to_owned),
                )
            }
            Entry::Git(name, version) => {
                let source = PackageSource::Git(origin.to_owned());
                let name = if name == origin {
                    source.without_query().address()
                } else {
                    name.to_owned()
                };
                (source, name, version, Some(version.to_owned()))
            }
            Entry::Package(name, version) => (
                registry_source(origin, &NUGET_ORG),
                name.to_owned(),
                version,
                None,
            ),
        };
        out.push(LockedPackage {
            revision,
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
            package.revision.clone(),
        )
    });
    out.dedup_by(|later, earlier| {
        earlier.source == later.source
            && earlier.version == later.version
            && earlier.revision == later.revision
            && vuln::package_identity("nuget", &earlier.name)
                == vuln::package_identity("nuget", &later.name)
    });
    Ok(out)
}
