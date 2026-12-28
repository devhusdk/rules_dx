use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dx_sbom::{NOASSERTION, license_error, purl_package};
use serde::Deserialize;

use crate::{SbomEntry, SbomError, path_io};

const LICENSE_ATTRIBUTE: &str = "build.bazel.attribute.license";

const UNLABELED_COMMENT: &str = "No package metadata.";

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

pub(crate) fn read_packages(list: &Path) -> Result<Vec<SbomEntry>, SbomError> {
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
