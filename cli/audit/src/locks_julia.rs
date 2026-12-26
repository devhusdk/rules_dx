use crate::locks;
use crate::registry::{all_sources, registry_source};
use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_lockfiles::julia::{self, Package, Release};

const GENERAL: [&str; 2] = [
    "https://github.com/JuliaRegistries/General",
    "https://github.com/JuliaRegistries/General.git",
];

#[inline]
pub fn parse_julia_manifest(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let packages = julia::packages(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    let mut out = Vec::new();
    for package in packages {
        let version = match package.release {
            Release::Stdlib => continue,
            Release::Version(ref version) => version.as_str(),
            Release::Git | Release::Path => "",
        };
        for source in sources(&package) {
            out.push(LockedPackage {
                revision: package.revision.clone(),
                source,
                ..LockedPackage::new("julia", package.name.as_str(), version)
            });
        }
    }
    locks::sort_unique(&mut out);
    Ok(out)
}

fn sources(package: &Package) -> Vec<PackageSource> {
    if let Some(ref path) = package.path {
        return vec![PackageSource::Directory(path.clone())];
    }
    if package.release == Release::Git || package.repository.is_some() {
        let url = package.repository.clone().unwrap_or_default();
        return vec![PackageSource::Git(url)];
    }
    let ships_with_julia = package.revision.is_none();
    if ships_with_julia {
        return vec![PackageSource::Registry];
    }
    all_sources(package.registries.iter().map(|url| {
        url.as_ref().map_or(PackageSource::UnnamedRegistry, |url| {
            registry_source(url, &GENERAL)
        })
    }))
}
