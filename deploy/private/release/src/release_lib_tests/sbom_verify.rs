use super::{scratch_dir, write_artifact};
use crate::{
    PROVENANCE_BUILDER_RELEASE, SbomError, bin_cannot_write, bin_error, bin_usage,
    provenance_builder_error, render_provenance, render_spdx, sbom_verify_files, write_provenance,
    write_spdx_locked,
};
use std::fs;
use std::path::Path;

const FORGED_BUILDER_ID: &str = "https://invalid.test/builder";

#[test]
fn sbom_verify_binds_digest() {
    let scratch = scratch_dir();
    let artifact = write_artifact(scratch.path(), "artifact.bin", b"hello world\n");
    let digest = dx_digest::sha256_file_hex(&artifact).expect("digest");
    let spdx = scratch.path().join("artifact.spdx.json");
    write_spdx_locked(&artifact, &spdx, "dx", "rules_dx", None, None, &[]).expect("spdx");
    let prov = scratch.path().join("artifact.prov.json");
    write_provenance(&artifact, &prov, PROVENANCE_BUILDER_RELEASE).expect("prov");
    let ok =
        sbom_verify_files(&artifact, &spdx, &prov, PROVENANCE_BUILDER_RELEASE).expect("verify");
    assert!(ok.contains("sbom OK: SPDX-2.3 + SLSA v1 bind"));
    assert!(ok.contains(&digest));
    fs::write(&spdx, b"{\"spdxVersion\": \"SPDX-3.0\"}").expect("rewrite");
    drop(
        sbom_verify_files(&artifact, &spdx, &prov, PROVENANCE_BUILDER_RELEASE)
            .expect_err("expected an error"),
    );
}

#[test]
fn sbom_verify_reads_spdx_fields_not_text() {
    let scratch = scratch_dir();
    let artifact = write_artifact(scratch.path(), "artifact.bin", b"hello world\n");
    let digest = dx_digest::sha256_file_hex(&artifact).expect("digest");
    let spdx_path = scratch.path().join("artifact.spdx.json");
    write_spdx_locked(&artifact, &spdx_path, "dx", "rules_dx", None, None, &[]).expect("spdx");
    let prov = scratch.path().join("artifact.prov.json");
    write_provenance(&artifact, &prov, PROVENANCE_BUILDER_RELEASE).expect("prov");
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&spdx_path).expect("read")).expect("json");
    let compact = serde_json::to_string(&value).expect("compact");
    assert!(
        !compact.contains("\"spdxVersion\": \"SPDX-2.3\""),
        "compact differs"
    );
    let others = scratch.path().join("artifact.prov.json");
    for (label, text, ok) in [
        ("reordered", reordered_spdx(&value), true),
        ("compact", compact, true),
        (
            "reordered wrong digest",
            reordered_spdx(&replaced_digest(&value, &digest, &"0".repeat(64))),
            false,
        ),
    ] {
        fs::write(&spdx_path, text.as_bytes()).expect("rewrite");
        let result = sbom_verify_files(&artifact, &spdx_path, &others, PROVENANCE_BUILDER_RELEASE);
        assert_eq!(result.is_ok(), ok, "{label}: {result:?}");
    }
}

fn reordered_spdx(value: &serde_json::Value) -> String {
    let entries: Vec<String> = value
        .as_object()
        .expect("object")
        .iter()
        .rev()
        .map(|(key, field)| {
            format!(
                "  {key:?}: {}",
                serde_json::to_string(field).expect("field")
            )
        })
        .collect();
    format!("{{\n{}\n}}", entries.join(",\n"))
}

#[test]
fn sbom_verify_reads_provenance_fields_not_text() {
    let scratch = scratch_dir();
    let artifact = write_artifact(scratch.path(), "artifact.bin", b"hello world\n");
    let digest = dx_digest::sha256_file_hex(&artifact).expect("digest");
    let spdx = scratch.path().join("artifact.spdx.json");
    write_spdx_locked(&artifact, &spdx, "dx", "rules_dx", None, None, &[]).expect("spdx");
    let prov = scratch.path().join("artifact.prov.json");
    let base =
        render_provenance("artifact.bin", &digest, PROVENANCE_BUILDER_RELEASE).expect("render");
    let value: serde_json::Value = serde_json::from_str(&base).expect("json");
    let with = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut copy = value.clone();
        edit(&mut copy);
        serde_json::to_string(&copy).expect("compact")
    };
    let release = PROVENANCE_BUILDER_RELEASE;
    let evil = format!("{release}.evil");
    let duplicate = base.replacen(
        "\"_type\"",
        "\"_type\": \"https://in-toto.io/Statement/v1\",\n  \"_type\"",
        1,
    );
    let cases: Vec<(&str, String, &str, Result<(), &str>)> = vec![
        ("compact", with(&|_| {}), PROVENANCE_BUILDER_RELEASE, Ok(())),
        (
            "reordered",
            reordered_spdx(&value),
            PROVENANCE_BUILDER_RELEASE,
            Ok(()),
        ),
        (
            "prefix builder",
            with(&|doc| doc["predicate"]["runDetails"]["builder"]["id"] = evil.clone().into()),
            release,
            Err("is not an allowlisted"),
        ),
        (
            "builder only in externalParameters",
            with(&|doc| {
                doc["predicate"]["runDetails"]["builder"]["id"] = "https://evil.example".into();
                doc["predicate"]["buildDefinition"]["externalParameters"]["b"] = release.into();
            }),
            release,
            Err("is not an allowlisted"),
        ),
        (
            "digest only in externalParameters",
            with(&|doc| {
                doc["predicate"]["buildDefinition"]["externalParameters"]["d"] =
                    digest.clone().into();
                doc["subject"][0]["digest"]["sha256"] = "0".repeat(64).into();
            }),
            PROVENANCE_BUILDER_RELEASE,
            Err("missing subject digest"),
        ),
        (
            "other subject name",
            with(&|doc| doc["subject"][0]["name"] = "other.bin".into()),
            PROVENANCE_BUILDER_RELEASE,
            Err("missing subject digest"),
        ),
        (
            "missing _type",
            with(&|doc| {
                drop(doc.as_object_mut().expect("object").remove("_type"));
            }),
            PROVENANCE_BUILDER_RELEASE,
            Err("missing in-toto Statement v1"),
        ),
        (
            "not json",
            "not json".to_owned(),
            PROVENANCE_BUILDER_RELEASE,
            Err("not an in-toto statement"),
        ),
        (
            "duplicate _type",
            duplicate,
            PROVENANCE_BUILDER_RELEASE,
            Err("not an in-toto statement"),
        ),
    ];
    for (label, text, builder, want) in cases {
        fs::write(&prov, text.as_bytes()).expect("write");
        let result = sbom_verify_files(&artifact, &spdx, &prov, builder);
        match want {
            Ok(()) => assert!(result.is_ok(), "{label}: {result:?}"),
            Err(part) => {
                let err = result.expect_err(label).to_string();
                assert!(err.contains(part), "{label}: want {part}, got {err}");
            }
        }
    }
}

fn replaced_digest(
    value: &serde_json::Value,
    digest: &str,
    replacement: &str,
) -> serde_json::Value {
    let text = serde_json::to_string(value).expect("compact");
    serde_json::from_str(&text.replace(digest, replacement)).expect("json")
}

#[test]
fn provenance_builder_allowlist_rejects_forgeries() {
    provenance_builder_error(PROVENANCE_BUILDER_RELEASE).expect("expected success");
    let err = provenance_builder_error(FORGED_BUILDER_ID).expect_err("forged");
    assert!(matches!(err, SbomError::Builder { .. }), "got {err:?}");
    assert_eq!(
        err.to_string(),
        format!(
            "provenance: invalid builder '{FORGED_BUILDER_ID}': want '{PROVENANCE_BUILDER_RELEASE}'"
        )
    );
    drop(provenance_builder_error("https://example.com/builder").expect_err("expected an error"));
    drop(provenance_builder_error("").expect_err("expected an error"));
    let scratch = scratch_dir();
    let src = write_artifact(scratch.path(), "artifact.bin", b"hello world\n");
    let dst = scratch.path().join("out.prov.json");
    drop(write_provenance(&src, &dst, FORGED_BUILDER_ID).expect_err("forged builder"));
    assert!(!dst.exists());
}

#[test]
fn sbom_verify_rejects_forged_builder() {
    let scratch = scratch_dir();
    let artifact = write_artifact(scratch.path(), "artifact.bin", b"hello world\n");
    let digest = dx_digest::sha256_file_hex(&artifact).expect("digest");
    let spdx = scratch.path().join("artifact.spdx.json");
    write_spdx_locked(&artifact, &spdx, "dx", "rules_dx", None, None, &[]).expect("spdx");
    let prov = scratch.path().join("forged.prov.json");
    let forged = render_provenance("artifact.bin", &digest, FORGED_BUILDER_ID).expect("render");
    fs::write(&prov, forged.as_bytes()).expect("write forged");
    drop(
        sbom_verify_files(&artifact, &spdx, &prov, PROVENANCE_BUILDER_RELEASE)
            .expect_err("expected an error"),
    );
}

#[test]
fn bin_shims_share_failure_rendering() {
    assert_eq!(
        bin_usage("release_tool spdx", "<artifact> <spdx> <prov>"),
        1i32
    );
    assert_eq!(
        bin_cannot_write(
            "release_tool notice",
            Path::new("/nope/notice.NOTICE"),
            "read-only filesystem"
        ),
        1i32
    );
    assert_eq!(bin_error("release: owner approval missing"), 1i32);
}

#[test]
fn write_spdx_fails_when_target_unwritable() {
    let scratch = scratch_dir();
    let src = write_artifact(scratch.path(), "artifact.bin", b"hello world\n");
    let err = write_spdx_locked(&src, scratch.path(), "dx", "rules_dx", None, None, &[])
        .expect_err("target is a dir");
    assert!(matches!(err, SbomError::Io(_)), "got {err:?}");
}

#[test]
fn sbom_verify_rejects_broken_bindings() {
    let scratch = scratch_dir();
    let artifact = write_artifact(scratch.path(), "artifact.bin", b"hello world\n");
    let digest = dx_digest::sha256_file_hex(&artifact).expect("digest");
    let zeros = "0".repeat(digest.len());
    let spdx_ok = scratch.path().join("ok.spdx.json");
    write_spdx_locked(&artifact, &spdx_ok, "dx", "rules_dx", None, None, &[]).expect("spdx ok");
    let prov_ok = scratch.path().join("ok.prov.json");
    write_provenance(&artifact, &prov_ok, PROVENANCE_BUILDER_RELEASE).expect("prov ok");
    let spdx_bad = scratch.path().join("bad.spdx.json");
    fs::write(
        &spdx_bad,
        render_spdx("artifact.bin", &zeros, "dx", "rules_dx").expect("render"),
    )
    .expect("spdx bad");
    let err = sbom_verify_files(&artifact, &spdx_bad, &prov_ok, PROVENANCE_BUILDER_RELEASE)
        .expect_err("spdx digest");
    assert!(matches!(err, SbomError::Spdx(_)), "got {err:?}");
    assert!(
        err.to_string().contains("SPDX missing artifact digest"),
        "got {err}"
    );
    let prov_text = fs::read_to_string(&prov_ok).expect("prov text");
    for (variant, want) in [
        (
            prov_text.replace(
                "https://in-toto.io/Statement/v1",
                "https://in-toto.io/Statement/v2",
            ),
            "provenance missing in-toto Statement v1",
        ),
        (
            prov_text.replace(
                "https://slsa.dev/provenance/v1",
                "https://slsa.dev/provenance/v2",
            ),
            "provenance missing SLSA v1 predicate",
        ),
        (
            prov_text.replace(&digest, &zeros),
            "provenance missing subject digest",
        ),
    ] {
        let path = scratch.path().join("variant.prov.json");
        fs::write(&path, variant).expect("variant");
        let err_second = sbom_verify_files(&artifact, &spdx_ok, &path, PROVENANCE_BUILDER_RELEASE)
            .expect_err(want);
        assert!(
            matches!(err_second, SbomError::Provenance(_)),
            "got {err_second:?}"
        );
        assert!(
            err_second.to_string().contains(want),
            "want {want}, got {err_second}"
        );
    }
    let path = scratch.path().join("garbage.prov.json");
    fs::write(&path, "not json").expect("garbage");
    let err_third = sbom_verify_files(&artifact, &spdx_ok, &path, PROVENANCE_BUILDER_RELEASE)
        .expect_err("garbage provenance");
    assert!(
        matches!(err_third, SbomError::ProvenanceJson(_)),
        "got {err_third:?}"
    );
    assert!(
        err_third
            .to_string()
            .starts_with("provenance is not an in-toto statement: "),
        "got {err_third}"
    );
    let err_fourth = sbom_verify_files(&artifact, &path, &prov_ok, PROVENANCE_BUILDER_RELEASE)
        .expect_err("garbage spdx");
    assert!(
        matches!(err_fourth, SbomError::SpdxJson(_)),
        "got {err_fourth:?}"
    );
    let missing = scratch.path().join("missing.spdx.json");
    let err_fifth = sbom_verify_files(&artifact, &missing, &prov_ok, PROVENANCE_BUILDER_RELEASE)
        .expect_err("missing spdx");
    assert!(matches!(err_fifth, SbomError::Io(_)), "got {err_fifth:?}");
}
