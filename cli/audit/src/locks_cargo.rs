use crate::locks::{self, strip_bom};
use crate::registry::registry_source;
use crate::vuln::{LockedPackage, PackageSource};
use alloc::collections::BTreeSet;
use dx_error::DxError;
use dx_lockfiles::cargo::{self, Source};

const CRATES_IO: [&str; 2] = [
    "https://github.com/rust-lang/crates.io-index",
    "https://index.crates.io",
];

const DEFAULT_REGISTRY: &str = "crates-io";

#[inline]
pub fn cargo_config(text: &str) -> Result<toml::Table, DxError> {
    toml::from_str(strip_bom(text)).map_err(|error| DxError::failure(error.to_string()))
}

#[inline]
#[must_use]
pub fn configured_crate_source(nearest_first: &[toml::Table]) -> PackageSource {
    let setting = |table: &str, name: &str, key: &str| {
        nearest_first
            .iter()
            .find_map(|config| config.get(table)?.get(name)?.get(key)?.as_str())
    };
    let default = nearest_first
        .iter()
        .find_map(|config| config.get("registry")?.get("default")?.as_str());
    let mut name = default.unwrap_or(DEFAULT_REGISTRY);
    let mut seen = BTreeSet::new();
    while let Some(replacement) = setting("source", name, "replace-with") {
        if !seen.insert(name) {
            return PackageSource::UnnamedRegistry;
        }
        name = replacement;
    }
    if name == DEFAULT_REGISTRY {
        return PackageSource::Registry;
    }
    let index =
        setting("registries", name, "index").or_else(|| setting("source", name, "registry"));
    if let Some(url) = index {
        let plain = url
            .strip_prefix("sparse+")
            .or_else(|| url.strip_prefix("registry+"))
            .unwrap_or(url);
        return registry_source(plain, &CRATES_IO);
    }
    let folder =
        setting("source", name, "directory").or_else(|| setting("source", name, "local-registry"));
    folder.map_or(PackageSource::UnnamedRegistry, |path| {
        PackageSource::Directory(path.to_owned())
    })
}

#[inline]
pub fn parse_cargo_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let packages = cargo::packages(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    if packages.is_empty() {
        return Err(DxError::failure("invalid lock: missing [[package]]"));
    }
    let mut out: Vec<LockedPackage> = packages
        .into_iter()
        .filter_map(|package| {
            let source = match package.source? {
                Source::Git(url) => PackageSource::Git(url),
                Source::Path => return None,
                Source::Registry(url) => registry_source(&url, &CRATES_IO),
            };
            Some(LockedPackage {
                revision: package.revision,
                source,
                ..LockedPackage::new("cargo", package.name, package.version)
            })
        })
        .collect();
    locks::sort_unique(&mut out);
    Ok(out)
}
