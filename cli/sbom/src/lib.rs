extern crate alloc;

pub mod cyclonedx;

#[cfg(test)]
mod tests;
use alloc::collections::BTreeSet;
use serde::{Deserialize, Serialize};

use std::fs;

use std::path::Path;

pub const SPDX_VERSION: &str = "SPDX-2.3";

pub const DATA_LICENSE: &str = "CC0-1.0";

pub const DOCUMENT_ID: &str = "SPDXRef-DOCUMENT";

pub const SHA256: &str = "SHA256";

pub const NOASSERTION: &str = "NOASSERTION";

pub const NONE: &str = "NONE";

pub const DESCRIBES: &str = "DESCRIBES";

pub const CONTAINS: &str = "CONTAINS";

pub const CREATED: &str = "1970-01-01T00:00:00Z";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxChecksum {
    pub algorithm: String,
    #[serde(rename = "checksumValue")]
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxExternalRef {
    #[serde(rename = "referenceCategory")]
    pub category: String,
    #[serde(rename = "referenceLocator")]
    pub locator: String,
    #[serde(rename = "referenceType")]
    pub ref_type: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxFile {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checksums: Vec<SpdxChecksum>,
    #[serde(rename = "SPDXID", default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(rename = "fileName", default)]
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxRelationship {
    #[serde(
        rename = "spdxElementId",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    pub from: String,
    #[serde(
        rename = "relationshipType",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    pub rel_type: String,
    #[serde(
        rename = "relatedSpdxElement",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    pub to: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxCreationInfo {
    pub created: String,
    pub creators: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxPackage {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checksums: Vec<SpdxChecksum>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    #[serde(
        default,
        rename = "copyrightText",
        skip_serializing_if = "String::is_empty"
    )]
    pub copyright: String,
    #[serde(
        default,
        rename = "downloadLocation",
        skip_serializing_if = "String::is_empty"
    )]
    pub download_location: String,
    #[serde(
        default,
        rename = "externalRefs",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub external_refs: Vec<SpdxExternalRef>,
    #[serde(
        default,
        rename = "filesAnalyzed",
        skip_serializing_if = "Option::is_none"
    )]
    pub files_analyzed: Option<bool>,
    #[serde(rename = "SPDXID", default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(
        default,
        rename = "licenseConcluded",
        skip_serializing_if = "String::is_empty"
    )]
    pub license_concluded: String,
    #[serde(
        default,
        rename = "licenseDeclared",
        skip_serializing_if = "String::is_empty"
    )]
    pub license_declared: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub supplier: String,
    #[serde(
        default,
        rename = "versionInfo",
        skip_serializing_if = "String::is_empty"
    )]
    pub version: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpdxDocument {
    #[serde(
        default,
        rename = "creationInfo",
        skip_serializing_if = "Option::is_none"
    )]
    pub creation_info: Option<SpdxCreationInfo>,
    #[serde(rename = "dataLicense")]
    pub data_license: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<SpdxFile>,
    #[serde(rename = "SPDXID", default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(
        default,
        rename = "documentNamespace",
        skip_serializing_if = "String::is_empty"
    )]
    pub namespace: String,
    #[serde(default)]
    pub packages: Vec<SpdxPackage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relationships: Vec<SpdxRelationship>,
    #[serde(rename = "spdxVersion")]
    pub version: String,
}

pub type Document = SpdxDocument;

impl SpdxDocument {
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

#[must_use]
#[inline]
pub fn spdx_package_count(path: &Path) -> Option<usize> {
    let bytes = fs::read(path).ok()?;
    let doc = serde_json::from_slice::<serde_json::Value>(&bytes).ok()?;
    doc.get("packages")?.as_array().map(Vec::len)
}

#[must_use]
#[inline]
pub fn describes(id: &str) -> SpdxRelationship {
    SpdxRelationship {
        from: DOCUMENT_ID.to_owned(),
        rel_type: DESCRIBES.to_owned(),
        to: id.to_owned(),
    }
}

#[must_use]
#[inline]
pub fn contains(from: &str, to: &str) -> SpdxRelationship {
    SpdxRelationship {
        from: from.to_owned(),
        rel_type: CONTAINS.to_owned(),
        to: to.to_owned(),
    }
}

#[must_use]
#[inline]
pub fn sha256_of(checksums: &[SpdxChecksum]) -> Option<&str> {
    checksums
        .iter()
        .find(|checksum| checksum.algorithm.eq_ignore_ascii_case(SHA256))
        .map(|checksum| checksum.value.as_str())
}

#[must_use]
#[inline]
pub fn purl(kind: &str, name: &str, version: &str, qualifier: Option<(&str, &str)>) -> String {
    let path: Vec<String> = name.split('/').map(purl_escape).collect();
    let mut locator = format!("pkg:{kind}/{}", path.join("/"));
    if !version.is_empty() {
        locator.push('@');
        locator.push_str(&purl_escape(version));
    }
    if let Some((key, value)) = qualifier {
        locator.push('?');
        locator.push_str(key);
        locator.push('=');
        locator.push_str(&purl_escape(value));
    }
    locator
}

fn purl_escape(text: &str) -> String {
    text.bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b".-_~:".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurlPackage {
    pub name: String,
    pub version: String,
    pub checksums: Vec<SpdxChecksum>,
}

#[must_use]
#[inline]
pub fn purl_package(locator: &str) -> Option<PurlPackage> {
    let rest = locator.strip_prefix("pkg:")?;
    let rest = rest.split('#').next()?;
    let (path, qualifiers) = rest.split_once('?').unwrap_or((rest, ""));
    let (kind, path) = path.trim_start_matches('/').split_once('/')?;
    let (path, version) = match path.rsplit_once('@') {
        Some((head, version)) if !version.contains('/') => (head, version),
        _ => (path, ""),
    };
    let segments = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(purl_unescape)
        .collect::<Option<Vec<_>>>()?;
    if kind.is_empty() || segments.is_empty() {
        return None;
    }
    let checksums = qualifiers
        .split('&')
        .find_map(|pair| pair.strip_prefix("checksum="))
        .map_or(Some(Vec::new()), |list| {
            purl_unescape(list)?
                .split(',')
                .map(|checksum| {
                    let (algorithm, value) = checksum.split_once(':')?;
                    Some(SpdxChecksum {
                        algorithm: algorithm.to_ascii_uppercase(),
                        value: value.to_owned(),
                    })
                })
                .collect()
        })?;
    Some(PurlPackage {
        name: segments.join(if kind == "maven" { ":" } else { "/" }),
        version: purl_unescape(version)?,
        checksums,
    })
}

fn purl_unescape(text: &str) -> Option<String> {
    let mut pieces = text.split('%');
    let mut bytes = pieces.next()?.as_bytes().to_vec();
    for piece in pieces {
        let (hex, tail) = piece.split_at_checked(2)?;
        bytes.push(u8::from_str_radix(hex, 16).ok()?);
        bytes.extend_from_slice(tail.as_bytes());
    }
    String::from_utf8(bytes).ok()
}

#[must_use]
#[inline]
pub fn purl_name(locator: &str) -> Option<&str> {
    purl_parts(locator).map(|(name, _)| name)
}

#[must_use]
#[inline]
pub fn purl_version(locator: &str) -> Option<&str> {
    purl_parts(locator)?.1
}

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
            if !(known(end) || may_be_sentinel && sentinel(end)) {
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
