use super::*;
extern crate alloc;

use alloc::collections::BTreeMap;
use core::error::Error;
use core::iter;
use core::slice;
use std::fs;
use std::io::ErrorKind;

const FORGED_BUILDER_ID: &str = "https://invalid.test/builder";
const SHA: &str = "a948904f2f0f479b8f8197694b30184b0d2ed1c1";
const OTHER: &str = "b948904f2f0f479b8f8197694b30184b0d2ed1c1";
const FIXTURE_WORDS_A: &str = "Fixture words for demo-lib-a (MIT placeholder).\n";
const FIXTURE_WORDS_B: &str = "Fixture words for demo-lib-b (Apache-2.0 placeholder).\n";

#[test]
fn lock_entries_read_each_ecosystem() {
    let npm = r#"{"lockfileVersion":3,"packages":{"":{},"node_modules/a":{"version":"1.0.0"}}}"#;
    let entries = lock_entries("npm", npm).expect("npm");
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (entries[0].package.as_str(), entries[0].version.as_str()),
        ("a", "1.0.0")
    );
    let go = "module m\n\ngo 1.22\n\nrequire github.com/x/y v1.2.3\n";
    let entries_second = lock_entries("go", go).expect("go");
    assert_eq!(entries_second[0].set, "go");
    let err = lock_entries("cargo", "").expect_err("cargo is not a lock kind");
    assert!(matches!(err, SbomError::LockKind { .. }), "got {err:?}");
    assert_eq!(
        err.to_string(),
        "unknown lock kind 'cargo': want npm, go, maven or pip"
    );
    let err_second = lock_entries("npm", "not json").expect_err("bad npm lock");
    assert!(
        matches!(err_second, SbomError::Lock(_)),
        "got {err_second:?}"
    );
}

#[test]
fn lock_entries_render_as_package_urls() {
    let go = "module m\n\ngo 1.22\n\nrequire github.com/x/y v1.2.3\n";
    let entries = lock_entries("go", go).expect("go");
    let text = render_spdx_with_crates("a", "00", "a", "s", &entries).expect("render");
    assert!(text.contains("pkg:golang/github.com/x/y@v1.2.3"), "{text}");
}

fn scratch_dir() -> dx_test_scratch::TempDir {
    dx_test_scratch::scratch("dx-release-lib-").expect("scratch")
}

fn write_artifact(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, data).expect("write artifact");
    path
}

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
    let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
    let text = render_spdx("artifact.bin", digest, "dx", "rules_dx").expect("render");
    assert!(text.ends_with('\n'));
    assert!(!text.ends_with("\r\n"));
    let value: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(value["spdxVersion"], serde_json::json!("SPDX-2.3"));
    assert_eq!(value["dataLicense"], serde_json::json!("CC0-1.0"));
    assert_eq!(value["SPDXID"], serde_json::json!("SPDXRef-DOCUMENT"));
    assert_eq!(value["name"], serde_json::json!("dx-artifact.bin"));
    assert_eq!(
        value["documentNamespace"],
        serde_json::json!(format!(
            "https://github.com/devhusdk/rules_dx/releases/artifact.bin-{digest}"
        ))
    );
    assert!(text.contains("\"filesAnalyzed\": false"));
    assert!(text.contains(&format!("pkg:generic/dx@{digest}")));
    assert!(text.contains("Organization: rules_dx"));
    assert!(!text.contains("verificationCode"), "{text}");
    assert!(!text.contains("packageVerificationCode"), "{text}");
    assert!(!text.contains("null"), "{text}");
    assert_eq!(
        value["relationships"],
        serde_json::json!([{
            "relatedSpdxElement": "SPDXRef-Package",
            "relationshipType": "DESCRIBES",
            "spdxElementId": "SPDXRef-DOCUMENT",
        }])
    );
}

#[test]
fn spdx_lists_inventory_crates() {
    let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
    let manifest = "zed|cargo|2.0.0|MIT||\nalpha|cargo|1.0.0|MIT OR Apache-2.0||\n";
    let crates = parse_notice_manifest(manifest).expect("manifest");
    let text =
        render_spdx_with_crates("artifact.bin", digest, "dx", "rules_dx", &crates).expect("render");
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
            "SPDXRef-Crate-alpha-1.0.0",
            "SPDXRef-Crate-zed-2.0.0"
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
    assert_eq!(rels[2]["relatedSpdxElement"], "SPDXRef-Crate-zed-2.0.0");
    assert_eq!(dx_sbom_schema::spdx_errors(&text), Vec::<String>::new());
}

#[test]
fn spdx_lists_runtimes_with_file_hashes() {
    let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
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
    let text =
        render_spdx_full("artifact.bin", digest, "dx", "rules_dx", &[], &records).expect("render");
    let value: serde_json::Value = serde_json::from_str(&text).expect("json");
    let packages = value["packages"].as_array().expect("packages");
    assert_eq!(packages.len(), 3);
    assert_eq!(packages[1]["name"], "libc");
    assert_eq!(packages[1]["supplier"], "Organization: fixture");
    assert!(
        packages[1]["comment"]
            .as_str()
            .unwrap()
            .contains("operating system")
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
        render_spdx_full("artifact.bin", digest, "dx", "rules_dx", &[], &[]).expect("render"),
        render_spdx("artifact.bin", digest, "dx", "rules_dx").expect("render")
    );
}

#[test]
fn release_spdx_passes_spdx_2_3_schema() {
    let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
    let text = render_spdx("artifact.bin", digest, "dx", "rules_dx").expect("render");
    assert_eq!(dx_sbom_schema::spdx_errors(&text), Vec::<String>::new());
}

#[test]
fn provenance_bytes_match_python_golden() {
    let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
    let text =
        render_provenance("artifact.bin", digest, PROVENANCE_BUILDER_RELEASE).expect("render");
    assert!(text.ends_with('\n'));
    let value: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(
        value["_type"],
        serde_json::json!("https://in-toto.io/Statement/v1")
    );
    assert_eq!(
        value["predicateType"],
        serde_json::json!("https://slsa.dev/provenance/v1")
    );
    assert_eq!(
        value["subject"][0]["digest"]["sha256"],
        serde_json::json!(digest)
    );
    assert_eq!(
        value["subject"][0]["name"],
        serde_json::json!("artifact.bin")
    );
    assert_eq!(
        value["predicate"]["runDetails"]["builder"]["id"],
        serde_json::json!(PROVENANCE_BUILDER_RELEASE)
    );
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
    let digest = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
    let text = render_spdx("artifact.bin", digest, "dx", "caf\u{e9}").expect("render");
    assert!(text.contains("caf\\u00e9"));
    assert!(!text.contains("caf\u{e9}"));
    let astral = render_bcr_source("rules_dx\u{1F600}", "1.2.3").expect("render");
    assert!(astral.contains("\\ud83d\\ude00"));
    assert_eq!(dx_fingerprint::ensure_ascii("caf\u{e9}"), "caf\\u00e9");
    let value = serde_json::json!({"name": "caf\u{e9}"});
    let central = dx_fingerprint::to_json_ascii_pretty(&value).expect("central pretty");
    assert!(central.contains("caf\\u00e9"));
    assert_eq!(pretty_json(&value).expect("render"), central);
}

#[test]
fn bcr_render_errors_keep_their_source() {
    let tuple_keys = BTreeMap::from([((1u8, 2u8), "pair")]);
    let error = BcrError::Render(
        pretty_json(&tuple_keys).expect_err("tuple keys are not JSON object keys"),
    );
    let text = error.to_string();
    assert!(text.starts_with("cannot render JSON: "), "{text}");
    assert!(text.contains("key must be a string"), "{text}");
    assert!(Error::source(&error).is_some());
}

#[test]
fn write_helpers_round_trip_digests() {
    let scratch = scratch_dir();
    let src = write_artifact(scratch.path(), "artifact.bin", b"hello world\n");
    let digest = dx_digest::sha256_file_hex(&src).expect("digest");
    let spdx_out = scratch.path().join("out.spdx.json");
    write_spdx_locked(&src, &spdx_out, "dx", "rules_dx", None, None, &[]).expect("write spdx");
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
    let err_second = write_spdx_locked(
        &scratch.path().join("missing"),
        &spdx_out,
        "dx",
        "s",
        None,
        None,
        &[],
    )
    .expect_err("missing artifact");
    assert!(
        matches!(err_second, SbomError::Hash { .. }),
        "got {err_second:?}"
    );
    assert!(
        err_second.to_string().starts_with("cannot hash "),
        "got {err_second}"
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

#[test]
fn bcr_dry_run_matches_shell() {
    let out = render_bcr_dry_run("rules_dx", "0.0.0", &["/tmp/a.spdx.json".to_owned()]);
    assert!(out.contains("bcr: dry run (BCR_DRY_RUN=1); would submit, submitting nothing:"));
    assert!(out.contains("  module: rules_dx"));
    assert!(out.contains("  version: 0.0.0"));
    assert!(out.contains("  input: a.spdx.json (/tmp/a.spdx.json)"));
    assert!(out.contains(
        "  submit: bcr job in .github/workflows/release-consumer.yml (bazel-contrib/publish-to-bcr)"
    ));
    assert!(out.contains("presubmit: bazel test @rules_dx//..."));
    let ok = bcr_run("rules_dx", "0.0.0", &[], true).expect("dry");
    assert!(ok.contains("would submit, submitting nothing"));
    let err = bcr_run("other", "0.0.0", &[], true).expect_err("other");
    assert!(matches!(err, BcrError::InvalidModule { .. }), "got {err:?}");
    for version in ["0.0.0", "1.2.3"] {
        let err_fifth =
            bcr_run("rules_dx", version, &["/x/y.json".to_owned()], false).expect_err(version);
        assert!(
            matches!(err_fifth, BcrError::SubmittedByWorkflow),
            "got {err_fifth:?}"
        );
        assert!(
            err_fifth.to_string().contains("release-consumer.yml"),
            "{err_fifth}"
        );
    }
}

#[test]
fn bcr_run_rejects_other_names() {
    for module in ["rules_dxx", "rules_dx_", "rules_dx_rust", "other"] {
        let err = bcr_run(module, "0.0.0", &[], true).expect_err(module);
        assert!(
            matches!(err, BcrError::InvalidModule { .. }),
            "{module}: {err:?}"
        );
        assert!(
            err.to_string().contains("want 'rules_dx'"),
            "{module}: {err}"
        );
    }
}

#[test]
fn bcr_submit_record_needs_success_and_a_bcr_pull_request() {
    let url = "https://github.com/bazelbuild/bazel-central-registry/pull/123";
    let ok = bcr_submit_record("rules_dx@1.2.3", "success", url);
    assert_eq!(ok.state, OpState::Executed);
    assert_eq!(ok.detail, url);
    for (result, pull) in [
        ("failure", url),
        ("cancelled", url),
        ("success", ""),
        ("success", "https://example.com/pull/1"),
    ] {
        let record = bcr_submit_record("rules_dx@1.2.3", result, pull);
        assert_eq!(record.state, OpState::Failed, "{result} {pull}");
    }
    assert!(
        bcr_submit_record("s", "failure", "")
            .detail
            .contains("failure")
    );
    let skipped = bcr_submit_record("rules_dx@1.2.3", "skipped", "");
    assert_eq!(skipped.state, OpState::NotAuthorized);
    assert!(
        skipped.detail.contains("BCR_REGISTRY_FORK"),
        "{}",
        skipped.detail
    );
}

#[test]
fn signing_dry_run_matches_shell() {
    let assets = ["/tmp/a.bin".to_owned()];
    let pin = CosignPin::new("/nonexistent/cosign", "v9.8.7", "0");
    let outdir = Path::new("/out");
    let out = render_signing_dry_run("IDENT", "ISSUER", &assets, pin.version, outdir);
    assert!(
        out.contains("signing: dry run (RELEASE_SIGN_DRY_RUN=1); would sign, publishing nothing:")
    );
    assert!(out.contains(&format!("trust root: {SIGNING_TRUST_ROOT}")));
    let bundle = outdir.join("a.bin.bundle").to_string_lossy().into_owned();
    assert!(out.contains(&format!(
        "cosign sign-blob --yes --bundle {bundle} /tmp/a.bin"
    )));
    assert!(out.contains(&format!(
        "gh attestation create /tmp/a.bin --bundle {bundle}"
    )));
    assert!(out.contains("cosign verify-blob"));
    assert!(out.contains("cosign: v9.8.7 "));
    assert!(out.contains(SIGNING_BUNDLE_MEDIA_TYPE));
    let err = signing_run("", "ISSUER", &assets, true, &pin, outdir).expect_err("no identity");
    assert!(matches!(err, SigningError::NoIdentity), "got {err:?}");
    assert_eq!(
        err.to_string(),
        "signing: missing SIGNING_IDENTITY (owner-approved release workflow identity)"
    );
    let err_second = signing_run("ID", "ISS", &[], true, &pin, outdir).expect_err("no assets");
    assert!(
        matches!(err_second, SigningError::NoAssets),
        "got {err_second:?}"
    );
    assert_eq!(
        err_second.to_string(),
        "signing: need at least one artifact"
    );
    let err_third =
        signing_run("ID", "ISS", &assets, false, &pin, outdir).expect_err("missing cosign");
    assert!(
        matches!(err_third, SigningError::Pin(_)),
        "got {err_third:?}"
    );
    assert!(
        err_third
            .to_string()
            .contains("cannot hash cosign at /nonexistent/cosign"),
        "got {err_third}"
    );
    let ok = signing_run("ID", "ISS", &assets, true, &pin, outdir).expect("dry");
    assert!(ok.contains("would sign, publishing nothing"));
}

#[test]
fn release_dry_run_matches_shell() {
    let out = render_release_dry_run("v0.0.0-dryrun", "0");
    assert!(out.contains("release: dry run (RELEASE_DRY_RUN=1)"));
    assert!(out.contains("never creates or pushes tags"));
    assert!(out.contains("publishing nothing"));
    assert!(out.contains("dx_verify"));
    assert!(out.contains("notice_demo"));
    assert!(out.contains("release_artifacts"));
    assert!(out.contains("subject digest equal to artifact sha256"));
    assert!(out.contains("signed alongside the SBOM pair"));
    let package = out.find("release_artifacts").expect("packaging step");
    let notice = out.find("notice_demo").expect("notice step");
    let sign = out.find("signing_demo").expect("sign step");
    let draft = out.find("github_draft").expect("draft step");
    assert!(package < notice);
    assert!(notice < sign);
    assert!(sign < draft);
    let ok = release_run("v0.0.0-dryrun", None, "0", true, git_unread).expect("dry");
    assert!(ok.contains("would release, publishing nothing"));
    assert!(matches!(
        release_run("v1.2.3", Some(SHA), "0", false, git_unread),
        Err(TagError::NotApproved)
    ));
    assert!(matches!(
        release_run("v0.0.0-dryrun", Some(SHA), "1", false, git_unread),
        Err(TagError::PlaceholderTag)
    ));
    assert_eq!(
        release_live_records("v1.2.3", Some(SHA), "1", || Ok(git_state(
            true,
            SHA,
            Some(SHA)
        )))
        .expect("records"),
        vec![OpRecord::new(
            "tag-local",
            "v1.2.3",
            OpState::Failed,
            "release: tree is dirty; release requires a clean tree"
        )]
    );
    assert_eq!(
        release_live_records("v1.2.3", Some(SHA), "1", || Ok(git_state(false, SHA, None)))
            .expect("records"),
        vec![OpRecord::new(
            "tag-local",
            "v1.2.3",
            OpState::Failed,
            "release: local tag v1.2.3 missing; push it beforehand with owner approval (this program never creates tags)"
        )]
    );
    let live = release_run("v1.2.3", Some(SHA), "1", false, || {
        Ok(git_state(false, SHA, Some(SHA)))
    })
    .expect("live");
    assert!(live.contains("release-ledger/v1"));
}

#[test]
fn release_run_needs_a_valid_candidate_before_reading_git() {
    let error = release_run("v1.2.3", None, "1", false, git_unread).expect_err("no commit");
    assert!(matches!(error, TagError::NoCommit { .. }));
    assert!(
        error.to_string().contains("needs the candidate commit"),
        "{error}"
    );
    let error_second =
        release_run("1.2.3", Some(SHA), "1", false, git_unread).expect_err("no v prefix");
    assert!(matches!(error_second, TagError::NotVPrefixed { .. }));
    assert!(
        error_second.to_string().contains("must be v<SemVer>"),
        "{error_second}"
    );
    let error_third =
        release_run("v1.2", Some(SHA), "1", false, git_unread).expect_err("bad version");
    assert!(matches!(
        error_third,
        TagError::Candidate(CandidateError::Bcr(BcrError::InvalidVersion { .. }))
    ));
    assert!(
        error_third
            .to_string()
            .starts_with("release: bcr: invalid version '1.2'"),
        "{error_third}"
    );
    let error_fourth =
        release_run("v1.2.3", Some("a948904"), "1", false, git_unread).expect_err("short");
    assert!(
        error_fourth.to_string().contains("invalid commit"),
        "{error_fourth}"
    );
    let upper = SHA.to_uppercase();
    let error_fifth =
        release_run("v1.2.3", Some(&upper), "1", false, git_unread).expect_err("upper");
    assert!(matches!(
        error_fifth,
        TagError::Candidate(CandidateError::InvalidCommit { .. })
    ));
    assert!(
        error_fifth.to_string().contains("invalid commit"),
        "{error_fifth}"
    );
}

#[test]
fn release_run_rejects_a_stale_head() {
    assert_eq!(
        release_live_records("v1.2.3", Some(SHA), "1", || Ok(git_state(
            false,
            OTHER,
            Some(SHA)
        )))
        .expect("records"),
        vec![OpRecord::new(
            "tag-local",
            "v1.2.3",
            OpState::Failed,
            &format!(
                "release: HEAD is {OTHER}, candidate is {SHA}; check out the candidate commit"
            )
        )]
    );
}

#[test]
fn release_run_rejects_a_local_tag_pointing_elsewhere() {
    assert_eq!(
        release_live_records("v1.2.3", Some(SHA), "1", || Ok(git_state(
            false,
            SHA,
            Some(OTHER)
        )))
        .expect("records"),
        vec![OpRecord::new(
            "tag-local",
            "v1.2.3",
            OpState::Failed,
            &format!("release: local tag v1.2.3 points at {OTHER}, candidate is {SHA}")
        )]
    );
}

fn git_unread_panic() -> ! {
    panic!("git state read before the dry-run, approval, or placeholder gate")
}

fn git_unread() -> Result<GitState, CandidateError> {
    git_unread_panic()
}

#[test]
#[should_panic(expected = "git state read")]
fn release_reads_git_after_the_gates() {
    drop(release_run("v1.2.3", Some(SHA), "1", false, git_unread));
}

fn git_state(tree_dirty: bool, head: &str, tag: Option<&str>) -> GitState {
    GitState {
        tree_dirty,
        head: head.to_owned(),
        tag_commit: tag.map(str::to_owned),
    }
}

#[test]
fn release_git_error_blocks_live_release() {
    assert_eq!(
        release_live_records("v1.2.3", Some(SHA), "1", || Err(CandidateError::BadHead {
            head: "x".to_owned()
        }))
        .expect("records"),
        vec![OpRecord::new(
            "tag-local",
            "v1.2.3",
            OpState::Failed,
            "release: cannot read git state: HEAD is \"x\""
        )]
    );
}

#[test]
fn release_live_prints_one_ledger() {
    let live = release_run("v1.2.3", Some(SHA), "1", false, || {
        Ok(git_state(false, SHA, Some(SHA)))
    })
    .expect("live");
    let value: serde_json::Value = serde_json::from_str(&live).expect("json");
    assert_eq!(value["schema"], "release-ledger/v1");
    assert_eq!(value["records"][0]["operation"], "tag-local");
    assert_eq!(value["records"][0]["state"], "validated");
    assert!(live.contains(&format!("clean tree, HEAD and local tag at {SHA}")));
    assert!(!live.contains("executed no release step"));
}

#[test]
fn release_remote_record_validates_or_fails() {
    let candidate = candidate::Candidate::new("1.2.3", SHA).expect("candidate");
    let ok = release_remote_record(&candidate, Ok(format!("{SHA}\trefs/tags/v1.2.3\n")));
    assert_eq!(ok.operation, "tag-remote");
    assert_eq!(ok.state, OpState::Validated);
    let bad = release_remote_record(&candidate, Ok(format!("{OTHER}\trefs/tags/v1.2.3\n")));
    assert_eq!(bad.state, OpState::Failed);
    assert!(bad.detail.contains("points at"));
    let err = release_remote_record(&candidate, Err(ls_remote_failed("fatal: offline")));
    assert_eq!(err.state, OpState::Failed);
    assert!(err.detail.contains("fatal: offline"));
}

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

#[test]
fn remote_tag_error_fails_closed_without_network_or_tag() {
    let candidate = candidate::Candidate::new("1.2.3", SHA).expect("candidate");
    let output = format!("{SHA}\trefs/tags/v1.2.3\n");
    assert_eq!(
        release_remote_error(&candidate, Ok(output.clone())).expect("remote"),
        SHA
    );
    let error = release_remote_error(&candidate, Err(ls_remote_failed("fatal: unable to access")))
        .expect_err("no network");
    assert!(matches!(error, TagError::RemoteUnreadable { .. }));
    let error_second = error.to_string();
    assert!(
        error_second.contains("cannot verify remote tag v1.2.3"),
        "got {error_second}"
    );
    assert!(
        error_second.contains("fatal: unable to access"),
        "got {error_second}"
    );
    assert!(error_second.contains(RELEASE_REMOTE), "got {error_second}");
    assert!(
        error_second.contains("never creates or pushes tags"),
        "got {error_second}"
    );
    let other = candidate::Candidate::new("9.9.9", SHA).expect("candidate");
    let error_third = release_remote_error(&other, Ok(output)).expect_err("missing tag");
    assert!(matches!(
        error_third,
        TagError::RemoteTag {
            source: CandidateError::NoRemoteTag { .. },
            remote: _remote
        }
    ));
    let error_fourth = error_third.to_string();
    assert!(
        error_fourth.contains("remote has no tag v9.9.9"),
        "got {error_fourth}"
    );
    assert!(!error_fourth.contains("origin"), "got {error_fourth}");
}

#[test]
fn remote_tag_error_rejects_a_tag_pointing_elsewhere() {
    let candidate = candidate::Candidate::new("1.2.3", SHA).expect("candidate");
    let output = format!("{OTHER}\trefs/tags/v1.2.3\n");
    let error = release_remote_error(&candidate, Ok(output)).expect_err("elsewhere");
    assert!(matches!(error, TagError::RemoteMismatch { .. }));
    assert_eq!(
        error.to_string(),
        format!(
            "release: remote tag v1.2.3 points at {OTHER}, candidate is {SHA} (git ls-remote --tags {RELEASE_REMOTE})"
        )
    );
    let error_fifth =
        release_remote_error(&candidate, Ok("garbage\n".to_owned())).expect_err("malformed");
    assert!(
        error_fifth.to_string().contains("malformed"),
        "got {error_fifth}"
    );
}

fn ls_remote_failed(detail: &str) -> GitError {
    GitError::Exit {
        command: "git ls-remote".to_owned(),
        detail: detail.to_owned(),
    }
}

#[test]
fn release_errors_keep_their_sources() {
    use core::error::Error as _;
    let error =
        TagError::Candidate(candidate::Candidate::new("0.0.0", SHA).expect_err("unpublishable"));
    assert_eq!(
        error.to_string(),
        "release: bcr: version 0.0.0 is unpublishable (shape check only); candidate source metadata needs an owner-approved SemVer release version"
    );
    let bcr = error
        .source()
        .and_then(|source| source.source())
        .and_then(|source| source.downcast_ref::<BcrError>());
    assert!(matches!(bcr, Some(BcrError::UnpublishableVersion)));
    let digest = bcr_integrity_of_digest("xyz").expect_err("digest");
    assert!(digest.source().is_some());
    let error_sixth = ReleaseError::from(TagError::RemoteUnreadable {
        tag: "v1.2.3".to_owned(),
        remote: RELEASE_REMOTE,
        source: ls_remote_failed("fatal: offline"),
    });
    let git = error_sixth
        .source()
        .and_then(|source| source.source())
        .and_then(|source| source.downcast_ref::<GitError>());
    assert!(matches!(git, Some(GitError::Exit { .. })));
    let error_second = ReleaseError::Io {
        tool: "source_archive",
        source: path_io::read(Path::new("/nonexistent/pins.bzl")).expect_err("missing"),
    };
    assert!(
        error_second
            .to_string()
            .starts_with("source_archive: cannot read /nonexistent/pins.bzl: "),
        "{error_second}"
    );
    assert!(error_second.source().is_some());
}

#[test]
fn release_error_passes_ledger_and_publish_messages_through() {
    use core::error::Error as _;

    let error = ReleaseError::from(LedgerError::GhFailed {
        stderr: "gh: release not found".to_owned(),
    });
    assert!(matches!(
        error,
        ReleaseError::Ledger(LedgerError::GhFailed { .. })
    ));
    assert_eq!(error.to_string(), "gh: release not found");
    let ledger = error
        .source()
        .and_then(|source| source.downcast_ref::<LedgerError>());
    assert!(matches!(ledger, Some(LedgerError::GhFailed { .. })));
    let error_third = ReleaseError::from(PublishError::NoBcrLog);
    assert!(matches!(
        error_third,
        ReleaseError::Publish(PublishError::NoBcrLog)
    ));
    assert_eq!(
        error_third.to_string(),
        "publish dry-run: no BCR dry-run log"
    );
    let publish = error_third
        .source()
        .and_then(|source| source.downcast_ref::<PublishError>());
    assert!(matches!(publish, Some(PublishError::NoBcrLog)));
    let missing = ReleaseError::MissingFlag { name: "--matrix" };
    assert_eq!(
        missing.to_string(),
        "publish_dry_run_check: missing required --matrix <path>"
    );
    assert!(missing.source().is_none());
    assert!(ReleaseError::BadApprove.source().is_none());
}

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
fn signing_argv_pins_bundle_and_version() {
    fn after<'argv>(argv: &'argv [String], flag: &str) -> Option<&'argv str> {
        let at = argv.iter().position(|arg| arg == flag)?;
        argv.get(at + 1).map(String::as_str)
    }
    let sign = signing_sign_argv("/pin/cosign", "/tmp/a.bin", "a.bin.bundle");
    assert_eq!(sign.first().map(String::as_str), Some("/pin/cosign"));
    assert!(sign.contains(&"sign-blob".to_owned()));
    assert_eq!(after(&sign, "--bundle"), Some("a.bin.bundle"));
    assert!(sign.contains(&"/tmp/a.bin".to_owned()));
    let verify = signing_verify_argv(
        "/pin/cosign",
        "/tmp/a.bin",
        "a.bin.bundle",
        "IDENT",
        "ISSUER",
    );
    assert_eq!(verify.first().map(String::as_str), Some("/pin/cosign"));
    assert!(verify.contains(&"verify-blob".to_owned()));
    assert_eq!(after(&verify, "--bundle"), Some("a.bin.bundle"));
    assert_eq!(after(&verify, "--certificate-identity"), Some("IDENT"));
    assert_eq!(after(&verify, "--certificate-oidc-issuer"), Some("ISSUER"));
    assert!(verify.contains(&"/tmp/a.bin".to_owned()));
    let real =
        "  ______   ______\nGitVersion:    v9.8.7\nGitCommit:     abc\nGoVersion:     go1.25\n";
    assert_eq!(cosign_git_version(real), Some("v9.8.7"));
    assert!(signing_version_ok(real, "v9.8.7"));
    assert!(!signing_version_ok("GitVersion:    v9.8.70\n", "v9.8.7"));
    assert!(!signing_version_ok("GitVersion:    v9.8.6\n", "v9.8.7"));
    assert!(!signing_version_ok(
        "cosign version v9.8.7 (go1.25)\n",
        "v9.8.7"
    ));
    assert!(!signing_version_ok(
        "GitCommit: v9.8.7\nGitVersion: v9.8.8\n",
        "v9.8.7"
    ));
    assert!(!signing_version_ok("", "v9.8.7"));
}

fn fixture_manifest() -> String {
    format!(
        "demo-lib-b|npm|2.3.4|Apache-2.0|demo-lib-b.txt|{}\ndemo-lib-a|cargo|1.0.0|MIT|demo-lib-a.txt|{}\n",
        notice_text_sha256(FIXTURE_WORDS_B),
        notice_text_sha256(FIXTURE_WORDS_A)
    )
}

fn notice_fixture(dir: &Path) -> (PathBuf, Vec<PathBuf>) {
    let manifest = dir.join("inventory.txt");
    fs::write(&manifest, fixture_manifest()).expect("manifest");
    let first = dir.join("demo-lib-a.txt");
    fs::write(&first, FIXTURE_WORDS_A).expect("words a");
    let second = dir.join("demo-lib-b.txt");
    fs::write(&second, FIXTURE_WORDS_B).expect("words b");
    (manifest, vec![first, second])
}

#[test]
fn notice_manifest_parses_and_sorts() {
    let entries = parse_notice_manifest(&format!(
        "# invented distributed-tier root\n\n{}",
        fixture_manifest()
    ))
    .expect("parse");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].package, "demo-lib-a");
    assert_eq!(entries[1].package, "demo-lib-b");
    drop(parse_notice_manifest("only|four|fields|here|x").expect_err("expected an error"));
    drop(
        parse_notice_manifest(&format!("|npm|1.0.0|MIT|a.txt|{}", "0".repeat(64)))
            .expect_err("expected an error"),
    );
}

#[test]
fn notice_render_is_deterministic_over_input_order() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    let manifest_text = fs::read_to_string(&manifest).expect("read");
    let first = join_notice_entries(&manifest_text, &texts).expect("join");
    let mut rev = texts;
    rev.reverse();
    let second = join_notice_entries(&manifest_text, &rev).expect("join rev");
    assert_eq!(
        render_notice("//demo:root", &first),
        render_notice("//demo:root", &second)
    );
    let text = render_notice("//demo:root", &first);
    assert!(text.starts_with("NOTICE for //demo:root\n"));
    assert!(text.ends_with('\n'));
    assert!(!text.ends_with("\r\n"));
    let first_header = text
        .find("=== demo-lib-a 1.0.0 (MIT) [cargo] ===")
        .expect("a header");
    let second_header = text
        .find("=== demo-lib-b 2.3.4 (Apache-2.0) [npm] ===")
        .expect("b header");
    assert!(first_header < second_header);
    assert!(text.contains("Fixture words for demo-lib-a"));
}

#[test]
fn notice_write_rebuilds_byte_identical() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    let first = scratch.path().join("first.NOTICE");
    write_notice(&manifest, &first, "//demo:root", &texts, None).expect("first");
    let second = scratch.path().join("second.NOTICE");
    write_notice(&manifest, &second, "//demo:root", &texts, None).expect("second");
    assert_eq!(
        fs::read(&first).expect("read first"),
        fs::read(&second).expect("read second")
    );
    let ok = notice_verify_files(&first, &manifest, &texts).expect("verify");
    assert!(ok.contains("notice OK: 2 entries bundled"));
}

#[test]
fn notice_missing_text_fails_actionable() {
    let scratch = scratch_dir();
    let manifest = scratch.path().join("inventory.txt");
    fs::write(&manifest, "demo-lib-a|cargo|1.0.0|MIT||\n").expect("manifest");
    let out = scratch.path().join("out.NOTICE");
    let err = write_notice(&manifest, &out, "//demo:root", &[], None).expect_err("missing");
    assert!(
        matches!(err, NoticeError::Text(NoticeTextError::NoText { .. })),
        "got {err:?}"
    );
    assert_eq!(
        err.to_string(),
        "notice: missing-notice-text: demo-lib-a@1.0.0 (MIT) ships no LICENSE*/NOTICE* words; record the words in the audited inventory before bundling"
    );
    let (good_manifest, texts) = notice_fixture(scratch.path());
    let notice = scratch.path().join("good.NOTICE");
    write_notice(&good_manifest, &notice, "//demo:root", &texts, None).expect("good");
    fs::write(&notice, "tampered bytes\n").expect("tamper");
    let err_second = notice_verify_files(&notice, &good_manifest, &texts).expect_err("tampered");
    assert!(
        matches!(err_second, NoticeError::NoRoot),
        "got {err_second:?}"
    );
    assert_eq!(
        err_second.to_string(),
        "notice: missing 'NOTICE for <root>' header"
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

#[test]
fn notice_text_map_fails_actionable() {
    let scratch = scratch_dir();
    let err = read_texts(&[PathBuf::from("/")]).expect_err("root has no basename");
    assert!(matches!(err, NoticeError::TextName { .. }), "got {err:?}");
    assert_eq!(
        err.to_string(),
        "notice: text input / has no UTF-8 basename"
    );
    let missing = scratch.path().join("missing.txt");
    let err_sixth = read_texts(slice::from_ref(&missing)).expect_err("missing words");
    assert!(
        matches!(err_sixth, NoticeError::Read(_)),
        "got {err_sixth:?}"
    );
    assert!(
        err_sixth
            .to_string()
            .starts_with(&format!("notice: cannot read {}: ", missing.display())),
        "got {err_sixth}"
    );
    let empty_words = scratch.path().join("empty.txt");
    fs::write(&empty_words, "  \n").expect("empty words");
    let err_seventh = read_texts(slice::from_ref(&empty_words)).expect_err("empty words");
    assert!(
        matches!(err_seventh, NoticeError::EmptyText { .. }),
        "got {err_seventh:?}"
    );
    assert_eq!(
        err_seventh.to_string(),
        format!(
            "notice: missing-notice-text: {} is empty",
            empty_words.display()
        )
    );
    let err_eighth = join_notice_entries("# no packages\n", &[]).expect_err("no entries");
    assert!(
        matches!(err_eighth, NoticeError::NoEntries),
        "got {err_eighth:?}"
    );
    assert_eq!(
        err_eighth.to_string(),
        "notice: manifest lists no packages; refusing empty NOTICE"
    );
    let err_ninth = join_notice_entries("a|b\n", &[]).expect_err("bad manifest");
    assert!(
        matches!(err_ninth, NoticeError::Manifest(_)),
        "got {err_ninth:?}"
    );
    let other_words = scratch.path().join("demo-lib-b.txt");
    fs::write(&other_words, "Fixture words for demo-lib-b.\n").expect("words b");
    let err_tenth = join_notice_entries(
        &format!(
            "demo-lib-a|cargo|1.0.0|MIT|demo-lib-a.txt|{}\n",
            "0".repeat(64)
        ),
        &[other_words],
    )
    .expect_err("no matching input");
    assert!(
        matches!(err_tenth, NoticeError::NoMatch { .. }),
        "got {err_tenth:?}"
    );
    assert_eq!(
        err_tenth.to_string(),
        "notice: missing-notice-text: demo-lib-a@1.0.0 (MIT) names text 'demo-lib-a.txt' with no matching input file (matched by whole path-component suffix)"
    );
}

#[test]
fn notice_text_inputs_match_by_path_suffix() {
    let scratch = scratch_dir();
    let first = scratch.path().join("a").join("LICENSE");
    let second = scratch.path().join("b").join("LICENSE");
    for (path, words) in [(&first, "Words for a.\n"), (&second, "Words for b.\n")] {
        fs::create_dir_all(path.parent().expect("parent")).expect("license dir");
        fs::write(path, words).expect("license words");
    }
    let both = [first.clone(), second.clone()];
    assert_eq!(read_texts(&both).expect("same basename reads").len(), 2);
    let twice = [first.clone(), first.clone()];
    assert_eq!(read_texts(&twice).expect("same path twice").len(), 1);
    let joined = join_notice_entries(
        &format!(
            "demo-lib-a|cargo|1.0.0|MIT|a/LICENSE|{}\ndemo-lib-b|npm|1.0.0|MIT|b/LICENSE|{}\n",
            notice_text_sha256("Words for a.\n"),
            notice_text_sha256("Words for b.\n")
        ),
        &both,
    )
    .expect("per-package paths join");
    assert_eq!(joined[0].1, "Words for a.\n");
    assert_eq!(joined[1].1, "Words for b.\n");
    let mut rev = both.clone();
    rev.reverse();
    for inputs in [&both[..], &rev[..]] {
        let err_tenth_second = join_notice_entries(
            &format!(
                "demo-lib-a|cargo|1.0.0|MIT|LICENSE|{}\n",
                notice_text_sha256("Words for a.\n")
            ),
            inputs,
        )
        .expect_err("bare basename is ambiguous");
        assert!(
            matches!(err_tenth_second, NoticeError::Ambiguous { .. }),
            "got {err_tenth_second:?}"
        );
        let err_tenth_third = err_tenth_second.to_string();
        assert!(
            err_tenth_third.contains("ambiguous-notice-text"),
            "got {err_tenth_third}"
        );
        let want = format!(
            "matches 2 inputs: {}, {}",
            first.display(),
            second.display()
        );
        assert!(
            err_tenth_third.contains(&want),
            "want {want}, got {err_tenth_third}"
        );
        assert!(
            err_tenth_third.contains("lengthen the manifest path"),
            "got {err_tenth_third}"
        );
    }
}

#[test]
fn notice_text_suffix_match_is_component_wise() {
    let scratch = scratch_dir();
    let inputs: Vec<(PathBuf, ())> = ["x/a/LICENSE", "x/ba/LICENSE", "y/NOTLICENSE"]
        .iter()
        .map(|path| (PathBuf::from(path), ()))
        .chain(iter::once((scratch.path().join("abs").join("COPYING"), ())))
        .collect();
    let found = |want: &str| -> Vec<String> {
        notice_text_matches(want, &inputs)
            .iter()
            .map(|pair| pair.0.display().to_string())
            .collect()
    };
    assert_eq!(found("a/LICENSE"), vec!["x/a/LICENSE"]);
    assert_eq!(found("x/a/LICENSE"), vec!["x/a/LICENSE"]);
    assert_eq!(found("LICENSE"), vec!["x/a/LICENSE", "x/ba/LICENSE"]);
    assert_eq!(
        found("LICENSE".trim_start_matches('L')),
        Vec::<String>::new()
    );
    assert_eq!(found("NOTLICENSE"), vec!["y/NOTLICENSE"]);
    assert_eq!(
        found("abs/COPYING"),
        vec![
            scratch
                .path()
                .join("abs")
                .join("COPYING")
                .display()
                .to_string()
        ]
    );
    let mut rev = inputs.clone();
    rev.reverse();
    let rev_found: Vec<String> = notice_text_matches("LICENSE", &rev)
        .iter()
        .map(|pair| pair.0.display().to_string())
        .collect();
    assert_eq!(rev_found, found("LICENSE"));
}

#[test]
fn notice_manifest_rejects_unsafe_text_paths() {
    for bad in ["/abs", "a/../b", "a//b", "./a", "a\\b", "a/", ".."] {
        let err = parse_notice_manifest(&format!(
            "# header\ndemo-lib-a|cargo|1.0.0|MIT|{bad}|{}\n",
            "0".repeat(64)
        ))
        .expect_err(bad);
        assert!(err.message().contains("line 2"), "{bad}: got {err}");
        assert!(
            err.message().contains(&format!("text '{bad}'")),
            "{bad}: got {err}"
        );
    }
    for good in ["LICENSE", "cargo/serde/LICENSE", "a.b/LICENSE-MIT"] {
        drop(
            parse_notice_manifest(&format!(
                "demo-lib-a|cargo|1.0.0|MIT|{good}|{}\n",
                "0".repeat(64)
            ))
            .expect(good),
        );
    }
}

#[test]
fn notice_manifest_rejects_duplicate_identity() {
    let sha = "0".repeat(64);
    let err = parse_notice_manifest(&format!(
        "shared|npm|1.0.0|MIT|npm/LICENSE|{sha}\nother|npm|1.0.0|MIT|o/LICENSE|{sha}\nshared|npm|1.0.0|MIT|x/LICENSE|{sha}\n"
    ))
    .expect_err("duplicate identity");
    assert!(
        err.message()
            .contains("duplicate entry shared@1.0.0 (MIT) [npm]"),
        "got {err}"
    );
    let entries = parse_notice_manifest(&format!(
        "shared|npm|1.0.0|MIT|npm/shared/LICENSE|{sha}\nshared|cargo|1.0.0|MIT|cargo/shared/LICENSE|{sha}\n"
    ))
    .expect("same package in two sets");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].set, "cargo");
    assert_eq!(entries[1].set, "npm");
}

#[test]
fn notice_verify_rejects_repeated_header() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    let manifest_text = fs::read_to_string(&manifest).expect("read");
    let entries = parse_notice_manifest(&manifest_text).expect("parse");
    let joined = join_notice_entries(&manifest_text, &texts).expect("join");
    let text = render_notice("//demo:root", &joined);
    let header = "=== demo-lib-b 2.3.4 (Apache-2.0) [npm] ===";
    assert_eq!(notice_header_count(&text, header), 1);
    let repeated = format!("{text}{header}\n{FIXTURE_WORDS_B}");
    assert_eq!(notice_header_count(&repeated, header), 2);
    let err = verify_notice_text(&repeated, &entries).expect_err("repeated header");
    assert!(
        matches!(err, NoticeTextError::RepeatedHeader { .. }),
        "got {err:?}"
    );
    assert!(
        err.to_string()
            .contains(&format!("NOTICE repeats entry header '{header}'")),
        "got {err}"
    );
}

#[test]
fn notice_same_package_two_sets_renders_two_headers() {
    let scratch = scratch_dir();
    let cargo = scratch.path().join("cargo").join("shared").join("LICENSE");
    let npm = scratch.path().join("npm").join("shared").join("LICENSE");
    for (path, words) in [
        (&cargo, "Cargo words for shared.\n"),
        (&npm, "Npm words for shared.\n"),
    ] {
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(path, words).expect("words");
    }
    let manifest_text = format!(
        "shared|npm|1.0.0|MIT|npm/shared/LICENSE|{}\nshared|cargo|1.0.0|MIT|cargo/shared/LICENSE|{}\n",
        notice_text_sha256("Npm words for shared.\n"),
        notice_text_sha256("Cargo words for shared.\n")
    );
    let entries = parse_notice_manifest(&manifest_text).expect("parse");
    let joined = join_notice_entries(&manifest_text, &[npm, cargo]).expect("join");
    let text = render_notice("//demo:root", &joined);
    assert_eq!(verify_notice_text(&text, &entries), Ok(2));
    let headers: Vec<String> = entries.iter().map(notice_entry_header).collect();
    assert_eq!(
        headers,
        vec![
            "=== shared 1.0.0 (MIT) [cargo] ===".to_owned(),
            "=== shared 1.0.0 (MIT) [npm] ===".to_owned()
        ]
    );
    assert_eq!(
        notice_entry_body(&text, &headers[0], &headers),
        Some("Cargo words for shared.\n")
    );
    assert_eq!(
        notice_entry_body(&text, &headers[1], &headers),
        Some("Npm words for shared.\n")
    );
}

#[test]
fn notice_verify_rejects_drift_after_first_line() {
    let scratch = scratch_dir();
    let manifest = scratch.path().join("inventory.txt");
    let drift_words = "First line of the words.\nSecond line of the words.\n";
    fs::write(
        &manifest,
        format!(
            "demo-lib-a|cargo|1.0.0|MIT|demo-lib-a.txt|{}\n",
            notice_text_sha256(drift_words)
        ),
    )
    .expect("manifest");
    let words = scratch.path().join("demo-lib-a.txt");
    fs::write(&words, drift_words).expect("words");
    let texts = [words];
    let notice = scratch.path().join("out.NOTICE");
    write_notice(&manifest, &notice, "//demo:root", &texts, None).expect("write");
    assert!(
        notice_verify_files(&notice, &manifest, &texts)
            .expect("verify")
            .starts_with("notice OK")
    );
    let text = fs::read_to_string(&notice).expect("read notice");
    let drifted = text.replace("Second line of the words.", "Other second line.");
    assert_ne!(drifted, text);
    fs::write(&notice, &drifted).expect("drifted");
    let err = notice_verify_files(&notice, &manifest, &texts).expect_err("drifted line 2");
    assert!(
        err.to_string().contains("NOTICE missing words for"),
        "got {err}"
    );
    fs::write(&notice, format!("{text}Extra appended line.\n")).expect("appended");
    let err_second = notice_verify_files(&notice, &manifest, &texts).expect_err("extra line");
    assert!(
        err_second.to_string().contains("NOTICE missing words for"),
        "got {err_second}"
    );
}

#[test]
fn notice_manifest_requires_six_fields() {
    let err = parse_notice_manifest("demo-lib-a|cargo|1.0.0|MIT|demo-lib-a.txt\n")
        .expect_err("five fields");
    assert!(err.message().contains("want 6"), "got {err}");
    assert!(err.message().contains("line 1"), "got {err}");
    assert!(err.message().ends_with("got 5"), "got {err}");
}

#[test]
fn notice_manifest_rejects_bad_digest() {
    for bad in ["", "abc", &"A".repeat(64), &"g".repeat(64)] {
        let err = parse_notice_manifest(&format!("demo-lib-a|cargo|1.0.0|MIT|a.txt|{bad}\n"))
            .expect_err("bad digest");
        assert!(
            err.message().contains("line 1") && err.message().contains("sha256"),
            "got {err}"
        );
    }
    let err = parse_notice_manifest(&format!("demo-lib-a|cargo|1.0.0|MIT||{}\n", "0".repeat(64)))
        .expect_err("digest without text");
    assert!(err.message().contains("sha256 must be empty"), "got {err}");
}

#[test]
fn notice_text_sha256_matches_rendered_body() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    let manifest_text = fs::read_to_string(&manifest).expect("read");
    let joined = join_notice_entries(&manifest_text, &texts).expect("join");
    let text = render_notice("//demo:root", &joined);
    let headers: Vec<String> = joined
        .iter()
        .map(|pair| notice_entry_header(&pair.0))
        .collect();
    for pair in &joined {
        let body = notice_entry_body(&text, &notice_entry_header(&pair.0), &headers).expect("body");
        assert_eq!(dx_digest::sha256_hex(body.as_bytes()), pair.0.text_sha256);
    }
    assert_eq!(notice_text_sha256("x\n\n\n"), notice_text_sha256("x"));
}

#[test]
fn notice_gen_rejects_text_digest_drift() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    fs::write(&texts[0], "Edited words.\n").expect("drift");
    let out = scratch.path().join("out.NOTICE");
    let err = write_notice(&manifest, &out, "//demo:root", &texts, None).expect_err("drift");
    let err_third = err.to_string();
    assert!(err_third.contains("notice-text-digest"), "got {err_third}");
    assert!(
        err_third.contains("demo-lib-a@1.0.0 (MIT)"),
        "got {err_third}"
    );
    assert!(err_third.contains("manifest records"), "got {err_third}");
    assert!(!out.exists());
}

#[test]
fn verify_notice_text_binds_bodies_and_rejects_extras() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    let manifest_text = fs::read_to_string(&manifest).expect("read");
    let entries = parse_notice_manifest(&manifest_text).expect("parse");
    let joined = join_notice_entries(&manifest_text, &texts).expect("join");
    let text = render_notice("//demo:root", &joined);
    assert_eq!(verify_notice_text(&text, &entries), Ok(2));

    let headers_only = "NOTICE for //demo:root\n=== demo-lib-a 1.0.0 (MIT) [cargo] ===\n=== demo-lib-b 2.3.4 (Apache-2.0) [npm] ===\n";
    let err = verify_notice_text(headers_only, &entries).expect_err("headers only");
    assert!(
        matches!(err, NoticeTextError::EmptyBody { .. }),
        "got {err:?}"
    );
    assert_eq!(
        err.to_string(),
        "NOTICE missing words for demo-lib-a@1.0.0 (MIT): entry body is empty"
    );

    let changed = text.replace(
        "Fixture words for demo-lib-a",
        "Fixture word for demo-lib-a",
    );
    let err_second = verify_notice_text(&changed, &entries).expect_err("one word");
    assert!(
        matches!(err_second, NoticeTextError::BodyDigest { .. }),
        "got {err_second:?}"
    );
    let err_fourth = err_second.to_string();
    assert!(
        err_fourth.contains("NOTICE missing words for demo-lib-a@1.0.0 (MIT)"),
        "got {err_fourth}"
    );
    assert!(err_fourth.contains("manifest records"), "got {err_fourth}");

    let extra = format!("{text}=== other 1.0.0 (MIT) [cargo] ===\nSneaky.\n");
    let err_fifth = verify_notice_text(&extra, &entries).expect_err("extra section");
    assert!(
        matches!(err_fifth, NoticeTextError::BodyDigest { .. }),
        "got {err_fifth:?}"
    );
    assert!(
        err_fifth.to_string().contains("NOTICE missing words"),
        "got {err_fifth}"
    );

    let preamble = text.replacen("do not edit.", "do not edit. Extra.", 1);
    let err_sixth = verify_notice_text(&preamble, &entries).expect_err("preamble");
    assert_eq!(err_sixth, NoticeTextError::Outside);
    assert_eq!(
        err_sixth.to_string(),
        "NOTICE has content outside the audited entries"
    );

    let crlf = text.replace('\n', "\r\n");
    drop(verify_notice_text(&crlf, &entries).expect_err("expected an error"));

    let err_third = verify_notice_text("plain\n", &entries).expect_err("no header");
    assert_eq!(err_third, NoticeTextError::NoRoot);
    assert_eq!(
        err_third.to_string(),
        "NOTICE missing 'NOTICE for <root>' header"
    );
    let err_seventh = verify_notice_text(&text, &[]).expect_err("no entries");
    assert_eq!(err_seventh, NoticeTextError::NoEntries);
    assert_eq!(
        err_seventh.to_string(),
        "notice manifest lists no packages; refusing empty NOTICE"
    );
}

#[test]
fn notice_entry_body_bounds_by_next_header() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    let manifest_text = fs::read_to_string(&manifest).expect("read");
    let joined = join_notice_entries(&manifest_text, &texts).expect("join");
    let text = render_notice("//demo:root", &joined);
    let headers: Vec<String> = joined
        .iter()
        .map(|pair| notice_entry_header(&pair.0))
        .collect();
    for pair in &joined {
        let body =
            notice_entry_body(&text, &notice_entry_header(&pair.0), &headers).expect("entry body");
        assert_eq!(body, pair.1.as_str());
    }
    assert_eq!(
        notice_entry_body(&text, "=== demo-lib-z 9.9.9 (MIT) [cargo] ===", &headers),
        None
    );
    assert_eq!(notice_entry_body(&text, "demo-lib-a 1.0.0", &headers), None);
}

#[test]
fn notice_verify_rejects_unbound_bundles() {
    let scratch = scratch_dir();
    let notice = scratch.path().join("out.NOTICE");
    fs::write(&notice, "NOTICE for //demo:root\n").expect("notice");
    let manifest = scratch.path().join("inventory.txt");
    fs::write(&manifest, "# no packages\n").expect("manifest");
    let err = notice_verify_files(&notice, &manifest, &[]).expect_err("empty manifest");
    assert!(matches!(err, NoticeError::NoEntries), "got {err:?}");
    assert!(err.to_string().contains("lists no packages"), "got {err}");
    fs::write(&manifest, "demo-lib-a|cargo|1.0.0|MIT||\n").expect("manifest");
    let err_second = notice_verify_files(&notice, &manifest, &[]).expect_err("no words");
    assert!(
        matches!(
            err_second,
            NoticeError::Text(NoticeTextError::NoText { .. })
        ),
        "got {err_second:?}"
    );
    assert!(
        err_second
            .to_string()
            .contains("ships no LICENSE*/NOTICE* words"),
        "got {err_second}"
    );
    let bound_words = "Fixture words for demo-lib-a.\n";
    fs::write(
        &manifest,
        format!(
            "demo-lib-a|cargo|1.0.0|MIT|demo-lib-a.txt|{}\n",
            notice_text_sha256(bound_words)
        ),
    )
    .expect("manifest");
    let err_third = notice_verify_files(&notice, &manifest, &[]).expect_err("no matching input");
    assert!(
        matches!(err_third, NoticeError::NoMatch { .. }),
        "got {err_third:?}"
    );
    assert!(
        err_third.to_string().contains("no matching input file"),
        "got {err_third}"
    );
    let words = scratch.path().join("demo-lib-a.txt");
    fs::write(&words, bound_words).expect("words");
    let err_fourth =
        notice_verify_files(&notice, &manifest, slice::from_ref(&words)).expect_err("no header");
    assert!(
        matches!(
            err_fourth,
            NoticeError::Text(NoticeTextError::MissingHeader { .. })
        ),
        "got {err_fourth:?}"
    );
    assert!(
        err_fourth.to_string().contains("missing entry header"),
        "got {err_fourth}"
    );
    fs::write(
        &notice,
        "NOTICE for //demo:root\n=== demo-lib-a 1.0.0 (MIT) [cargo] ===\nOther words.\n",
    )
    .expect("notice header only");
    let err_fifth = notice_verify_files(&notice, &manifest, &[words]).expect_err("no words bound");
    assert!(
        matches!(
            err_fifth,
            NoticeError::Text(NoticeTextError::BodyDigest { .. })
        ),
        "got {err_fifth:?}"
    );
    assert!(
        err_fifth.to_string().contains("NOTICE missing words for"),
        "got {err_fifth}"
    );
}

#[cfg(unix)]
fn write_fake_cosign(dir: &Path, body: &str) -> PathBuf {
    fs::create_dir_all(dir).expect("bin dir");
    let script = dir.join("cosign");
    dx_testing::executable_script(&script, body);
    script
}

#[cfg(unix)]
fn fake_cosign(version_line: &str, sign: &str, verify: &str) -> String {
    format!(
        "#!/bin/sh\ncase \"$1\" in\n  version) echo \"{version_line}\"; exit 0;;\n  sign-blob) {sign};;\n  verify-blob) {verify};;\nesac\nexit 0\n"
    )
}

#[cfg(unix)]
fn signing_scenario(
    scratch: &Path,
    assets: &[String],
    outdir: &Path,
    name: &str,
    body: &str,
    sha: Option<&str>,
) -> Result<String, SigningError> {
    let script = write_fake_cosign(&scratch.join(name), body);
    let actual = dx_digest::sha256_file_hex(&script)
        .map_err(|error| SigningError::Sign(format!("hash fake cosign: {error}")))?;
    let path = script.to_string_lossy().into_owned();
    signing_run(
        "https://github.com/devhusdk/rules_dx/.github/workflows/release.yml@refs/tags/v0.0.0-dryrun",
        SIGNING_ISSUER_DEFAULT,
        assets,
        false,
        &CosignPin::new(&path, "v9.8.7", sha.unwrap_or(&actual)),
        outdir,
    )
}

fn stub_cosign(dir: &Path, version_line: &str, sign_exit: i32, verify_exit: i32) -> PathBuf {
    let tool = dx_testing::sidecar_tool(dir, "", "", 0);
    dx_testing::sidecar_reply(&tool, "version", &format!("{version_line}\n"), "", 0);
    dx_testing::sidecar_reply(&tool, "sign-blob", "", "", sign_exit);
    dx_testing::sidecar_reply(&tool, "verify-blob", "", "", verify_exit);
    tool
}

fn stub_signing_scenario(
    assets: &[String],
    outdir: &Path,
    tool: &Path,
    sha: Option<&str>,
) -> Result<String, SigningError> {
    let actual = dx_digest::sha256_file_hex(tool)
        .map_err(|error| SigningError::Sign(format!("hash fake cosign: {error}")))?;
    let path = tool.to_string_lossy().into_owned();
    signing_run(
        "https://github.com/devhusdk/rules_dx/.github/workflows/release.yml@refs/tags/v0.0.0-dryrun",
        SIGNING_ISSUER_DEFAULT,
        assets,
        false,
        &CosignPin::new(&path, "v9.8.7", sha.unwrap_or(&actual)),
        outdir,
    )
}

#[test]
fn signing_live_enforces_pinned_cosign() {
    let scratch = scratch_dir();
    let asset = write_artifact(scratch.path(), "artifact.bin", b"artifact bytes\n");
    let assets = [asset.to_string_lossy().into_owned()];
    let good = "GitVersion:    v9.8.7";
    let outdir = scratch.path().join("out");
    let scenario = |name: &str, version: &str, sign: i32, verify: i32, sha: Option<&str>| {
        let tool = stub_cosign(&scratch.path().join(name), version, sign, verify);
        stub_signing_scenario(&assets, &outdir, &tool, sha)
    };
    let err = scenario("wrong-sha", good, 0, 0, Some(&"0".repeat(64))).expect_err("wrong sha");
    assert!(matches!(err, SigningError::Pin(_)), "got {err:?}");
    assert!(err.to_string().contains("has sha256"), "got {err}");
    assert!(err.to_string().contains("refusing to sign"), "got {err}");
    let err_second =
        scenario("longer-version", "GitVersion:    v9.8.70", 0, 0, None).expect_err("v9.8.70");
    assert!(
        matches!(err_second, SigningError::Pin(_)),
        "got {err_second:?}"
    );
    assert!(
        err_second.to_string().contains("GitVersion must be v9.8.7"),
        "got {err_second}"
    );
    assert!(
        err_second.to_string().contains("got: v9.8.70"),
        "got {err_second}"
    );
    let err_third = scenario(
        "version-elsewhere",
        "cosign version v9.8.7 (go1.25)",
        0,
        0,
        None,
    )
    .expect_err("no GitVersion line");
    assert!(
        matches!(err_third, SigningError::Pin(_)),
        "got {err_third:?}"
    );
    assert!(
        err_third.to_string().contains("got: none"),
        "got {err_third}"
    );
    let err_fourth = scenario("sign-fails", good, 1, 0, None).expect_err("sign fails");
    assert!(
        matches!(err_fourth, SigningError::Sign(_)),
        "got {err_fourth:?}"
    );
    assert!(
        err_fourth.to_string().contains("failed for"),
        "got {err_fourth}"
    );
    assert!(
        err_fourth.to_string().contains("publishing nothing"),
        "got {err_fourth}"
    );
    let err_fifth = scenario("verify-fails", good, 0, 1, None).expect_err("verify fails");
    assert!(
        matches!(err_fifth, SigningError::Sign(_)),
        "got {err_fifth:?}"
    );
    assert!(
        err_fifth.to_string().contains("bundle rejected"),
        "got {err_fifth}"
    );
    scratch.close().expect("cleanup");
}

#[cfg(unix)]
#[test]
fn signing_live_signs_and_reports_spawn_failures() {
    let scratch = scratch_dir();
    let asset = write_artifact(scratch.path(), "artifact.bin", b"artifact bytes\n");
    let assets = [asset.to_string_lossy().into_owned()];
    let good = "GitVersion:    v9.8.7";
    let outdir = scratch.path().join("out");
    let scenario = |name: &str, body: &str, sha: Option<&str>| {
        signing_scenario(scratch.path(), &assets, &outdir, name, body, sha)
    };
    let bundle = outdir.join("artifact.bin.bundle");
    let ok = scenario(
        "all-ok",
        &fake_cosign(good, "touch \"$4\"; exit 0", "test -f \"$3\""),
        None,
    )
    .expect("live sign");
    assert!(bundle.is_file(), "missing {}", bundle.display());
    assert!(ok.contains("live sign with cosign v9.8.7"), "got {ok}");
    assert!(
        ok.contains(&format!("signed: {} -> {}", assets[0], bundle.display())),
        "got {ok}"
    );
    assert!(ok.contains("(verified)"), "got {ok}");
    let err_sixth = scenario(
        "gone-at-sign",
        &format!("#!/bin/sh\necho \"{good}\"\n/bin/rm -f \"$0\"\nexit 0\n"),
        None,
    )
    .expect_err("sign spawn fails");
    assert!(
        matches!(err_sixth, SigningError::Sign(_)),
        "got {err_sixth:?}"
    );
    assert!(
        err_sixth.to_string().contains("cosign sign-blob"),
        "got {err_sixth}"
    );
    assert!(
        err_sixth.to_string().starts_with("signing: cannot run '"),
        "got {err_sixth}"
    );
    let err_seventh = scenario(
        "gone-at-verify",
        &fake_cosign(good, "/bin/rm -f \"$0\"; exit 0", "exit 0"),
        None,
    )
    .expect_err("verify spawn fails");
    assert!(
        matches!(err_seventh, SigningError::Sign(_)),
        "got {err_seventh:?}"
    );
    assert!(
        err_seventh.to_string().contains("cannot run '"),
        "got {err_seventh}"
    );
    assert!(
        err_seventh.to_string().contains("cosign verify-blob"),
        "got {err_seventh}"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn signing_outdir_error_keeps_source() {
    let scratch = scratch_dir();
    let asset = write_artifact(scratch.path(), "artifact.bin", b"artifact bytes\n");
    let assets = [asset.to_string_lossy().into_owned()];
    let script = stub_cosign(&scratch.path().join("bin"), "GitVersion:    v9.8.7", 0, 0);
    let sha256 = dx_digest::sha256_file_hex(&script).expect("hash fake cosign");
    let path = script.to_string_lossy().into_owned();
    let blocker = write_artifact(scratch.path(), "blocker", b"file\n");
    let err = signing_run(
        "ID",
        "ISS",
        &assets,
        false,
        &CosignPin::new(&path, "v9.8.7", &sha256),
        &blocker.join("out"),
    )
    .expect_err("outdir under a file");
    assert!(matches!(err, SigningError::Outdir(_)), "got {err:?}");
    assert!(
        err.to_string().starts_with("signing: cannot create "),
        "got {err}"
    );
    assert!(Error::source(&err).is_some());
    scratch.close().expect("cleanup");
}

#[test]
fn signing_records_track_failure_and_partial() {
    let scratch = scratch_dir();
    let first = write_artifact(scratch.path(), "first.bin", b"one\n");
    let second = write_artifact(scratch.path(), "second.bin", b"two\n");
    let assets = [
        first.to_string_lossy().into_owned(),
        second.to_string_lossy().into_owned(),
    ];
    let good = "GitVersion:    v9.8.7";
    let run = |name: &str, verify: &[(&str, i32)]| -> Vec<OpRecord> {
        let script = stub_cosign(&scratch.path().join(name), good, 0, 0);
        for &(key, exit) in verify {
            dx_testing::sidecar_reply(&script, key, "", "", exit);
        }
        let path = script.to_string_lossy().into_owned();
        let pin = CosignPin::new(&path, "v9.8.7", "");
        signing_sign_assets("ID", "ISS", &assets, &pin, &scratch.path().join("out"))
    };
    let states = |records: &[OpRecord]| {
        records
            .iter()
            .map(|record| record.state)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        states(&run("ok", &[])),
        [OpState::Executed, OpState::Executed]
    );
    assert_eq!(
        states(&run("bad-first", &[("verify-blob", 1)])),
        [OpState::Failed]
    );
    let partial = run("bad-second", &[("verify-blob.1", 1)]);
    assert_eq!(states(&partial), [OpState::Executed, OpState::Partial]);
    assert!(
        partial[1].detail.contains("bundle rejected"),
        "got {}",
        partial[1].detail
    );
    scratch.close().expect("cleanup");
}
