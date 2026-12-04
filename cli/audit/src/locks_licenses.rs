use super::locks_npm::package_lock_identity;
use crate::vuln::LockedPackage;
use crate::license_policy;
use crate::vuln;
use alloc::collections::BTreeMap;

#[derive(Clone, Debug, Eq, PartialEq)]
/// The licensed package type.
pub struct LicensedPackage {
    /// The name.
    pub name: String,
    /// The version.
    pub version: String,
    /// The set.
    pub set: String,
    /// The license.
    pub license: String,
}

#[must_use]
/// Cargo licenses.
#[inline]
pub fn cargo_licenses(cargo_bazel_text: &str, packages: &[LockedPackage]) -> Vec<LicensedPackage> {
    let value: serde_json::Value = match serde_json::from_str(cargo_bazel_text) {
        Ok(value) => value,
        Err(_) => {
            return packages
                .iter()
                .filter(|package| package.set == "cargo")
                .map(|package| LicensedPackage {
                    name: package.name.clone(),
                    version: package.version.clone(),
                    set: package.set.clone(),
                    license: "UNKNOWN".to_owned(),
                })
                .collect();
        }
    };
    let mut by_name_version = BTreeMap::new();
    for key in ["crates", "packages"] {
        if let Some(packages_map) = value.get(key).and_then(|json| json.as_object()) {
            for (lock_key, detail) in packages_map {
                let license = detail
                    .get("license")
                    .and_then(|json| json.as_str())
                    .unwrap_or("UNKNOWN")
                    .trim();
                let license_checked = if license.is_empty() {
                    "UNKNOWN"
                } else {
                    license
                };
                by_name_version.extend([(lock_key.clone(), license_checked.to_owned())]);
            }
        }
    }
    packages
        .iter()
        .filter(|package| package.set == "cargo")
        .map(|package| {
            let key = format!("{} {}", package.name, package.version);
            let license = by_name_version
                .get(&key)
                .cloned()
                .unwrap_or_else(|| "UNKNOWN".to_owned());
            LicensedPackage {
                name: package.name.clone(),
                version: package.version.clone(),
                set: package.set.clone(),
                license,
            }
        })
        .collect()
}

#[must_use]
/// Cargo manifest license.
#[inline]
pub fn cargo_manifest_license(cargo_toml: &str) -> Option<String> {
    let table: toml::Table = toml::from_str(cargo_toml).ok()?;
    let license = table.get("package")?.get("license")?.as_str()?.trim();
    (!license.is_empty()).then(|| license.to_owned())
}

#[must_use]
/// Unknown licenses.
#[inline]
pub fn unknown_licenses(packages: &[LockedPackage], set: &str) -> Vec<LicensedPackage> {
    packages
        .iter()
        .filter(|package| package.set == set)
        .map(|package| LicensedPackage {
            name: package.name.clone(),
            version: package.version.clone(),
            set: package.set.clone(),
            license: "UNKNOWN".to_owned(),
        })
        .collect()
}

#[must_use]
/// Npm licenses.
#[inline]
pub fn npm_licenses(package_lock_text: &str, packages: &[LockedPackage]) -> Vec<LicensedPackage> {
    let mut by_name_version = BTreeMap::new();
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(package_lock_text)
        && let Some(object) = value.as_object()
        && let Some(detail_map) = object.get("packages").and_then(|json| json.as_object())
    {
        for (path, detail) in detail_map {
            let Some(detail_object) = detail.as_object() else {
                continue;
            };
            let Ok(Some(name)) = package_lock_identity(path, detail_object) else {
                continue;
            };
            let version = detail_object
                .get("version")
                .and_then(|json| json.as_str())
                .unwrap_or("")
                .trim();
            if version.is_empty() || version.starts_with("file:") || version.starts_with("link:") {
                continue;
            }
            let license = detail_object
                .get("license")
                .and_then(|json| json.as_str())
                .unwrap_or("UNKNOWN")
                .trim();
            let license_checked = if license.is_empty() {
                "UNKNOWN"
            } else {
                license
            };
            by_name_version.extend([((name, version.to_owned()), license_checked.to_owned())]);
        }
    }
    packages
        .iter()
        .filter(|package| package.set == "npm")
        .map(|package| {
            let license = by_name_version
                .get(&(package.name.clone(), package.version.clone()))
                .cloned()
                .unwrap_or_else(|| "UNKNOWN".to_owned());
            LicensedPackage {
                name: package.name.clone(),
                version: package.version.clone(),
                set: package.set.clone(),
                license,
            }
        })
        .collect()
}

#[must_use]
/// Inventory licenses.
#[inline]
pub fn inventory_licenses(
    packages: &[LockedPackage],
    inventory: &[license_policy::LicenseInventory],
    set: &str,
) -> Vec<LicensedPackage> {
    packages
        .iter()
        .filter(|package| package.set == set)
        .map(|package| {
            let mut license = "UNKNOWN".to_owned();
            for entry in inventory {
                if entry.set != set
                    || !vuln::same_package(set, &entry.package, &package.name)
                {
                    continue;
                }
                if vuln::version_affected(set, &entry.versions, &package.version) {
                    license.clone_from(&entry.license);
                    break;
                }
            }
            LicensedPackage {
                name: package.name.clone(),
                version: package.version.clone(),
                set: package.set.clone(),
                license,
            }
        })
        .collect()
}

#[must_use]
/// Inventory text present.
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
/// First inventory match.
#[inline]
pub fn first_inventory_match<'a>(
    package: &LockedPackage,
    inventory: &'a [license_policy::LicenseInventory],
) -> Option<&'a license_policy::LicenseInventory> {
    inventory.iter().find(|entry| {
        entry.set == package.set
            && vuln::same_package(&package.set, &entry.package, &package.name)
            && vuln::version_affected(&package.set, &entry.versions, &package.version)
    })
}
