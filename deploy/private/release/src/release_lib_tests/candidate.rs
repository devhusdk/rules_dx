use super::{scratch_dir, write_artifact};
use crate::{
    BcrError, PathIoError, bcr_candidate_error, bcr_integrity_of_digest, bcr_source_url,
    bcr_strip_prefix, render_bcr_source_for_digest, write_bcr_source_for_archive,
};
use std::fs;
use std::io::ErrorKind;

#[test]
fn bcr_integrity_comes_from_the_archive_sha256() {
    let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
    assert_eq!(
        bcr_integrity_of_digest(digest).expect("integrity"),
        "sha256-qUiQTy8PR5uPgZdpSzAYSw0u0cHNKh7A+4XSmaGSpEc="
    );
    assert!(matches!(
        bcr_integrity_of_digest(""),
        Err(BcrError::InvalidDigest {
            digest: _digest,
            source: _source
        })
    ));
    drop(bcr_integrity_of_digest("xyz").expect_err("expected an error"));
    drop(bcr_integrity_of_digest(&"0".repeat(63)).expect_err("expected an error"));
    drop(bcr_integrity_of_digest(&"0".repeat(64)).expect("expected success"));
    drop(
        bcr_integrity_of_digest("A948904F2F0F479B8F8197694B30184B0D2ED1C1CD2A1EC0FB85D299A192A447")
            .expect_err("uppercase digest"),
    );
}

#[test]
fn candidate_source_metadata_comes_from_one_sha() {
    let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
    let text = render_bcr_source_for_digest("rules_dx", "1.2.3-rc1", digest).expect("candidate");
    assert_eq!(
        text,
        "{\n  \"docs_url\": \"https://github.com/devhusdk/rules_dx/releases/download/v1.2.3-rc1/rules_dx-1.2.3-rc1.docs.tar.gz\",\n  \"integrity\": \"sha256-qUiQTy8PR5uPgZdpSzAYSw0u0cHNKh7A+4XSmaGSpEc=\",\n  \"strip_prefix\": \"rules_dx-1.2.3-rc1\",\n  \"url\": \"https://github.com/devhusdk/rules_dx/releases/download/v1.2.3-rc1/rules_dx-1.2.3-rc1.tar.gz\"\n}\n"
    );
    bcr_candidate_error(&text, "rules_dx", "1.2.3-rc1", digest).expect("self-validates");
    assert_eq!(
        bcr_source_url("rules_dx", "1.2.3"),
        "https://github.com/devhusdk/rules_dx/releases/download/v1.2.3/rules_dx-1.2.3.tar.gz"
    );
    assert_eq!(bcr_strip_prefix("rules_dx", "1.2.3"), "rules_dx-1.2.3");
}

#[test]
fn candidate_metadata_rejects_shape_versions_and_foreign_modules() {
    let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
    assert!(matches!(
        render_bcr_source_for_digest("other", "1.2.3", digest),
        Err(BcrError::InvalidModule { .. })
    ));
    assert!(matches!(
        render_bcr_source_for_digest("rules_dx", "0.0.0", digest),
        Err(BcrError::UnpublishableVersion)
    ));
    for bad in ["", "v1", "1.2", "1.2.3.4", "1..3", ".2.3"] {
        assert!(
            render_bcr_source_for_digest("rules_dx", bad, digest).is_err(),
            "version {bad:?} must fail"
        );
    }
}

#[test]
fn candidate_source_rejects_a_swapped_archive_digest() {
    let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
    let text = render_bcr_source_for_digest("rules_dx", "1.2.3-rc1", digest).expect("candidate");
    let zeros = "0".repeat(64);
    let error = bcr_candidate_error(&text, "rules_dx", "1.2.3-rc1", &zeros).expect_err("swapped");
    assert!(matches!(error, BcrError::IntegrityMismatch { .. }));
    let error_second = error.to_string();
    assert!(
        error_second.contains("integrity mismatch"),
        "got {error_second}"
    );
    assert!(
        error_second.contains("immutable version artifacts"),
        "got {error_second}"
    );
}

#[test]
fn candidate_source_rejects_wrong_prefix_and_url() {
    let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
    let text = render_bcr_source_for_digest("rules_dx", "1.2.3-rc1", digest).expect("candidate");
    let error = bcr_candidate_error(&text, "rules_dx", "1.2.4", digest).expect_err("wrong version");
    assert!(matches!(error, BcrError::StripPrefixMismatch { .. }));
    assert!(
        error.to_string().contains("strip_prefix mismatch"),
        "got {error}"
    );
    let other_module =
        render_bcr_source_for_digest("rules_dx", "1.2.3-rc1", digest).expect("candidate");
    let error_third = bcr_candidate_error(&other_module, "other_rules", "1.2.3-rc1", digest)
        .expect_err("wrong module");
    assert!(
        error_third.to_string().contains("strip_prefix mismatch"),
        "got {error_third}"
    );
    let tampered = text.replace("v1.2.3-rc1/rules_dx-1.2.3-rc1", "v9.9.9/rules_dx-9.9.9");
    let error_fourth =
        bcr_candidate_error(&tampered, "rules_dx", "1.2.3-rc1", digest).expect_err("tampered");
    assert!(matches!(error_fourth, BcrError::UrlMismatch { .. }));
    assert!(
        error_fourth.to_string().contains("url mismatch"),
        "got {error_fourth}"
    );
}

#[test]
fn interrupted_candidate_publication_fails_closed() {
    let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
    let text = render_bcr_source_for_digest("rules_dx", "1.2.3-rc1", digest).expect("candidate");
    let cut = text.len().div_euclid(2);
    let error = bcr_candidate_error(
        text.get(..cut).expect("string slice within bounds"),
        "rules_dx",
        "1.2.3-rc1",
        digest,
    )
    .expect_err("truncated");
    assert!(matches!(error, BcrError::SourceNotJson(_)));
    assert!(error.to_string().contains("not JSON"), "got {error}");
    let error_fifth =
        bcr_candidate_error("{}", "rules_dx", "1.2.3-rc1", digest).expect_err("empty object");
    assert!(
        error_fifth.to_string().contains("integrity mismatch"),
        "got {error_fifth}"
    );
    let error_sixth =
        bcr_candidate_error(&text, "rules_dx", "1.2.3-rc1", "not-hex").expect_err("bad digest");
    assert!(matches!(error_sixth, BcrError::InvalidDigest { .. }));
    assert!(
        error_sixth.to_string().contains("invalid sha256 digest"),
        "got {error_sixth}"
    );
}

#[test]
fn write_candidate_source_round_trips_the_archive() {
    let scratch = scratch_dir();
    let src = write_artifact(scratch.path(), "candidate.tar.gz", b"candidate bytes\n");
    let digest = dx_digest::sha256_file_hex(&src).expect("digest");
    let dst = scratch.path().join("candidate.source.json");
    let integrity = write_bcr_source_for_archive(&dst, "1.2.3-rc1", &src).expect("write");
    assert_eq!(
        integrity,
        bcr_integrity_of_digest(&digest).expect("integrity")
    );
    let text = fs::read_to_string(&dst).expect("read");
    bcr_candidate_error(&text, "rules_dx", "1.2.3-rc1", &digest).expect("validates");
    let err = write_bcr_source_for_archive(&dst, "0.0.0", &src).expect_err("0.0.0");
    assert!(matches!(err, BcrError::UnpublishableVersion), "got {err:?}");
    let missing = scratch.path().join("missing");
    let err_second =
        write_bcr_source_for_archive(&dst, "1.2.3-rc1", &missing).expect_err("missing");
    assert!(
        matches!(&err_second, BcrError::Hash { path, source }
            if path == &missing && source.kind() == ErrorKind::NotFound),
        "got {err_second:?}"
    );
    assert!(
        err_second.to_string().starts_with("cannot hash "),
        "got {err_second}"
    );
    let err_third = write_bcr_source_for_archive(&src.join("out.source.json"), "1.2.3-rc1", &src)
        .expect_err("parent is a file");
    assert!(
        matches!(err_third, BcrError::Io(PathIoError::Write { .. })),
        "got {err_third:?}"
    );
    assert!(
        err_third.to_string().starts_with("cannot write "),
        "got {err_third}"
    );
}
