use crate::license_policy;
use crate::locks::RegistryManifest;
use crate::vuln;
use crate::vuln::LockedPackage;
use dx_lockfiles::gemfile_lock;
use flate2::read::GzDecoder;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io;
use std::io::Read as _;
use std::path::{Path, PathBuf};

pub(crate) const CRATE_LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 16,
    max_entry_bytes: 512 << 20,
    max_total_bytes: 1 << 30,
};

pub(crate) const MANIFEST_BYTES: u64 = 1 << 20;

const LICENSE_FILES: [&str; 5] = ["LICENSE", "LICENCE", "COPYING", "UNLICENSE", "MIT-LICENSE"];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LicensedPackage {
    pub license: String,
    pub name: String,
    pub set: String,
    pub version: String,
}

#[must_use]
#[inline]
pub fn cargo_cached_license(
    caches: &[PathBuf],
    checksum: &str,
    name: &str,
    version: &str,
) -> Option<String> {
    let member = format!("{name}-{version}/Cargo.toml");
    caches.iter().find_map(|cache| {
        read_cached_member(
            cache,
            ("sha256", checksum),
            dx_archive::Format::TarGz,
            |entry| entry == member,
            |body| {
                let mut text = String::new();
                let _read = body.take(MANIFEST_BYTES).read_to_string(&mut text)?;
                Ok(cargo_manifest_license(&text))
            },
        )
    })
}

pub(crate) fn is_license_file(path: &str) -> bool {
    !path.contains('/')
        && LICENSE_FILES.iter().any(|prefix| {
            path.get(..prefix.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        })
}

pub(crate) fn has_cached_license_file(
    caches: &[PathBuf],
    checksum: (&str, &str),
    format: dx_archive::Format,
) -> bool {
    caches.iter().any(|cache| {
        read_cached_member(
            cache,
            checksum,
            format,
            |entry| {
                entry
                    .split_once('/')
                    .is_some_and(|(_, path)| is_license_file(path))
            },
            |_| Ok(Some(String::new())),
        )
        .is_some()
    })
}

#[must_use]
#[inline]
pub fn cargo_cached_text(caches: &[PathBuf], checksum: &str) -> bool {
    has_cached_license_file(caches, ("sha256", checksum), dx_archive::Format::TarGz)
}

#[derive(serde::Deserialize)]
struct Gemspec {
    #[serde(default)]
    licenses: Vec<Option<String>>,
}

#[must_use]
#[inline]
pub fn gem_cached_license(caches: &[PathBuf], checksum: &str) -> Option<String> {
    caches.iter().find_map(|cache| {
        read_cached_member(
            cache,
            ("sha256", checksum),
            dx_archive::Format::Tar,
            |entry| entry == "metadata.gz",
            |body| {
                let mut text = String::new();
                let _read = GzDecoder::new(body)
                    .take(MANIFEST_BYTES)
                    .read_to_string(&mut text)?;
                Ok(gemspec_license(&text))
            },
        )
    })
}

#[must_use]
#[inline]
pub fn fill_gem_licenses(
    licensed: &mut [LicensedPackage],
    locks: &[(String, String)],
    caches: &[PathBuf],
    manifest: Option<&RegistryManifest<'_>>,
) -> Vec<String> {
    let mut gems: BTreeMap<(&str, &str), LockedGem<'_>> = BTreeMap::new();
    for (_, text) in locks {
        let Ok(lock) = gemfile_lock::parse(text) else {
            continue;
        };
        for gem in lock.gems {
            let (version, _) = gemfile_lock::split_platform(gem.version);
            let locked = gems.entry((gem.name, version)).or_default();
            locked.checksums.extend(gem.sha256);
            if gem.section == "GEM" {
                locked.remotes.extend(gem.remotes);
            }
        }
    }
    let mut unread = BTreeSet::new();
    for entry in licensed
        .iter_mut()
        .filter(|entry| entry.license == "UNKNOWN")
    {
        let Some(locked) = gems.get(&(entry.name.as_str(), entry.version.as_str())) else {
            continue;
        };
        if let Some(license) = locked
            .checksums
            .iter()
            .find_map(|checksum| gem_cached_license(caches, checksum))
        {
            entry.license = license;
            continue;
        }
        let Some(remote) = locked.remotes.first() else {
            continue;
        };
        let address = format!(
            "{}/api/v2/rubygems/{}/versions/{}.json",
            remote.trim_end_matches('/'),
            entry.name,
            entry.version
        );
        match manifest.and_then(|fetch| fetch(&address)) {
            Some(body) => {
                if let Some(license) = gemspec_license(&String::from_utf8_lossy(&body)) {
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

#[derive(Default)]
struct LockedGem<'lock> {
    checksums: BTreeSet<&'lock str>,
    remotes: Vec<&'lock str>,
}

fn gemspec_license(yaml: &str) -> Option<String> {
    let spec: Gemspec = yaml_serde::from_str(yaml).ok()?;
    let licenses: Vec<String> = spec
        .licenses
        .into_iter()
        .flatten()
        .map(|license| license.trim().to_owned())
        .filter(|license| !license.is_empty())
        .collect();
    (!licenses.is_empty()).then(|| licenses.join(" OR "))
}

pub(crate) fn read_cached_member(
    cache: &Path,
    (algorithm, checksum): (&str, &str),
    format: dx_archive::Format,
    is_member: impl Fn(&str) -> bool,
    read: impl Fn(&mut dyn io::Read) -> io::Result<Option<String>>,
) -> Option<String> {
    let archive = cache
        .join("content_addressable")
        .join(algorithm)
        .join(checksum)
        .join("file");
    let file = File::open(archive).ok()?;
    let mut found = None;
    let _stopped = dx_archive::visit(file, format, CRATE_LIMITS, |entry, kind, body| {
        if kind != dx_archive::EntryKind::File || !is_member(entry) {
            return Ok(());
        }
        found = read(body)?;
        Err(io::Error::other("member read"))
    });
    found
}

#[must_use]
#[inline]
pub fn cargo_env_license(env: &str) -> Option<((String, String), String)> {
    let field = |key: &str| {
        env.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let name = field("CARGO_PKG_NAME")?;
    let version = field("CARGO_PKG_VERSION")?;
    let license = field("CARGO_PKG_LICENSE")?;
    Some(((name.to_owned(), version.to_owned()), license.to_owned()))
}

#[must_use]
#[inline]
pub fn cargo_manifest_license(cargo_toml: &str) -> Option<String> {
    let table: toml::Table = toml::from_str(cargo_toml).ok()?;
    let license = table.get("package")?.get("license")?.as_str()?.trim();
    (!license.is_empty()).then(|| license.to_owned())
}

#[must_use]
#[inline]
pub fn inventory_licenses(
    packages: &[LockedPackage],
    inventory: &[license_policy::LicenseInventory],
    set: &str,
) -> Vec<LicensedPackage> {
    packages
        .iter()
        .map(|package| {
            let mut license = package
                .license
                .clone()
                .unwrap_or_else(|| "UNKNOWN".to_owned());
            for entry in inventory {
                if entry.family != set || !vuln::same_package(set, &entry.package, &package.name) {
                    continue;
                }
                if vuln::version_affected(set, &entry.versions, &package.version) {
                    license.clone_from(&entry.license);
                    break;
                }
            }
            LicensedPackage {
                license,
                name: package.name.clone(),
                set: set.to_owned(),
                version: package.version.clone(),
            }
        })
        .collect()
}

#[must_use]
#[inline]
pub fn inventory_text_present(
    package: &LockedPackage,
    inventory: &[license_policy::LicenseInventory],
) -> bool {
    match first_inventory_match(package, inventory) {
        Some(entry) => entry.text_present || !entry.texts.is_empty(),
        None => false,
    }
}

#[must_use]
#[inline]
pub fn first_inventory_match<'a>(
    package: &LockedPackage,
    inventory: &'a [license_policy::LicenseInventory],
) -> Option<&'a license_policy::LicenseInventory> {
    inventory.iter().find(|entry| {
        entry.family == package.set
            && vuln::same_package(&package.set, &entry.package, &package.name)
            && vuln::version_affected(&package.set, &entry.versions, &package.version)
    })
}
