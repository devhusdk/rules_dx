use crate::license_policy;
use crate::vuln;
use crate::vuln::LockedPackage;
use std::fs::File;
use std::io;
use std::io::Read as _;
use std::path::PathBuf;

const CRATE_LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 16,
    max_entry_bytes: 512 << 20,
    max_total_bytes: 1 << 30,
};

const MANIFEST_BYTES: u64 = 1 << 20;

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
        let archive = cache
            .join("content_addressable")
            .join("sha256")
            .join(checksum)
            .join("file");
        let file = File::open(archive).ok()?;
        let mut license = None;
        let _stopped = dx_archive::visit(
            file,
            dx_archive::Format::TarGz,
            CRATE_LIMITS,
            |entry, kind, body| {
                if kind != dx_archive::EntryKind::File || entry != member {
                    return Ok(());
                }
                let mut text = String::new();
                let _read = body.take(MANIFEST_BYTES).read_to_string(&mut text)?;
                license = cargo_manifest_license(&text);
                Err(io::Error::other("manifest read"))
            },
        );
        license
    })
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
