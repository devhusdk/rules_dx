use crate::{
    BcrError, CandidateError, CosignPin, GitError, GitState, LedgerError, OpRecord, OpState,
    PublishError, RELEASE_REMOTE, ReleaseError, SIGNING_BUNDLE_MEDIA_TYPE, SIGNING_TRUST_ROOT,
    SigningError, TagError, bcr_integrity_of_digest, bcr_run, bcr_submit_record, candidate,
    path_io, release_live_records, release_remote_error, release_remote_record, release_run,
    render_bcr_dry_run, render_release_dry_run, render_signing_dry_run, signing_run, workspace_dir,
};
use dx_deploy_tools::Env;
use std::fs;
use std::path::Path;

const SHA: &str = "a948904f2f0f479b8f8197694b30184b0d2ed1c1";
const OTHER: &str = "b948904f2f0f479b8f8197694b30184b0d2ed1c1";

#[test]
fn bcr_dry_run_matches_shell() {
    let inputs = ["/tmp/a.spdx.json".to_owned()];
    assert_eq!(
        render_bcr_dry_run("rules_dx", "0.0.0", &inputs),
        [
            "bcr: dry run (BCR_DRY_RUN=1); would submit, submitting nothing:",
            "  module: rules_dx",
            "  version: 0.0.0",
            "  input: a.spdx.json (/tmp/a.spdx.json)",
            "  submit: bcr job in .github/workflows/release-consumer.yml (bazel-contrib/publish-to-bcr)",
            "  presubmit: bazel test @rules_dx//... (seed host) + BCR presubmit.yml\n",
        ]
        .join("\n")
    );
    assert_eq!(
        bcr_run("rules_dx", "0.0.0", &inputs, true).expect("dry"),
        render_bcr_dry_run("rules_dx", "0.0.0", &inputs)
    );
    let err = bcr_run("other", "0.0.0", &[], true).expect_err("other");
    assert!(matches!(err, BcrError::InvalidModule { .. }), "got {err:?}");
    for version in ["0.0.0", "1.2.3"] {
        let err_fifth =
            bcr_run("rules_dx", version, &["/x/y.json".to_owned()], false).expect_err(version);
        assert!(
            matches!(err_fifth, BcrError::SubmittedByWorkflow),
            "got {err_fifth:?}"
        );
        assert_eq!(
            err_fifth.to_string(),
            "bcr: this target only checks the shape (BCR_DRY_RUN=1); the bcr job in .github/workflows/release-consumer.yml submits"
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
        assert_eq!(
            err.to_string(),
            format!("bcr: invalid module '{module}': want 'rules_dx'")
        );
    }
}

#[test]
fn bcr_submit_record_needs_success_and_a_bcr_pull_request() {
    let url = "https://github.com/bazelbuild/bazel-central-registry/pull/123";
    let ok = bcr_submit_record("rules_dx@1.2.3", "success", url);
    assert_eq!(ok.state, OpState::Executed);
    assert_eq!(ok.detail, url);
    let no_pull = "publish-to-bcr succeeded but reported no BCR pull request";
    for (result, pull, state, detail) in [
        (
            "failure",
            url,
            OpState::Failed,
            "publish-to-bcr result was 'failure'",
        ),
        (
            "cancelled",
            url,
            OpState::Failed,
            "publish-to-bcr result was 'cancelled'",
        ),
        ("success", "", OpState::Failed, no_pull),
        (
            "success",
            "https://example.com/pull/1",
            OpState::Failed,
            no_pull,
        ),
        (
            "skipped",
            "",
            OpState::NotAuthorized,
            "bcr job skipped: repository variable BCR_REGISTRY_FORK is unset",
        ),
    ] {
        assert_eq!(
            bcr_submit_record("rules_dx@1.2.3", result, pull),
            OpRecord::new("bcr-submit", "rules_dx@1.2.3", state, detail),
            "{result} {pull}"
        );
    }
}

#[test]
fn signing_dry_run_matches_shell() {
    let assets = ["/tmp/a.bin".to_owned()];
    let pin = CosignPin::new("/nonexistent/cosign", "v9.8.7", "0");
    let outdir = Path::new("/out");
    let bundle = outdir.join("a.bin.bundle").to_string_lossy().into_owned();
    assert_eq!(
        render_signing_dry_run("IDENT", "ISSUER", &assets, pin.version, outdir),
        [
            "signing: dry run (RELEASE_SIGN_DRY_RUN=1); would sign, publishing nothing:".to_owned(),
            format!("  trust root: {SIGNING_TRUST_ROOT}"),
            "  identity: IDENT".to_owned(),
            "  issuer: ISSUER".to_owned(),
            "  cosign: v9.8.7 (pinned and sha256-checked per deploy/private/release/pins.json)".to_owned(),
            format!("  bundle media type: {SIGNING_BUNDLE_MEDIA_TYPE} (Sigstore bundle v0.3)"),
            "  asset: a.bin (/tmp/a.bin)".to_owned(),
            format!("  command: cosign sign-blob --yes --bundle {bundle} /tmp/a.bin"),
            format!("  command: gh attestation create /tmp/a.bin --bundle {bundle}"),
            "  verify: cosign verify-blob --bundle <bundle> --certificate-identity IDENT --certificate-oidc-issuer ISSUER <binary>\n".to_owned(),
        ]
        .join("\n")
    );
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
    assert_eq!(
        err_third.to_string(),
        format!(
            "signing: cannot hash cosign at /nonexistent/cosign: {}",
            fs::File::open("/nonexistent/cosign").expect_err("absent")
        )
    );
    assert_eq!(
        signing_run("ID", "ISS", &assets, true, &pin, outdir).expect("dry"),
        render_signing_dry_run("ID", "ISS", &assets, pin.version, outdir)
    );
}

#[test]
fn release_dry_run_matches_shell() {
    assert_eq!(
        render_release_dry_run("v0.0.0-dryrun", "0"),
        [
            "release: dry run (RELEASE_DRY_RUN=1); would release, publishing nothing:",
            "  tag: v0.0.0-dryrun",
            "  approve: 0 (real release needs RELEASE_APPROVE=1 + owner approval)",
            "  steps:",
            "    1. bazel build //deploy/private/release:dx_host_cell //cli/cli:man_pages (this host's release cell)",
            "    2. bazel build //deploy/private/release:release_artifacts (packaged releasable unit: audit curator plus binary plus man page plus NOTICE plus SBOM/provenance)",
            "    3. bazel build //deploy/private/release:sbom_demo //deploy/private/release:notice_demo (SPDX-2.3 plus SLSA v1 with subject digest equal to artifact sha256; aggregated NOTICE from the audited inventory, signed alongside the SBOM pair)",
            "    4. RELEASE_SIGN_DRY_RUN=1 bazel run //deploy/private/release:signing_demo (would-sign cosign + attestation)",
            "    5. bazel run //cli/cli:github_draft (stages a notes-only draft with --draft --verify-tag, publishes nothing)",
            "    6. BCR_DRY_RUN=1 bazel run //deploy/private/release:bcr_demo (BCR shape check, submits nothing)",
            "    7. bazel run //deploy/private/install:dx_verify --binary <dx> --bundle <bundle> --identity <id> --issuer <issuer> --notice <NOTICE> --notice-manifest <manifest> --notice-bundle <NOTICE.bundle> (fail-before-install)",
            "  tag creation: git tag v0.0.0-dryrun must already exist in the remote (pushed beforehand with owner approval); this program never creates or pushes tags",
            "  publishing: nothing (dry run never tags, releases, submits, or pushes)",
            "  ceiling: this program never creates or pushes tags\n",
        ]
        .join("\n")
    );
    assert_eq!(
        release_run("v0.0.0-dryrun", None, "0", true, git_unread).expect("dry"),
        render_release_dry_run("v0.0.0-dryrun", "0")
    );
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
}

#[test]
fn release_run_needs_a_valid_candidate_before_reading_git() {
    let error = release_run("v1.2.3", None, "1", false, git_unread).expect_err("no commit");
    assert!(matches!(error, TagError::NoCommit { .. }));
    assert_eq!(
        error.to_string(),
        "release: live release of v1.2.3 needs the candidate commit: release_driver v1.2.3 <commit>"
    );
    let error_second =
        release_run("1.2.3", Some(SHA), "1", false, git_unread).expect_err("no v prefix");
    assert!(matches!(error_second, TagError::NotVPrefixed { .. }));
    assert_eq!(
        error_second.to_string(),
        "release: tag 1.2.3 must be v<SemVer>"
    );
    let error_third =
        release_run("v1.2", Some(SHA), "1", false, git_unread).expect_err("bad version");
    assert!(matches!(
        error_third,
        TagError::Candidate(CandidateError::Bcr(BcrError::InvalidVersion { .. }))
    ));
    assert_eq!(
        error_third.to_string(),
        "release: bcr: invalid version '1.2': want SemVer MAJOR.MINOR.PATCH (for example '1.2.3-rc1')"
    );
    let error_fourth =
        release_run("v1.2.3", Some("a948904"), "1", false, git_unread).expect_err("short");
    assert_eq!(
        error_fourth.to_string(),
        "release: candidate: invalid commit \"a948904\": want a full 40-char lowercase SHA"
    );
    let upper = SHA.to_uppercase();
    let error_fifth =
        release_run("v1.2.3", Some(&upper), "1", false, git_unread).expect_err("upper");
    assert!(matches!(
        error_fifth,
        TagError::Candidate(CandidateError::InvalidCommit { .. })
    ));
    assert_eq!(
        error_fifth.to_string(),
        format!(
            "release: candidate: invalid commit \"{upper}\": want a full 40-char lowercase SHA"
        )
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
    assert_eq!(
        value,
        serde_json::json!({
            "records": [OpRecord::new(
                "tag-local",
                "v1.2.3",
                OpState::Validated,
                &format!("clean tree, HEAD and local tag at {SHA}"),
            )],
            "schema": "release-ledger/v1",
        })
    );
}

#[test]
fn release_remote_record_validates_or_fails() {
    let candidate = candidate::Candidate::new("1.2.3", SHA).expect("candidate");
    for (ls_remote, state, detail) in [
        (
            Ok(format!("{SHA}\trefs/tags/v1.2.3\n")),
            OpState::Validated,
            format!("remote tag at {SHA}"),
        ),
        (
            Ok(format!("{OTHER}\trefs/tags/v1.2.3\n")),
            OpState::Failed,
            format!(
                "release: remote tag v1.2.3 points at {OTHER}, candidate is {SHA} (git ls-remote --tags {RELEASE_REMOTE})"
            ),
        ),
        (
            Err(ls_remote_failed("fatal: offline")),
            OpState::Failed,
            format!(
                "release: cannot verify remote tag v1.2.3 (git ls-remote --tags {RELEASE_REMOTE} failed: git ls-remote failed: fatal: offline); push it beforehand with owner approval (this program never creates or pushes tags)"
            ),
        ),
    ] {
        assert_eq!(
            release_remote_record(&candidate, RELEASE_REMOTE, ls_remote),
            OpRecord::new("tag-remote", "v1.2.3", state, &detail)
        );
    }
}

#[test]
fn remote_tag_error_fails_closed_without_network_or_tag() {
    let candidate = candidate::Candidate::new("1.2.3", SHA).expect("candidate");
    let output = format!("{SHA}\trefs/tags/v1.2.3\n");
    assert_eq!(
        release_remote_error(&candidate, RELEASE_REMOTE, Ok(output.clone())).expect("remote"),
        SHA
    );
    let error = release_remote_error(
        &candidate,
        RELEASE_REMOTE,
        Err(ls_remote_failed("fatal: unable to access")),
    )
    .expect_err("no network");
    assert!(matches!(error, TagError::RemoteUnreadable { .. }));
    assert_eq!(
        error.to_string(),
        format!(
            "release: cannot verify remote tag v1.2.3 (git ls-remote --tags {RELEASE_REMOTE} failed: git ls-remote failed: fatal: unable to access); push it beforehand with owner approval (this program never creates or pushes tags)"
        )
    );
    let other = candidate::Candidate::new("9.9.9", SHA).expect("candidate");
    let error_third =
        release_remote_error(&other, RELEASE_REMOTE, Ok(output)).expect_err("missing tag");
    assert!(matches!(
        error_third,
        TagError::RemoteTag {
            source: CandidateError::NoRemoteTag { .. },
            ..
        }
    ));
    assert_eq!(
        error_third.to_string(),
        format!(
            "release: remote has no tag v9.9.9 (git ls-remote --tags {RELEASE_REMOTE}); push it beforehand with owner approval (this program never creates or pushes tags)"
        )
    );
}

#[test]
fn remote_tag_error_rejects_a_tag_pointing_elsewhere() {
    let candidate = candidate::Candidate::new("1.2.3", SHA).expect("candidate");
    let output = format!("{OTHER}\trefs/tags/v1.2.3\n");
    let error =
        release_remote_error(&candidate, RELEASE_REMOTE, Ok(output)).expect_err("elsewhere");
    assert!(matches!(error, TagError::RemoteMismatch { .. }));
    assert_eq!(
        error.to_string(),
        format!(
            "release: remote tag v1.2.3 points at {OTHER}, candidate is {SHA} (git ls-remote --tags {RELEASE_REMOTE})"
        )
    );
    let error_fifth = release_remote_error(&candidate, RELEASE_REMOTE, Ok("garbage\n".to_owned()))
        .expect_err("malformed");
    assert_eq!(
        error_fifth.to_string(),
        format!(
            "release: malformed git ls-remote line \"garbage\" (git ls-remote --tags {RELEASE_REMOTE}); push it beforehand with owner approval (this program never creates or pushes tags)"
        )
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
        remote: RELEASE_REMOTE.to_owned(),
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
    assert_eq!(
        error_second.to_string(),
        format!(
            "source_archive: cannot read /nonexistent/pins.bzl: {}",
            fs::read("/nonexistent/pins.bzl").expect_err("missing")
        )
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
}

#[test]
fn the_workspace_dir_must_be_absolute() {
    let scratch = dx_test_scratch::tempdir("dx-release-");
    let absolute = scratch.path().to_str().expect("utf8");
    let read = |value| workspace_dir(&Env::from([("BUILD_WORKSPACE_DIRECTORY", value)]));
    assert_eq!(workspace_dir(&Env::default()), None);
    assert_eq!(read(""), None);
    assert_eq!(read("repo"), None);
    assert_eq!(read(absolute).as_deref(), Some(scratch.path()));
}
