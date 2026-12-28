use super::*;

fn checksum(digest: &str) -> SpdxChecksum {
    SpdxChecksum {
        algorithm: SHA256.to_owned(),
        value: digest.to_owned(),
    }
}

fn package(id: &str) -> SpdxPackage {
    SpdxPackage {
        id: id.to_owned(),
        name: "dx".to_owned(),
        download_location: NOASSERTION.to_owned(),
        ..SpdxPackage::default()
    }
}

fn valid() -> SpdxDocument {
    let mut document = Document::new("dx-test", "https://invalid.test/dx", &["Tool: dx"]);
    document.packages = vec![package("SPDXRef-Root-1"), package("SPDXRef-Package-1")];
    document.relationships = vec![
        describes("SPDXRef-Root-1"),
        contains("SPDXRef-Root-1", "SPDXRef-Package-1"),
    ];
    document
}

#[test]
fn serializes_none_as_absent() {
    let mut document = valid();
    document.creation_info = None;
    let mut analyzed = valid();
    analyzed.packages[0].files_analyzed = Some(false);
    let rendered = [document, analyzed].map(|value| {
        let text = serde_json::to_string(&value).expect("render");
        serde_json::from_str::<serde_json::Value>(&text).expect("parse")
    });
    let root = serde_json::json!({
        "SPDXID": "SPDXRef-Root-1",
        "downloadLocation": "NOASSERTION",
        "name": "dx",
    });
    let mut analyzed_root = root.clone();
    analyzed_root["filesAnalyzed"] = serde_json::json!(false);
    let body = |first: serde_json::Value| {
        serde_json::json!({
            "SPDXID": "SPDXRef-DOCUMENT",
            "dataLicense": "CC0-1.0",
            "documentNamespace": "https://invalid.test/dx",
            "name": "dx-test",
            "packages": [
                first,
                {"SPDXID": "SPDXRef-Package-1", "downloadLocation": "NOASSERTION", "name": "dx"},
            ],
            "relationships": [
                {"relatedSpdxElement": "SPDXRef-Root-1", "relationshipType": "DESCRIBES", "spdxElementId": "SPDXRef-DOCUMENT"},
                {"relatedSpdxElement": "SPDXRef-Package-1", "relationshipType": "CONTAINS", "spdxElementId": "SPDXRef-Root-1"},
            ],
            "spdxVersion": "SPDX-2.3",
        })
    };
    let mut with_info = body(analyzed_root);
    with_info["creationInfo"] = serde_json::json!({"created": CREATED, "creators": ["Tool: dx"]});
    assert_eq!(rendered, [body(root), with_info]);
}

#[test]
fn reference_errors_name_each_broken_reference() {
    type Edit = fn(&mut SpdxDocument);
    let cases: [(&str, Edit, &[&str]); 8] = [
        ("valid", |_| {}, &[]),
        (
            "label ids",
            |document| {
                document.relationships.push(SpdxRelationship {
                    from: "//services/payments:image".to_owned(),
                    rel_type: DESCRIBES.to_owned(),
                    to: DOCUMENT_ID.to_owned(),
                });
                document.packages.push(package("//a:b"));
            },
            &[
                "element SPDXID '//a:b' is not SPDXRef-[A-Za-z0-9.-]+",
                "relationship //services/payments:image DESCRIBES SPDXRef-DOCUMENT names undeclared element '//services/payments:image'",
                "DESCRIBES must run from SPDXRef-DOCUMENT to an element, got //services/payments:image DESCRIBES SPDXRef-DOCUMENT",
            ],
        ),
        (
            "dangling target",
            |document| {
                document
                    .relationships
                    .push(contains("SPDXRef-Root-1", "SPDXRef-Package-9"));
            },
            &[
                "relationship SPDXRef-Root-1 CONTAINS SPDXRef-Package-9 names undeclared element 'SPDXRef-Package-9'",
            ],
        ),
        (
            "no describes",
            |document| {
                let _unused = document.relationships.remove(0);
            },
            &["no SPDXRef-DOCUMENT DESCRIBES relationship"],
        ),
        (
            "reversed describes",
            |document| {
                document.relationships[0] = SpdxRelationship {
                    from: "SPDXRef-Root-1".to_owned(),
                    rel_type: DESCRIBES.to_owned(),
                    to: DOCUMENT_ID.to_owned(),
                };
            },
            &[
                "DESCRIBES must run from SPDXRef-DOCUMENT to an element, got SPDXRef-Root-1 DESCRIBES SPDXRef-DOCUMENT",
                "no SPDXRef-DOCUMENT DESCRIBES relationship",
            ],
        ),
        (
            "duplicate id",
            |document| document.packages.push(package("SPDXRef-Root-1")),
            &["element SPDXID 'SPDXRef-Root-1' is declared twice"],
        ),
        (
            "sentinel targets",
            |document| {
                document.relationships.push(SpdxRelationship {
                    from: "SPDXRef-Package-1".to_owned(),
                    rel_type: "DEPENDS_ON".to_owned(),
                    to: NOASSERTION.to_owned(),
                });
                document
                    .relationships
                    .push(contains("SPDXRef-Package-1", NONE));
            },
            &[],
        ),
        (
            "describes none",
            |document| document.relationships = vec![describes(NONE)],
            &["no SPDXRef-DOCUMENT DESCRIBES relationship"],
        ),
    ];
    for (name, edit, expected) in cases {
        let mut document = valid();
        edit(&mut document);
        assert_eq!(reference_errors(&document), expected, "{name}");
    }
}

#[test]
fn element_ids_follow_the_spdx_shape() {
    assert!(is_element_id("SPDXRef-Package-1"));
    assert!(is_element_id("SPDXRef-a.b-C"));
    assert!(!is_element_id("SPDXRef-"));
    assert!(!is_element_id("SPDXRef-a b"));
    assert!(!is_element_id("SPDXRef-a_b"));
    assert!(!is_element_id("//a:b"));
}

#[test]
fn license_error_accepts_sentinels_and_rejects_bad_expressions() {
    assert_eq!(license_error("f", ""), None);
    assert_eq!(license_error("f", NOASSERTION), None);
    assert_eq!(license_error("f", NONE), None);
    assert_eq!(license_error("f", "MIT OR Apache-2.0"), None);
    assert_eq!(
        license_error("licenseConcluded", "MIT AND").as_deref(),
        Some("sbom SPDX licenseConcluded 'MIT AND' is not an SPDX license expression")
    );
}

#[test]
fn purls_escape_what_would_split_the_name_or_version() {
    for (kind, name, version, expected) in [
        ("npm", "left-pad", "1.3.0", "pkg:npm/left-pad@1.3.0"),
        ("npm", "@scope/a_b", "1.0.0", "pkg:npm/%40scope/a_b@1.0.0"),
        (
            "golang",
            "github.com/a/b",
            "v2.0.0+incompatible",
            "pkg:golang/github.com/a/b@v2.0.0%2Bincompatible",
        ),
        (
            "npm",
            "dep",
            "git+ssh://git@host/o/r.git#abc",
            "pkg:npm/dep@git%2Bssh:%2F%2Fgit%40host%2Fo%2Fr.git%23abc",
        ),
    ] {
        assert_eq!(purl(kind, name, version, None), expected);
    }
}

#[test]
fn a_purl_takes_a_qualifier_and_omits_an_empty_version() {
    let source = Some(("vcs_url", "git+https://host/o/r.git@abc"));
    let escaped = "vcs_url=git%2Bhttps:%2F%2Fhost%2Fo%2Fr.git%40abc";
    let versioned = purl("npm", "dep", "1.0.0", source);
    assert_eq!(versioned, format!("pkg:npm/dep@1.0.0?{escaped}"));
    assert_eq!(purl_version(&versioned), Some("1.0.0"));
    assert_eq!(
        purl("npm", "dep", "", source),
        format!("pkg:npm/dep?{escaped}")
    );
    assert_eq!(purl("npm", "dep", "", None), "pkg:npm/dep");
}

#[test]
fn purl_locators_split_into_name_and_version() {
    assert_eq!(
        purl_name("pkg:generic/dx@abc"),
        Some("dx"),
        "generic purl names the package"
    );
    assert_eq!(purl_version("pkg:generic/dx@abc"), Some("abc"));
    assert_eq!(purl_name("pkg:maven/junit/junit@4.13.2"), Some("junit"));
    assert_eq!(purl_version("pkg:maven/junit/junit@4.13.2"), Some("4.13.2"));
    assert_eq!(purl_name("pkg:generic/dx@"), Some("dx"), "name survives");
    assert_eq!(purl_version("pkg:generic/dx@"), None, "no version");
    assert_eq!(purl_name("pkg:generic/dx"), Some("dx"), "bare purl");
    assert_eq!(purl_version("pkg:generic/dx"), None);
    assert_eq!(purl_name("not-a-purl"), None);
}

#[test]
fn purl_qualifiers_and_subpath_stay_out_of_name_and_version() {
    assert_eq!(
        purl_version("pkg:cargo/serde@1.0.0?arch=x86"),
        Some("1.0.0")
    );
    assert_eq!(
        purl_version("pkg:golang/github.com/a/b@v1#sub/dir"),
        Some("v1")
    );
    assert_eq!(purl_name("pkg:golang/github.com/a/b@v1#sub/dir"), Some("b"));
    assert_eq!(purl_name("pkg:cargo/serde?path=a/b"), Some("serde"));
    assert_eq!(purl_name("pkg:cargo/serde#a/b"), Some("serde"));
    assert_eq!(
        purl_version("pkg:maven/g/a?repository_url=https://u@host/r"),
        None,
        "an @ inside a qualifier is not a version"
    );
    assert_eq!(purl_version("pkg:generic/dx@?arch=x"), None);
}

#[test]
fn checksums_select_sha256_case_insensitively() {
    let checksums = vec![
        SpdxChecksum {
            algorithm: "MD5".to_owned(),
            value: "0123456789abcdef0123456789abcdef".to_owned(),
        },
        checksum("abc"),
    ];
    assert_eq!(sha256_of(&checksums), Some("abc"));
    assert_eq!(sha256_of(&[]), None);
}

#[test]
fn spdx_package_count_reads_the_packages_array() {
    let scratch = dx_test_scratch::tempdir("dx_sbom_count_");
    let dir = scratch.path().to_path_buf();
    let good = dir.join("g.spdx.json");
    fs::write(&good, br#"{"packages":[{"name":"a"},{"name":"b"}]}"#).expect("write");
    let bad = dir.join("b.spdx.json");
    fs::write(&bad, b"not json").expect("write");
    assert_eq!(spdx_package_count(&good), Some(2));
    assert_eq!(spdx_package_count(&bad), None);
    assert_eq!(spdx_package_count(&dir.join("missing")), None);
}

#[test]
fn purl_parts_survive_an_unencoded_at_in_the_namespace() {
    assert_eq!(purl_name("pkg:npm/@angular/core@16.0.0"), Some("core"));
    assert_eq!(purl_version("pkg:npm/@angular/core@16.0.0"), Some("16.0.0"));
    assert_eq!(purl_name("pkg:npm/@angular/core"), Some("core"));
    assert_eq!(purl_version("pkg:npm/@angular/core"), None);
}

#[test]
fn purl_without_a_name_has_no_name_or_version() {
    assert_eq!(purl_name("pkg:generic"), None);
    assert_eq!(purl_name("pkg:dx@abc"), None);
    assert_eq!(purl_version("pkg:dx@abc"), None);
    assert_eq!(purl_name("pkg:/dx@abc"), None);
}

#[test]
fn cyclonedx_reference_errors_reject_an_empty_bom_ref() {
    let mut document = cyclonedx::CycloneDxDocument::new("app", CREATED, "dx");
    document.add_library(cyclonedx::CdxComponent {
        kind: "library".to_owned(),
        name: "a".to_owned(),
        ..cyclonedx::CdxComponent::default()
    });
    assert_eq!(
        cyclonedx::reference_errors(&document),
        [
            "component 'a' has an empty bom-ref",
            "dependency names undeclared bom-ref ''",
            "dependency names undeclared bom-ref ''",
        ]
    );
}

#[test]
fn cyclonedx_reference_errors_reject_repeated_dependency_refs() {
    let mut document = cyclonedx::CycloneDxDocument::new("app", CREATED, "dx");
    document.add_library(cyclonedx::CdxComponent {
        kind: "library".to_owned(),
        bom_ref: "a".to_owned(),
        name: "a".to_owned(),
        ..cyclonedx::CdxComponent::default()
    });
    let mut repeated = document.clone();
    repeated.dependencies[0].depends_on.push("a".to_owned());
    assert_eq!(
        cyclonedx::reference_errors(&repeated),
        ["dependency 'root' depends on 'a' twice"]
    );
    let mut listed = document;
    listed.dependencies.push(cyclonedx::CdxDependency {
        reference: "a".to_owned(),
        depends_on: Vec::new(),
    });
    assert_eq!(
        cyclonedx::reference_errors(&listed),
        ["dependency 'a' is listed twice"]
    );
}

#[test]
fn cyclonedx_add_library_hangs_off_the_root_entry() {
    let mut document = cyclonedx::CycloneDxDocument::new("app", CREATED, "dx");
    document.dependencies.push(cyclonedx::CdxDependency {
        reference: "other".to_owned(),
        depends_on: Vec::new(),
    });
    document.add_library(cyclonedx::CdxComponent {
        kind: "library".to_owned(),
        bom_ref: "a".to_owned(),
        name: "a".to_owned(),
        ..cyclonedx::CdxComponent::default()
    });
    let root = document
        .dependencies
        .iter()
        .find(|dependency| dependency.reference == cyclonedx::ROOT_REF)
        .expect("root entry");
    assert_eq!(root.depends_on, vec!["a".to_owned()]);
    assert!(
        document
            .dependencies
            .iter()
            .filter(|dependency| dependency.reference != cyclonedx::ROOT_REF)
            .all(|dependency| dependency.depends_on.is_empty()),
        "{:?}",
        document.dependencies
    );
}

#[test]
fn cyclonedx_license_choices_trim_whitespace() {
    assert_eq!(
        cyclonedx::license_choices(" MIT "),
        cyclonedx::license_choices("MIT")
    );
}

#[test]
fn purl_packages_name_what_an_sbom_lists() {
    let listed = |locator| {
        purl_package(locator).map(|package| {
            let checksums: Vec<_> = package
                .checksums
                .into_iter()
                .map(|checksum| (checksum.algorithm, checksum.value))
                .collect();
            (package.name, package.version, checksums)
        })
    };
    let found = |name: &str, version: &str| Some((name.to_owned(), version.to_owned(), Vec::new()));
    assert_eq!(
        listed("pkg:npm/%40scope/name@1.0.0"),
        found("@scope/name", "1.0.0")
    );
    assert_eq!(
        listed("pkg:maven/com.google.guava/guava@33.0"),
        found("com.google.guava:guava", "33.0")
    );
    assert_eq!(
        listed("pkg:generic/tool?checksum=sha256:ab,sha1:cd"),
        Some((
            "tool".to_owned(),
            String::new(),
            vec![
                ("SHA256".to_owned(), "ab".to_owned()),
                ("SHA1".to_owned(), "cd".to_owned())
            ]
        ))
    );
    for bad in [
        "name",
        "pkg:generic",
        "pkg:generic/",
        "pkg:generic/a?checksum=ab",
        "pkg:generic/%zz",
    ] {
        assert_eq!(listed(bad), None, "{bad}");
    }
}
