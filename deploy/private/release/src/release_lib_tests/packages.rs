use std::fs;
use std::path::Path;

use super::{scratch_dir, write_artifact};
use crate::{PackageList, SbomError, write_spdx};

fn document(dir: &Path, list: &str) -> Result<serde_json::Value, SbomError> {
    document_with(dir, list, None)
}

fn document_with(
    dir: &Path,
    list: &str,
    licenses: Option<&Path>,
) -> Result<serde_json::Value, SbomError> {
    let artifact = write_artifact(dir, "artifact.bin", b"artifact");
    let list = write_artifact(dir, "packages", list.as_bytes());
    let out = dir.join("out.spdx.json");
    let packages = PackageList {
        list: &list,
        licenses,
    };
    write_spdx(&artifact, &out, "app", "s", None, None, Some(packages))?;
    let text = fs::read_to_string(&out).expect("spdx text");
    assert_eq!(dx_sbom_schema::spdx_errors(&text), Vec::<String>::new());
    Ok(serde_json::from_str(&text).expect("json"))
}

fn metadata(dir: &Path, file: &str, purl: &str, license: Option<&str>) -> String {
    let attributes = license.map_or_else(
        || serde_json::json!({}),
        |identifier| {
            let body = serde_json::json!({"kind": {"identifier": identifier, "name": ""}});
            let path = write_artifact(dir, &format!("{file}.license"), body.to_string().as_bytes());
            serde_json::json!({"build.bazel.attribute.license": path})
        },
    );
    let body = serde_json::json!({"attributes": attributes, "label": "//:m", "purl": purl});
    let path = write_artifact(dir, file, body.to_string().as_bytes());
    format!("metadata {}\n", path.display())
}

#[test]
fn every_declared_and_unlabeled_package_is_listed() {
    let scratch = scratch_dir();
    let dir = scratch.path();
    let list = [
        metadata(
            dir,
            "a",
            "pkg:cargo/anyhow@1.0.104",
            Some("MIT OR Apache-2.0"),
        ),
        metadata(
            dir,
            "b",
            "pkg:maven/com.google.guava/guava@33.0",
            Some("Apache-2.0"),
        ),
        metadata(
            dir,
            "c",
            "pkg:maven/com.google.guava/guava@33.0",
            Some("MIT OR ISC"),
        ),
        metadata(
            dir,
            "d",
            "pkg:npm/%40scope/name@1.0.0?checksum=sha256:ab",
            Some("not a license"),
        ),
        metadata(dir, "e", "pkg:golang/github.com/x/y@v1.2.3", None),
        metadata(dir, "f", "pkg:npm/anyhow@1.0.104", None),
        "unlabeled some+repo\n".to_owned(),
    ]
    .concat();
    let value = document(dir, &list).expect("spdx");
    let listed: Vec<_> = value["packages"].as_array().expect("packages")[1..]
        .iter()
        .map(|package| {
            (
                package["name"].as_str().expect("name"),
                package["versionInfo"].as_str().unwrap_or_default(),
                package["licenseDeclared"].as_str().expect("license"),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("@scope/name", "1.0.0", "NOASSERTION"),
            ("anyhow", "1.0.104", "MIT OR Apache-2.0"),
            ("anyhow", "1.0.104", "NOASSERTION"),
            (
                "com.google.guava:guava",
                "33.0",
                "Apache-2.0 AND (MIT OR ISC)"
            ),
            ("github.com/x/y", "v1.2.3", "NOASSERTION"),
            ("some+repo", "", "NOASSERTION"),
        ]
    );
    assert_eq!(value["packages"][1]["checksums"][0]["checksumValue"], "ab");
    assert_eq!(
        value["packages"][5]["externalRefs"][0]["referenceLocator"],
        "pkg:golang/github.com/x/y@v1.2.3"
    );
    assert_eq!(value["packages"][6]["comment"], "No package metadata.");
}

#[test]
fn unreadable_package_metadata_fails() {
    let scratch = scratch_dir();
    let dir = scratch.path();
    let bad_purl = metadata(dir, "a", "cargo/anyhow", None);
    let error = document(dir, &bad_purl).expect_err("not a purl");
    assert!(matches!(error, SbomError::Metadata { .. }), "{error:?}");
    let line_error = document(dir, "nonsense\n").expect_err("bad line");
    assert!(
        matches!(line_error, SbomError::PackageList { .. }),
        "{line_error:?}"
    );
    let missing = format!("metadata {}\n", dir.join("missing").display());
    let read_error = document(dir, &missing).expect_err("missing file");
    assert!(matches!(read_error, SbomError::Io(_)), "{read_error:?}");
}

#[test]
fn inventory_licenses_replace_stated_ones_and_cargo_slashes_mean_or() {
    let scratch = scratch_dir();
    let dir = scratch.path();
    let cases = [
        (
            "pkg:cargo/walkdir@2.5.0",
            Some("Unlicense/MIT"),
            "Unlicense OR MIT",
        ),
        (
            "pkg:cargo/fnv@1.0.7",
            Some("Apache-2.0 / MIT"),
            "Apache-2.0 OR MIT",
        ),
        ("pkg:npm/left-pad@1.3.0", None, "WTFPL"),
        ("pkg:pypi/six@1.17.0", Some("Apache-2.0"), "MIT"),
        ("pkg:golang/example.com/mod@v1.0.0", None, "BSD-3-Clause"),
        (
            "pkg:npm/right-pad@1.0.0",
            Some("MIT/Apache-2.0"),
            "NOASSERTION",
        ),
    ];
    let list: String = cases
        .iter()
        .enumerate()
        .map(|(index, &(purl, stated, _))| metadata(dir, &format!("m{index}"), purl, stated))
        .collect();
    let entries = [
        ("npm", "left-pad", "1.3.0", "WTFPL"),
        ("uv", "six", "==1.17.0", "MIT"),
        ("go", "example.com/mod", ">=1.0.0", "BSD-3-Clause"),
        ("npm", "right-pad", "2.0.0", "ISC"),
    ]
    .map(|(family, package, versions, license)| {
        format!(
            "[[inventory]]\nfamily = \"{family}\"\npackage = \"{package}\"\nversions = \"{versions}\"\nlicense = \"{license}\"\n"
        )
    })
    .concat();
    let inventory = write_artifact(dir, "license.toml", entries.as_bytes());
    let value = document_with(dir, &list, Some(&inventory)).expect("spdx");
    for (purl, _, declared) in cases {
        let listed = value["packages"]
            .as_array()
            .expect("packages")
            .iter()
            .find(|package| package["externalRefs"][0]["referenceLocator"] == purl)
            .expect(purl);
        assert_eq!(listed["licenseDeclared"], declared, "{purl}");
    }
    let broken = write_artifact(dir, "broken.toml", b"[[inventory]]\n");
    let error = document_with(dir, &list, Some(&broken)).expect_err("broken");
    assert!(matches!(error, SbomError::Licenses { .. }), "{error:?}");
}
