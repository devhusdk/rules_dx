use crate::locks::{LicensedPackage, has_cached_license_file, read_cached_member};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use dx_lockfiles::npm_registries::NpmRegistry;
use dx_lockfiles::pnpm;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::PathBuf;

const MANIFEST_BYTES: u64 = 1 << 20;

const NPMJS: &str = "https://registry.npmjs.org";

pub type RegistryManifests<'fetch> = dyn Fn(&[String]) -> Vec<Option<Vec<u8>>> + 'fetch;

#[derive(Debug)]
pub struct NpmLock {
    pub registries: Vec<NpmRegistry>,
    pub text: String,
}

fn declared_license(manifest: &[u8]) -> Option<String> {
    let manifest: Value = serde_json::from_slice(manifest).ok()?;
    let id = |found: &Value| {
        found
            .as_str()
            .or_else(|| found.get("type").and_then(Value::as_str))
            .map(str::trim)
            .filter(|license| !license.is_empty() && !license.starts_with("SEE LICENSE IN"))
            .map(str::to_owned)
    };
    if let Some(license) = manifest.get("license") {
        return id(license);
    }
    let listed = manifest.get("licenses")?.as_array()?;
    let found: Vec<String> = listed.iter().map(id).collect::<Option<_>>()?;
    (!found.is_empty()).then(|| found.join(" OR "))
}

fn cache_key(integrity: &str) -> Option<(&str, String)> {
    let (algorithm, digest) = integrity.split_whitespace().next()?.split_once('-')?;
    let digest = STANDARD.decode(digest).ok()?;
    let mut checksum = String::with_capacity(digest.len() * 2);
    for byte in digest {
        write!(checksum, "{byte:02x}").ok()?;
    }
    Some((algorithm, checksum))
}

fn cached_license(caches: &[PathBuf], integrity: &str) -> Option<String> {
    let (algorithm, checksum) = cache_key(integrity)?;
    caches.iter().find_map(|cache| {
        read_cached_member(
            cache,
            (algorithm, &checksum),
            dx_archive::Format::TarGz,
            |entry| {
                entry
                    .split_once('/')
                    .is_some_and(|(_, rest)| rest == "package.json")
            },
            |body| {
                let mut manifest = Vec::new();
                let _read = body.take(MANIFEST_BYTES).read_to_end(&mut manifest)?;
                Ok(declared_license(&manifest))
            },
        )
    })
}

#[must_use]
#[inline]
pub fn npm_packages_with_text(locks: &[NpmLock], caches: &[PathBuf]) -> BTreeSet<(String, String)> {
    locked(locks)
        .into_iter()
        .filter(|(_, (package, _))| {
            package
                .resolution
                .get("integrity")
                .and_then(|integrity| cache_key(integrity))
                .is_some_and(|(algorithm, checksum)| {
                    has_cached_license_file(
                        caches,
                        (algorithm, &checksum),
                        dx_archive::Format::TarGz,
                    )
                })
        })
        .map(|(key, _)| key)
        .collect()
}

type Locked<'lock> = BTreeMap<(String, String), (pnpm::Package, &'lock [NpmRegistry])>;

fn locked(locks: &[NpmLock]) -> Locked<'_> {
    let mut packages = Locked::new();
    for lock in locks {
        let Ok(found) = crate::locks::pnpm_packages(&lock.text) else {
            continue;
        };
        for package in found {
            let version = package.version.clone().unwrap_or_default();
            let _first = packages
                .entry((package.name.clone(), version))
                .or_insert((package, &lock.registries));
        }
    }
    packages
}

fn manifest_address(registries: &[NpmRegistry], name: &str, version: &str) -> String {
    let of_scope = |scope: Option<&str>| {
        registries
            .iter()
            .rev()
            .find(|registry| registry.scope.as_deref() == scope)
    };
    let scope = name.split_once('/').map(|(scope, _)| scope);
    let base = of_scope(scope)
        .or_else(|| of_scope(None))
        .map_or(NPMJS, |registry| registry.url.as_str());
    format!("{}/{name}/{version}", base.trim_end_matches('/'))
}

#[must_use]
#[inline]
pub fn fill_npm_licenses(
    licensed: &mut [LicensedPackage],
    locks: &[NpmLock],
    caches: &[PathBuf],
    manifests: Option<&RegistryManifests<'_>>,
) -> Vec<String> {
    let packages = locked(locks);
    let mut remote = Vec::new();
    for entry in licensed
        .iter_mut()
        .filter(|entry| entry.license == "UNKNOWN")
    {
        let Some((package, registries)) =
            packages.get(&(entry.name.clone(), entry.version.clone()))
        else {
            continue;
        };
        if let Some(license) = package
            .resolution
            .get("integrity")
            .and_then(|integrity| cached_license(caches, integrity))
        {
            entry.license = license;
            continue;
        }
        if !package.is_from_registry() || package.resolution.contains_key("tarball") {
            continue;
        }
        let address = manifest_address(registries, &entry.name, &entry.version);
        remote.push((entry, address));
    }
    fill_from_registry(remote, manifests, declared_license)
}

pub(crate) fn fill_from_registry(
    remote: Vec<(&mut LicensedPackage, String)>,
    manifests: Option<&RegistryManifests<'_>>,
    license_of: impl Fn(&[u8]) -> Option<String>,
) -> Vec<String> {
    let (entries, addresses): (Vec<_>, Vec<_>) = remote.into_iter().unzip();
    let bodies = manifests.map_or_else(|| vec![None; addresses.len()], |fetch| fetch(&addresses));
    let mut unread = BTreeSet::new();
    for (entry, body) in entries.into_iter().zip(bodies) {
        match body {
            Some(body) => {
                if let Some(license) = license_of(&body) {
                    entry.license = license;
                }
            }
            None => {
                let _new = unread.insert(format!("{}@{}", entry.name, entry.version));
            }
        }
    }
    unread.into_iter().collect()
}

#[cfg(test)]
#[path = "locks_npm_licenses_tests.rs"]
mod tests;
