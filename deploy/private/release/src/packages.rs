use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dx_audit::license_policy::{LicenseInventory, load_licenses};
use dx_audit::locks::first_inventory_match;
use dx_audit::vuln::LockedPackage;
use dx_sbom::{NOASSERTION, license_error, purl_package};
use serde::Deserialize;

use crate::{SbomEntry, SbomError, path_io};

const LICENSE_ATTRIBUTE: &str = "build.bazel.attribute.license";

const UNLABELED_COMMENT: &str = "No package metadata.";

const FAMILIES_BY_PURL_TYPE: [(&str, &str); 5] = [
    ("gem", "ruby"),
    ("golang", "go"),
    ("hackage", "cabal"),
    ("pypi", "uv"),
    ("swift", "swiftpm"),
];

#[derive(Clone, Copy, Debug)]
pub struct PackageList<'a> {
    pub list: &'a Path,
    pub licenses: Option<&'a Path>,
}

#[derive(Deserialize)]
struct Metadata {
    purl: String,
    #[serde(default)]
    attributes: BTreeMap<String, PathBuf>,
}

#[derive(Deserialize)]
struct License {
    kind: LicenseKind,
}

#[derive(Deserialize)]
struct LicenseKind {
    identifier: String,
}

pub(crate) fn read_packages(packages: PackageList<'_>) -> Result<Vec<SbomEntry>, SbomError> {
    let PackageList {
        list,
        licenses: inventory_file,
    } = packages;
    let inventory = match inventory_file {
        Some(path) => read_inventory(path)?,
        None => Vec::new(),
    };
    let text = path_io::read_to_string(list)?;
    let mut labeled: BTreeMap<String, (SbomEntry, Vec<String>)> = BTreeMap::new();
    let mut unlabeled = Vec::new();
    for line in text.lines() {
        match line.split_once(' ') {
            Some(("metadata", path)) => {
                let metadata: Metadata = read_json(Path::new(path))?;
                let license = match metadata.attributes.get(LICENSE_ATTRIBUTE) {
                    Some(file) => Some(read_json::<License>(file)?.kind.identifier),
                    None => None,
                };
                let package = purl_package(&metadata.purl).ok_or_else(|| SbomError::Metadata {
                    path: PathBuf::from(path),
                    reason: format!("'{}' is not a package URL", metadata.purl),
                })?;
                let family = family(&metadata.purl);
                let locked = LockedPackage::new(family, &package.name, &package.version);
                let license = match first_inventory_match(&locked, &inventory) {
                    Some(entry) => Some(entry.license.clone()),
                    None if family == "cargo" => {
                        license.map(|expression| slashes_as_or(&expression))
                    }
                    None => license,
                };
                let (_, licenses) = labeled.entry(metadata.purl.clone()).or_insert_with(|| {
                    let entry = SbomEntry {
                        checksums: package.checksums,
                        comment: String::new(),
                        license: String::new(),
                        locator: metadata.purl,
                        package: package.name,
                        version: package.version,
                    };
                    (entry, Vec::new())
                });
                licenses.extend(license);
            }
            Some(("unlabeled", name)) => unlabeled.push(SbomEntry {
                checksums: Vec::new(),
                comment: UNLABELED_COMMENT.to_owned(),
                license: NOASSERTION.to_owned(),
                locator: String::new(),
                package: name.to_owned(),
                version: String::new(),
            }),
            _ => {
                return Err(SbomError::PackageList {
                    path: list.to_path_buf(),
                    line: line.to_owned(),
                });
            }
        }
    }
    Ok(labeled
        .into_values()
        .map(|(entry, licenses)| SbomEntry {
            license: declared_license(licenses),
            ..entry
        })
        .chain(unlabeled)
        .collect())
}

fn read_inventory(path: &Path) -> Result<Vec<LicenseInventory>, SbomError> {
    let text = path_io::read_to_string(path)?;
    let policy = load_licenses(Some(&text)).map_err(|problem| SbomError::Licenses {
        path: path.to_path_buf(),
        reason: problem.to_string(),
    })?;
    Ok(policy.inventory)
}

fn family(purl: &str) -> &str {
    let kind = purl
        .strip_prefix("pkg:")
        .and_then(|rest| rest.split_once('/'))
        .map_or("", |(kind, _)| kind);
    FAMILIES_BY_PURL_TYPE
        .iter()
        .find_map(|&(purl_type, family)| (purl_type == kind).then_some(family))
        .unwrap_or(kind)
}

fn slashes_as_or(license: &str) -> String {
    license
        .split('/')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" OR ")
}

fn read_json<T>(path: &Path) -> Result<T, SbomError>
where
    T: serde::de::DeserializeOwned,
{
    serde_json::from_str(&path_io::read_to_string(path)?).map_err(|source| SbomError::Metadata {
        path: path.to_path_buf(),
        reason: source.to_string(),
    })
}

fn declared_license(mut licenses: Vec<String>) -> String {
    licenses.sort();
    licenses.dedup();
    let expression = match licenses.as_slice() {
        [one] => one.clone(),
        many => many
            .iter()
            .map(|license| {
                if license.contains(' ') {
                    format!("({license})")
                } else {
                    license.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" AND "),
    };
    if expression.is_empty() || license_error("license", &expression).is_some() {
        NOASSERTION.to_owned()
    } else {
        expression
    }
}
