//! Software bills of materials in the `CycloneDX` format.
extern crate alloc;

/// Cyclonedx.
pub mod cyclonedx;

#[cfg(test)]
mod tests;
use alloc::collections::BTreeSet;
use serde::{Deserialize, Serialize};

use std::fs;

use std::path::Path;

/// SPDX VERSION.
pub const SPDX_VERSION: &str = "SPDX-2.3";

/// DATA LICENSE.
pub const DATA_LICENSE: &str = "CC0-1.0";

/// DOCUMENT ID.
pub const DOCUMENT_ID: &str = "SPDXRef-DOCUMENT";

/// SHA256.
pub const SHA256: &str = "SHA256";

/// NOASSERTION.
pub const NOASSERTION: &str = "NOASSERTION";

/// NONE.
pub const NONE: &str = "NONE";

/// DESCRIBES.
pub const DESCRIBES: &str = "DESCRIBES";

/// CONTAINS.
pub const CONTAINS: &str = "CONTAINS";

/// CREATED.
pub const CREATED: &str = "1970-01-01T00:00:00Z";

/// `SpdxChecksum`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxChecksum {
    /// Algorithm.
    pub algorithm: String,
    /// Value.
    #[serde(rename = "checksumValue")]
    pub value: String,
}

/// `SpdxExternalRef`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxExternalRef {
    /// Category.
    #[serde(rename = "referenceCategory")]
    pub category: String,
    /// Locator.
    #[serde(rename = "referenceLocator")]
    pub locator: String,
    /// Ref type.
    #[serde(rename = "referenceType")]
    pub ref_type: String,
}

/// `SpdxFile`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxFile {
    /// Checksums.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checksums: Vec<SpdxChecksum>,
    /// Id.
    #[serde(rename = "SPDXID", default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// Name.
    #[serde(rename = "fileName", default)]
    pub name: String,
}

/// `SpdxRelationship`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxRelationship {
    #[serde(
        rename = "spdxElementId",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    /// From.
    pub from: String,
    #[serde(
        rename = "relationshipType",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    /// Rel type.
    pub rel_type: String,
    #[serde(
        rename = "relatedSpdxElement",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    /// To.
    pub to: String,
}

/// `SpdxCreationInfo`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxCreationInfo {
    /// Created.
    pub created: String,
    /// Creators.
    pub creators: Vec<String>,
}

/// `SpdxPackage`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxPackage {
    /// Checksums.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checksums: Vec<SpdxChecksum>,
    /// Comment.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    #[serde(
        default,
        rename = "copyrightText",
        skip_serializing_if = "String::is_empty"
    )]
    /// Copyright.
    pub copyright: String,
    #[serde(
        default,
        rename = "downloadLocation",
        skip_serializing_if = "String::is_empty"
    )]
    /// Download location.
    pub download_location: String,
    #[serde(
        default,
        rename = "externalRefs",
        skip_serializing_if = "Vec::is_empty"
    )]
    /// External refs.
    pub external_refs: Vec<SpdxExternalRef>,
    #[serde(
        default,
        rename = "filesAnalyzed",
        skip_serializing_if = "Option::is_none"
    )]
    /// Files analyzed.
    pub files_analyzed: Option<bool>,
    /// Id.
    #[serde(rename = "SPDXID", default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(
        default,
        rename = "licenseConcluded",
        skip_serializing_if = "String::is_empty"
    )]
    /// License concluded.
    pub license_concluded: String,
    #[serde(
        default,
        rename = "licenseDeclared",
        skip_serializing_if = "String::is_empty"
    )]
    /// License declared.
    pub license_declared: String,
    /// Name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Supplier.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub supplier: String,
    #[serde(
        default,
        rename = "versionInfo",
        skip_serializing_if = "String::is_empty"
    )]
    /// Version.
    pub version: String,
}

/// `SpdxDocument`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxDocument {
    #[serde(
        default,
        rename = "creationInfo",
        skip_serializing_if = "Option::is_none"
    )]
    /// Creation info.
    pub creation_info: Option<SpdxCreationInfo>,
    /// Data license.
    #[serde(rename = "dataLicense")]
    pub data_license: String,
    /// Files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<SpdxFile>,
    /// Id.
    #[serde(rename = "SPDXID", default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// Name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(
        default,
        rename = "documentNamespace",
        skip_serializing_if = "String::is_empty"
    )]
    /// Namespace.
    pub namespace: String,
    /// Packages.
    #[serde(default)]
    pub packages: Vec<SpdxPackage>,
    /// Relationships.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relationships: Vec<SpdxRelationship>,
    /// Version.
    #[serde(rename = "spdxVersion")]
    pub version: String,
}

/// Document.
pub type Document = SpdxDocument;

impl SpdxDocument {
    /// New.
    #[must_use]
    #[inline]
    pub fn new(name: &str, namespace: &str, creators: &[&str]) -> Self {
        Self {
            version: SPDX_VERSION.to_owned(),
            data_license: DATA_LICENSE.to_owned(),
            id: DOCUMENT_ID.to_owned(),
            name: name.to_owned(),
            namespace: namespace.to_owned(),
            creation_info: Some(SpdxCreationInfo {
                created: CREATED.to_owned(),
                creators: creators
                    .iter()
                    .map(|creator| (*creator).to_owned())
                    .collect(),
            }),
            ..Self::default()
        }
    }
}

/// Spdx package count.
#[must_use]
#[inline]
pub fn spdx_package_count(path: &Path) -> Option<usize> {
    let bytes = fs::read(path).ok()?;
    let doc = serde_json::from_slice::<serde_json::Value>(&bytes).ok()?;
    doc.get("packages")?.as_array().map(Vec::len)
}

/// Describes.
#[must_use]
#[inline]
pub fn describes(id: &str) -> SpdxRelationship {
    SpdxRelationship {
        from: DOCUMENT_ID.to_owned(),
        rel_type: DESCRIBES.to_owned(),
        to: id.to_owned(),
    }
}

/// Contains.
#[must_use]
#[inline]
pub fn contains(from: &str, to: &str) -> SpdxRelationship {
    SpdxRelationship {
        from: from.to_owned(),
        rel_type: CONTAINS.to_owned(),
        to: to.to_owned(),
    }
}

/// Sha256 of.
#[must_use]
#[inline]
pub fn sha256_of(checksums: &[SpdxChecksum]) -> Option<&str> {
    checksums
        .iter()
        .find(|checksum| checksum.algorithm.eq_ignore_ascii_case(SHA256))
        .map(|checksum| checksum.value.as_str())
}

fn purl_path(locator: &str) -> Option<&str> {
    let rest = locator.strip_prefix("pkg:")?;
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    rest.get(..end)
}

fn purl_parts(locator: &str) -> Option<(&str, Option<&str>)> {
    let path = purl_path(locator)?.trim_start_matches('/');
    let (kind, rest) = path.split_once('/')?;
    if kind.is_empty() {
        return None;
    }
    let (name_path, version) = match rest.rsplit_once('@') {
        Some((head, version)) if !version.contains('/') => (head, Some(version)),
        _ => (rest, None),
    };
    let name = name_path
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())?;
    Some((name, version.filter(|version| !version.is_empty())))
}

/// Purl name.
#[must_use]
#[inline]
pub fn purl_name(locator: &str) -> Option<&str> {
    purl_parts(locator).map(|(name, _)| name)
}

/// Purl version.
#[must_use]
#[inline]
pub fn purl_version(locator: &str) -> Option<&str> {
    purl_parts(locator)?.1
}

/// License error.
#[must_use]
#[inline]
pub fn license_error(field: &str, value: &str) -> Option<String> {
    if value.is_empty() || value == NOASSERTION || value == NONE {
        return None;
    }
    spdx::Expression::parse(value)
        .err()
        .map(|_| format!("sbom SPDX {field} '{value}' is not an SPDX license expression"))
}

/// Is element id.
#[must_use]
#[inline]
pub fn is_element_id(id: &str) -> bool {
    id.strip_prefix("SPDXRef-").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-')
    })
}

/// Reference errors.
#[must_use]
#[inline]
pub fn reference_errors(document: &SpdxDocument) -> Vec<String> {
    let mut errors = Vec::new();
    if document.id != DOCUMENT_ID {
        errors.push(format!(
            "document SPDXID '{}' is not {DOCUMENT_ID}",
            document.id
        ));
    }
    let mut declared = BTreeSet::new();
    let ids = document
        .packages
        .iter()
        .map(|package| &package.id)
        .chain(document.files.iter().map(|file| &file.id));
    for id in ids {
        if !is_element_id(id) {
            errors.push(format!(
                "element SPDXID '{id}' is not SPDXRef-[A-Za-z0-9.-]+"
            ));
        } else if id == DOCUMENT_ID {
            errors.push(format!("element SPDXID '{id}' reuses the document id"));
        }
        if !declared.insert(id.as_str()) {
            errors.push(format!("element SPDXID '{id}' is declared twice"));
        }
    }
    let known = |id: &str| id == DOCUMENT_ID || declared.contains(id);
    let sentinel = |id: &str| id == NONE || id == NOASSERTION;
    let mut describes_any = false;
    for relationship in &document.relationships {
        let ends = [(&relationship.from, false), (&relationship.to, true)];
        for (end, may_be_sentinel) in ends {
            if !known(end) && !(may_be_sentinel && sentinel(end)) {
                errors.push(format!(
                    "relationship {} {} {} names undeclared element '{end}'",
                    relationship.from, relationship.rel_type, relationship.to
                ));
            }
        }
        if relationship.rel_type == DESCRIBES {
            if relationship.from == DOCUMENT_ID && relationship.to != DOCUMENT_ID {
                describes_any |= !sentinel(&relationship.to);
            } else {
                errors.push(format!(
                    "DESCRIBES must run from {DOCUMENT_ID} to an element, got {} DESCRIBES {}",
                    relationship.from, relationship.to
                ));
            }
        }
    }
    if !describes_any {
        errors.push(format!("no {DOCUMENT_ID} DESCRIBES relationship"));
    }
    errors
}
