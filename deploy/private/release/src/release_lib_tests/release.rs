use crate::{
    BcrError, CandidateError, CosignPin, GitError, GitState, LedgerError, OpRecord, OpState,
    PublishError, RELEASE_REMOTE, ReleaseError, SIGNING_BUNDLE_MEDIA_TYPE, SIGNING_TRUST_ROOT,
    SigningError, TagError, bcr_integrity_of_digest, bcr_run, bcr_submit_record, candidate,
    path_io, release_live_records, release_remote_error, release_remote_record, release_run,
    render_bcr_dry_run, render_release_dry_run, render_signing_dry_run, signing_run,
};
use std::path::Path;

const SHA: &str = "a948904f2f0f479b8f8197694b30184b0d2ed1c1";
const OTHER: &str = "b948904f2f0f479b8f8197694b30184b0d2ed1c1";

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
