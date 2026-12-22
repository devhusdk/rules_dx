pub(crate) use dx_sbom::{
    DOCUMENT_ID, Document, NOASSERTION, SHA256, SPDX_VERSION, SpdxChecksum, SpdxDocument,
    SpdxExternalRef, SpdxFile, SpdxPackage, contains, describes, license_error, purl_name,
    purl_version, sha256_of,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SpdxError {
    #[error("sbom SPDX document id is not {DOCUMENT_ID}")]
    DocumentId,
    #[error("sbom SPDX missing artifact digest {digest} for file {base}")]
    FileDigest { digest: String, base: String },
    #[error("{0}")]
    License(String),
    #[error("sbom SPDX does not name artifact {base}")]
    NoFile { base: String },
    #[error("sbom SPDX names no package for artifact digest {digest}")]
    NoPackage { digest: String },
    #[error("sbom SPDX missing artifact digest {digest} for package {package}")]
    PackageDigest { digest: String, package: String },
    #[error("sbom SPDX names a package with no name")]
    UnnamedPackage,
    #[error("sbom spdxVersion not SPDX-2.3")]
    Version,
}

pub(crate) fn document_error(
    document: &SpdxDocument,
    base: &str,
    digest: &str,
) -> Result<(), SpdxError> {
    if document.version != SPDX_VERSION {
        return Err(SpdxError::Version);
    }
    if document.id != DOCUMENT_ID {
        return Err(SpdxError::DocumentId);
    }
    if let Some(error) = license_error("dataLicense", &document.data_license) {
        return Err(SpdxError::License(error));
    }
    for package in &document.packages {
        if package.name.is_empty() {
            return Err(SpdxError::UnnamedPackage);
        }
        if let Some(error) = license_error("licenseConcluded", &package.license_concluded) {
            return Err(SpdxError::License(error));
        }
        if let Some(error) = license_error("licenseDeclared", &package.license_declared) {
            return Err(SpdxError::License(error));
        }
    }
    identity_error(document, base, digest)
}

fn identity_error(document: &SpdxDocument, base: &str, digest: &str) -> Result<(), SpdxError> {
    let file = document
        .files
        .iter()
        .find(|file| file_name(&file.name) == base)
        .ok_or_else(|| SpdxError::NoFile {
            base: base.to_owned(),
        })?;
    if sha256_of(&file.checksums) != Some(digest) {
        return Err(SpdxError::FileDigest {
            digest: digest.to_owned(),
            base: base.to_owned(),
        });
    }
    let package = document
        .packages
        .iter()
        .find(|package| {
            package_purls(package).any(|purl| {
                purl_version(purl) == Some(digest) && purl_name(purl) == Some(&package.name)
            })
        })
        .ok_or_else(|| SpdxError::NoPackage {
            digest: digest.to_owned(),
        })?;
    if sha256_of(&package.checksums) != Some(digest) {
        return Err(SpdxError::PackageDigest {
            digest: digest.to_owned(),
            package: package.name.clone(),
        });
    }
    Ok(())
}

fn file_name(recorded: &str) -> &str {
    let trimmed = recorded.strip_prefix("./").unwrap_or(recorded);
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

fn package_purls(package: &SpdxPackage) -> impl Iterator<Item = &str> {
    package
        .external_refs
        .iter()
        .filter(|reference| reference.ref_type == "purl")
        .map(|reference| reference.locator.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_sbom::{DATA_LICENSE, SpdxCreationInfo, SpdxRelationship};

    fn checksum(digest: &str) -> SpdxChecksum {
        SpdxChecksum {
            algorithm: SHA256.to_owned(),
            value: digest.to_owned(),
        }
    }

    fn purl(name: &str, digest: &str) -> SpdxExternalRef {
        SpdxExternalRef {
            category: "PACKAGE-MANAGER".to_owned(),
            ref_type: "purl".to_owned(),
            locator: format!("pkg:generic/{name}@{digest}"),
        }
    }

    fn document(base: &str, digest: &str) -> SpdxDocument {
        SpdxDocument {
            version: SPDX_VERSION.to_owned(),
            data_license: DATA_LICENSE.to_owned(),
            id: DOCUMENT_ID.to_owned(),
            name: format!("dx-{base}"),
            namespace: format!("https://github.com/devhusdk/rules_dx/releases/{base}-{digest}"),
            creation_info: Some(SpdxCreationInfo {
                created: "1970-01-01T00:00:00Z".to_owned(),
                creators: vec!["Tool: rules_dx-sbom-1.0".to_owned()],
            }),
            files: vec![SpdxFile {
                id: "SPDXRef-File".to_owned(),
                name: base.to_owned(),
                checksums: vec![checksum(digest)],
            }],
            packages: vec![SpdxPackage {
                id: "SPDXRef-Package".to_owned(),
                name: "dx".to_owned(),
                supplier: "Organization: rules_dx".to_owned(),
                download_location: NOASSERTION.to_owned(),
                files_analyzed: Some(false),
                checksums: vec![checksum(digest)],
                external_refs: vec![purl("dx", digest)],
                ..SpdxPackage::default()
            }],
            relationships: vec![describes("SPDXRef-Package")],
        }
    }

    #[test]
    fn binds_a_document_to_its_artifact() {
        let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
        let doc = document("artifact.bin", digest);
        document_error(&doc, "artifact.bin", digest).unwrap();
        let err = document_error(&doc, "artifact.bin", "0").expect_err("wrong digest");
        assert!(matches!(err, SpdxError::FileDigest { .. }), "{err:?}");
        assert_eq!(
            err.to_string(),
            "sbom SPDX missing artifact digest 0 for file artifact.bin"
        );
        let other_err = document_error(&doc, "other.bin", digest).expect_err("wrong file");
        assert!(
            matches!(other_err, SpdxError::NoFile { .. }),
            "{other_err:?}"
        );
        assert_eq!(
            other_err.to_string(),
            "sbom SPDX does not name artifact other.bin"
        );
    }

    #[test]
    fn reads_the_license_audit_subset_of_the_schema() {
        let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
        let mut doc = document("artifact.bin", digest);
        doc.packages[0].version = "1.0.0".to_owned();
        doc.packages[0].license_concluded = "MIT".to_owned();
        doc.packages[0].license_declared = "MIT".to_owned();
        doc.packages[0].copyright = NOASSERTION.to_owned();
        doc.packages[0].supplier = String::new();
        doc.packages[0].download_location = String::new();
        doc.packages[0].files_analyzed = None;
        doc.creation_info = None;
        doc.relationships = vec![SpdxRelationship {
            from: DOCUMENT_ID.to_owned(),
            rel_type: "DESCRIBES".to_owned(),
            to: "SPDXRef-Package".to_owned(),
        }];
        let text = serde_json::to_string(&doc).expect("render audit document");
        let parsed: SpdxDocument = serde_json::from_str(&text).expect("read audit document");
        assert_eq!(parsed.packages[0].license_concluded, "MIT");
        assert_eq!(parsed.packages[0].version, "1.0.0");
        document_error(&parsed, "artifact.bin", digest).unwrap();
    }

    #[test]
    fn a_document_that_does_not_vouch_for_its_artifact_is_refused() {
        type Break = fn(&mut SpdxDocument);
        let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
        let no_package = || SpdxError::NoPackage {
            digest: digest.to_owned(),
        };
        let package_digest = || SpdxError::PackageDigest {
            digest: digest.to_owned(),
            package: "dx".to_owned(),
        };
        let cases: [(&str, Break, SpdxError); 9] = [
            (
                "another SPDX version",
                |doc| doc.version = "SPDX-2.2".to_owned(),
                SpdxError::Version,
            ),
            (
                "another document id",
                |doc| doc.id = "SPDXRef-Other".to_owned(),
                SpdxError::DocumentId,
            ),
            (
                "a package without a name",
                |doc| doc.packages.push(SpdxPackage::default()),
                SpdxError::UnnamedPackage,
            ),
            ("no package", |doc| doc.packages.clear(), no_package()),
            (
                "a package of another build",
                |doc| doc.packages[0].external_refs = vec![purl("dx", "0")],
                no_package(),
            ),
            (
                "a purl of another package",
                |doc| {
                    let own = doc.files[0].checksums[0].value.clone();
                    doc.packages[0].external_refs = vec![purl("other", &own)];
                },
                no_package(),
            ),
            (
                "a reference that is no purl",
                |doc| doc.packages[0].external_refs[0].ref_type = "cpe23Type".to_owned(),
                no_package(),
            ),
            (
                "a package checksum of other bytes",
                |doc| doc.packages[0].checksums = vec![checksum("0")],
                package_digest(),
            ),
            (
                "a package without a checksum",
                |doc| doc.packages[0].checksums.clear(),
                package_digest(),
            ),
        ];
        for (name, spoil, expected) in cases {
            let mut doc = document("artifact.bin", digest);
            spoil(&mut doc);
            assert_eq!(
                document_error(&doc, "artifact.bin", digest),
                Err(expected),
                "{name}"
            );
        }
    }

    #[test]
    fn an_unparsable_license_is_refused_in_every_field() {
        type Break = fn(&mut SpdxDocument);
        let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
        let cases: [(&str, Break); 3] = [
            ("dataLicense", |doc| {
                doc.data_license = "MIT AND".to_owned();
            }),
            ("licenseConcluded", |doc| {
                doc.packages[0].license_concluded = "MIT AND".to_owned();
            }),
            ("licenseDeclared", |doc| {
                doc.packages[0].license_declared = "MIT AND".to_owned();
            }),
        ];
        for (field, spoil) in cases {
            let mut doc = document("artifact.bin", digest);
            spoil(&mut doc);
            let error = document_error(&doc, "artifact.bin", digest).expect_err(field);
            assert!(
                matches!(&error, SpdxError::License(text) if text.contains(field)),
                "{field}: {error:?}"
            );
        }
        let mut undeclared = document("artifact.bin", digest);
        undeclared.packages[0].license_declared = NOASSERTION.to_owned();
        document_error(&undeclared, "artifact.bin", digest).expect("no license is asserted");
    }

    #[test]
    fn file_names_lose_any_directory_prefix() {
        assert_eq!(file_name("artifact.bin"), "artifact.bin");
        assert_eq!(file_name("./artifact.bin"), "artifact.bin");
        assert_eq!(file_name("dist/artifact.bin"), "artifact.bin");
    }
}
