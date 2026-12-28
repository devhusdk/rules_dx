use super::{scratch_dir, write_artifact};
use crate::{
    BcrError, PROVENANCE_BUILDER_RELEASE, SbomEntry, SbomError, SbomFile, SbomSubject, basename,
    parse_notice_manifest, pretty_json, render_bcr_source, render_provenance, render_spdx,
    render_spdx_full, render_spdx_with_crates, runtimes, write_bcr_source, write_provenance,
    write_spdx,
};
use alloc::collections::BTreeMap;
use core::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

const DIGEST: &str = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";

const SPDX_GOLDEN: &str = r#"{
  "SPDXID": "SPDXRef-DOCUMENT",
  "creationInfo": {
    "created": "1970-01-01T00:00:00Z",
    "creators": [
      "Tool: rules_dx-sbom-1.0"
    ]
  },
  "dataLicense": "CC0-1.0",
  "documentNamespace": "https://github.com/devhusdk/rules_dx/releases/artifact.bin-a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447",
  "files": [
    {
      "SPDXID": "SPDXRef-File",
      "checksums": [
        {
          "algorithm": "SHA256",
          "checksumValue": "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447"
        }
      ],
      "fileName": "artifact.bin"
    }
  ],
  "name": "dx-artifact.bin",
  "packages": [
    {
      "SPDXID": "SPDXRef-Package",
      "checksums": [
        {
          "algorithm": "SHA256",
          "checksumValue": "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447"
        }
      ],
      "downloadLocation": "NOASSERTION",
      "externalRefs": [
        {
          "referenceCategory": "PACKAGE-MANAGER",
          "referenceLocator": "pkg:generic/dx@a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447",
          "referenceType": "purl"
        }
      ],
      "filesAnalyzed": false,
      "name": "dx",
      "supplier": "Organization: rules_dx"
    }
  ],
  "relationships": [
    {
      "relatedSpdxElement": "SPDXRef-Package",
      "relationshipType": "DESCRIBES",
      "spdxElementId": "SPDXRef-DOCUMENT"
    }
  ],
  "spdxVersion": "SPDX-2.3"
}
"#;

const PROVENANCE_GOLDEN: &str = r#"{
  "_type": "https://in-toto.io/Statement/v1",
  "predicate": {
    "buildDefinition": {
      "buildType": "https://github.com/devhusdk/rules_dx/release@v1",
      "externalParameters": {
        "artifact": "artifact.bin"
      }
    },
    "runDetails": {
      "builder": {
        "id": "https://github.com/devhusdk/rules_dx/.github/workflows/release.yml"
      },
      "metadata": {
        "invocationId": "dry-run"
      }
    }
  },
  "predicateType": "https://slsa.dev/provenance/v1",
  "subject": [
    {
      "digest": {
        "sha256": "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447"
      },
      "name": "artifact.bin"
    }
  ]
}
"#;

#[test]
fn basename_rejects_missing_name() {
    let err = basename(Path::new("/")).expect_err("root has no basename");
    assert!(matches!(err, SbomError::Basename { .. }), "got {err:?}");
    assert_eq!(err.to_string(), "path / has no UTF-8 basename");
    assert_eq!(
        basename(Path::new("/tmp/artifact.bin")).expect("base"),
        "artifact.bin"
    );
}

#[test]
fn spdx_bytes_match_python_golden() {
    let text = render_spdx("artifact.bin", DIGEST, "dx", "rules_dx").expect("render");
    assert_eq!(text, SPDX_GOLDEN);
}

#[test]
fn spdx_lists_inventory_crates() {
    let manifest = "zed|cargo|2.0.0|MIT||\nalpha|cargo|1.0.0|MIT OR Apache-2.0||\n";
    let crates: Vec<SbomEntry> = parse_notice_manifest(manifest)
        .expect("manifest")
        .into_iter()
        .map(SbomEntry::from)
        .collect();
    let text =
        render_spdx_with_crates("artifact.bin", DIGEST, "dx", "rules_dx", &crates).expect("render");
    let value: serde_json::Value = serde_json::from_str(&text).expect("json");
    let packages = value["packages"].as_array().expect("packages");
    let ids: Vec<&str> = packages
        .iter()
        .map(|pkg| pkg["SPDXID"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "SPDXRef-Package",
            "SPDXRef-Dependency-alpha-1.0.0",
            "SPDXRef-Dependency-zed-2.0.0"
        ]
    );
    assert_eq!(packages[1]["licenseDeclared"], "MIT OR Apache-2.0");
    assert_eq!(
        packages[2]["externalRefs"][0]["referenceLocator"],
        "pkg:cargo/zed@2.0.0"
    );
    let rels = value["relationships"].as_array().expect("relationships");
    assert_eq!(rels.len(), 3);
    assert_eq!(rels[1]["relationshipType"], "CONTAINS");
    assert_eq!(
        rels[2]["relatedSpdxElement"],
        "SPDXRef-Dependency-zed-2.0.0"
    );
    assert_eq!(dx_sbom_schema::spdx_errors(&text), Vec::<String>::new());
}

fn artifact() -> SbomSubject {
    SbomSubject::Artifact(SbomFile {
        digest: DIGEST.to_owned(),
        name: "artifact.bin".to_owned(),
    })
}

#[test]
fn a_file_list_describes_every_file_of_a_deploy() {
    let scratch = scratch_dir();
    let listed =
        [("pkg/app.tar.gz", "app"), ("pkg/app.tar.gz.sha256", "sum")].map(|(name, body)| {
            let path = write_artifact(scratch.path(), &format!("{body}.bin"), body.as_bytes());
            (name, path)
        });
    let out = scratch.path().join("out.spdx.json");
    for (files, names, package_digests) in [
        (&listed[..1], &["app.tar.gz"][..], 1),
        (
            &listed[..],
            &["pkg/app.tar.gz", "pkg/app.tar.gz.sha256"][..],
            0,
        ),
    ] {
        let listing = files
            .iter()
            .map(|(name, path)| format!("{name}\n{}", path.display()))
            .collect::<Vec<_>>()
            .join("\n");
        let list = write_artifact(scratch.path(), "list", listing.as_bytes());
        let source = PathBuf::from(format!("@{}", list.display()));
        write_spdx(&source, &out, "app", "NOASSERTION", None, None, None).expect("spdx");
        let text = fs::read_to_string(&out).expect("spdx text");
        assert_eq!(dx_sbom_schema::spdx_errors(&text), Vec::<String>::new());
        let value: serde_json::Value = serde_json::from_str(&text).expect("json");
        let described = value["files"].as_array().expect("files");
        let got: Vec<&str> = described
            .iter()
            .map(|file| file["fileName"].as_str().expect("name"))
            .collect();
        assert_eq!(got, names);
        for (file, (_, path)) in described.iter().zip(files) {
            assert_eq!(
                file["checksums"][0]["checksumValue"],
                dx_digest::sha256_file_hex(path).expect("digest")
            );
            assert!(
                value["relationships"]
                    .as_array()
                    .expect("relationships")
                    .iter()
                    .any(|edge| edge["relationshipType"] == "CONTAINS"
                        && edge["relatedSpdxElement"] == file["SPDXID"]),
                "{file} is not contained"
            );
        }
        let package = &value["packages"][0];
        assert_eq!(package["supplier"], "NOASSERTION");
        assert_eq!(
            package["checksums"].as_array().map_or(0, Vec::len),
            package_digests
        );
    }
    for bad in ["", "name only\n"] {
        let list = write_artifact(scratch.path(), "list", bad.as_bytes());
        let source = PathBuf::from(format!("@{}", list.display()));
        let err =
            write_spdx(&source, &out, "app", "s", None, None, None).expect_err("incomplete list");
        assert!(matches!(err, SbomError::Listing { .. }), "got {err:?}");
    }
}

#[test]
fn spdx_lists_runtimes_with_file_hashes() {
    let record = |name: &str, redistribution: &str, files: Vec<runtimes::RuntimeFile>| {
        runtimes::RuntimeRecord {
            name: name.to_owned(),
            version: "1.2".to_owned(),
            redistribution: redistribution.to_owned(),
            source: "fixture".to_owned(),
            files,
            notice: None,
        }
    };
    let records = [
        record("libc", "os_supplied", Vec::new()),
        record(
            "libz",
            "app_local",
            vec![runtimes::RuntimeFile {
                name: "libz.so".to_owned(),
                sha256: "ab".repeat(32),
            }],
        ),
    ];
    let text = render_spdx_full(&artifact(), "dx", "rules_dx", &[], &records).expect("render");
    let value: serde_json::Value = serde_json::from_str(&text).expect("json");
    let packages = value["packages"].as_array().expect("packages");
    assert_eq!(packages.len(), 3);
    assert_eq!(packages[1]["name"], "libc");
    assert_eq!(packages[1]["supplier"], "Organization: fixture");
    assert_eq!(
        packages[1]["comment"],
        "Supplied by the operating system; no files are shipped."
    );
    assert_eq!(packages[2]["versionInfo"], "1.2");
    let files = value["files"].as_array().expect("files");
    assert_eq!(files.len(), 2);
    assert_eq!(files[1]["fileName"], "libz.so");
    assert_eq!(files[1]["checksums"][0]["checksumValue"], "ab".repeat(32));
    let rels = value["relationships"].as_array().expect("relationships");
    assert_eq!(rels.len(), 4);
    assert_eq!(rels[3]["spdxElementId"], "SPDXRef-Runtime-libz-1.2");
    assert_eq!(rels[3]["relationshipType"], "CONTAINS");
    assert_eq!(dx_sbom_schema::spdx_errors(&text), Vec::<String>::new());
    assert_eq!(
        render_spdx_full(&artifact(), "dx", "rules_dx", &[], &[]).expect("render"),
        render_spdx("artifact.bin", DIGEST, "dx", "rules_dx").expect("render")
    );
}

#[test]
fn release_spdx_passes_spdx_2_3_schema() {
    let text = render_spdx("artifact.bin", DIGEST, "dx", "rules_dx").expect("render");
    assert_eq!(dx_sbom_schema::spdx_errors(&text), Vec::<String>::new());
}

#[test]
fn provenance_bytes_match_python_golden() {
    let text =
        render_provenance("artifact.bin", DIGEST, PROVENANCE_BUILDER_RELEASE).expect("render");
    assert_eq!(text, PROVENANCE_GOLDEN);
}

#[test]
fn bcr_bytes_match_python_golden() {
    let text = render_bcr_source("rules_dx", "1.2.3").expect("render");
    assert_eq!(
        text,
        "{\n  \"docs_url\": \"https://github.com/devhusdk/rules_dx/releases/download/v1.2.3/rules_dx-1.2.3.docs.tar.gz\",\n  \"integrity\": \"<integrity-filled-at-release>\",\n  \"strip_prefix\": \"rules_dx-1.2.3\",\n  \"url\": \"https://github.com/devhusdk/rules_dx/releases/download/v1.2.3/rules_dx-1.2.3.tar.gz\"\n}\n"
    );
}

#[test]
fn render_escapes_non_ascii_like_python() {
    let text = render_spdx("artifact.bin", DIGEST, "dx", "caf\u{e9}").expect("render");
    assert_eq!(
        text,
        SPDX_GOLDEN.replace("Organization: rules_dx", "Organization: caf\\u00e9")
    );
    let astral = render_bcr_source("rules_dx\u{1F600}", "1.2.3").expect("render");
    assert_eq!(
        astral,
        render_bcr_source("rules_dx", "1.2.3")
            .expect("render")
            .replace("rules_dx-", "rules_dx\\ud83d\\ude00-")
    );
    assert_eq!(dx_fingerprint::ensure_ascii("caf\u{e9}"), "caf\\u00e9");
    let value = serde_json::json!({"name": "caf\u{e9}"});
    let central = dx_fingerprint::to_json_ascii_pretty(&value).expect("central pretty");
    assert_eq!(central, "{\n  \"name\": \"caf\\u00e9\"\n}\n");
    assert_eq!(pretty_json(&value).expect("render"), central);
}

#[test]
fn bcr_render_errors_keep_their_source() {
    let tuple_keys = BTreeMap::from([((1u8, 2u8), "pair")]);
    let error = BcrError::Render(
        pretty_json(&tuple_keys).expect_err("tuple keys are not JSON object keys"),
    );
    let text = error.to_string();
    assert_eq!(
        text,
        "cannot render JSON: fingerprint JSON serializes: key must be a string"
    );
    assert!(Error::source(&error).is_some());
}

#[test]
fn write_helpers_round_trip_digests() {
    let scratch = scratch_dir();
    let src = write_artifact(scratch.path(), "artifact.bin", b"hello world\n");
    let digest = dx_digest::sha256_file_hex(&src).expect("digest");
    let spdx_out = scratch.path().join("out.spdx.json");
    write_spdx(&src, &spdx_out, "dx", "rules_dx", None, None, None).expect("write spdx");
    let spdx_text = fs::read_to_string(&spdx_out).expect("read spdx");
    assert_eq!(
        spdx_text,
        render_spdx("artifact.bin", &digest, "dx", "rules_dx").expect("render")
    );
    let prov_out = scratch.path().join("out.prov.json");
    write_provenance(&src, &prov_out, PROVENANCE_BUILDER_RELEASE).expect("write prov");
    let prov_text = fs::read_to_string(&prov_out).expect("read prov");
    assert_eq!(
        prov_text,
        render_provenance("artifact.bin", &digest, PROVENANCE_BUILDER_RELEASE).expect("render")
    );
    let bcr_out = scratch.path().join("out.source.json");
    write_bcr_source(&bcr_out, "rules_dx", "1.2.3").expect("write bcr");
    assert_eq!(
        fs::read_to_string(&bcr_out).expect("read bcr"),
        render_bcr_source("rules_dx", "1.2.3").expect("render")
    );
    let err = write_bcr_source(&src.join("out.source.json"), "rules_dx", "1.2.3")
        .expect_err("parent is a file");
    assert!(matches!(err, BcrError::Io(_)), "got {err:?}");
    let err_second = write_spdx(
        &scratch.path().join("missing"),
        &spdx_out,
        "dx",
        "s",
        None,
        None,
        None,
    )
    .expect_err("missing artifact");
    assert!(
        matches!(err_second, SbomError::Hash { .. }),
        "got {err_second:?}"
    );
    let missing = scratch.path().join("missing");
    assert_eq!(
        err_second.to_string(),
        format!(
            "cannot hash {}: {}",
            missing.display(),
            fs::File::open(&missing).expect_err("missing artifact")
        )
    );
    let err_third =
        write_provenance(&scratch.path().join("missing"), &prov_out, "b").expect_err("bad builder");
    assert!(
        matches!(err_third, SbomError::Builder { .. }),
        "got {err_third:?}"
    );
    let err_fourth = write_provenance(
        &scratch.path().join("missing"),
        &prov_out,
        PROVENANCE_BUILDER_RELEASE,
    )
    .expect_err("missing artifact");
    assert!(
        matches!(err_fourth, SbomError::Hash { .. }),
        "got {err_fourth:?}"
    );
}
