use std::fs;
use std::path::Path;

use super::{scratch_dir, write_artifact};
use crate::{SbomError, write_spdx};

fn document(dir: &Path, list: &str) -> Result<serde_json::Value, SbomError> {
    let artifact = write_artifact(dir, "artifact.bin", b"artifact");
    let list = write_artifact(dir, "packages", list.as_bytes());
    let out = dir.join("out.spdx.json");
    write_spdx(&artifact, &out, "app", "s", None, None, Some(&list))?;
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
