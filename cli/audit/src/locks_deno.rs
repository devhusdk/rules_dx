use crate::locks::{configured_npm_sources, sort_unique};
use crate::registry::download_source;
use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lockfiles::deno;
use dx_lockfiles::npm_registries::NpmRegistry;

const NPMJS: &str = "https://registry.npmjs.org";

#[inline]
pub fn parse_deno_lock(
    text: &str,
    registries: &[NpmRegistry],
) -> Result<Vec<LockedPackage>, DxError> {
    let mut packages = Vec::new();
    for package in read_deno_lock(text)?.npm {
        let sources = match package.tarball {
            Some(ref url) => vec![download_source(url, &[NPMJS])],
            None => configured_npm_sources(&package.name, registries),
        };
        packages.extend(sources.into_iter().map(|source| LockedPackage {
            revision: package.integrity.clone(),
            source,
            ..LockedPackage::new("npm", package.name.as_str(), package.version.as_str())
        }));
    }
    sort_unique(&mut packages);
    Ok(packages)
}

#[inline]
pub fn read_deno_lock(text: &str) -> Result<deno::Lock, DxError> {
    deno::lock(text).map_err(|error| DxError::failure(format!("invalid lock: {error}")))
}
