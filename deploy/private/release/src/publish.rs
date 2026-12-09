#[cfg(test)]
mod tests {
    use super::*;

    use crate::cell::tests::{Release, matrix_json, release};

    const TAR: &str = "dx-linux-x86_64-tar-gz";
    const ZIP: &str = "dx-linux-x86_64-zip";

    fn scratch() -> tempfile::TempDir {
        tempfile::TempDir::new().expect("scratch")
    }

    fn write_bytes(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, bytes).expect("write fixture");
        path
    }

    fn write_text(dir: &Path, name: &str, text: &str) -> PathBuf {
        write_bytes(dir, name, text.as_bytes())
    }

    fn notice_fixture(dir: &Path) -> (PathBuf, Vec<PathBuf>) {
        let words_a = "Fixture words for demo-lib-a (MIT).\n";
        let words_b = "Fixture words for demo-lib-b (Apache-2.0).\n";
        let manifest = write_text(
            dir,
            "inventory.txt",
            &format!(
                "demo-lib-b|npm|2.3.4|Apache-2.0|demo-lib-b.txt|{}\ndemo-lib-a|cargo|1.0.0|MIT|demo-lib-a.txt|{}\n",
                crate::notice_text_sha256(words_b),
                crate::notice_text_sha256(words_a)
            ),
        );
        let first = write_text(dir, "demo-lib-a.txt", words_a);
        let second = write_text(dir, "demo-lib-b.txt", words_b);
        (manifest, vec![first, second])
    }

    fn valid_inputs(dir: &Path, release: &Release) -> PublishDryRunInputs {
        let matrix = write_text(dir, "release_matrix.json", &matrix_json(&release.matrix));
        let sbom_artifact = write_bytes(dir, "demo.tar.gz", b"demo artifact\n");
        let digest = dx_digest::sha256_file_hex(&sbom_artifact).expect("digest demo");
        let spdx_text =
            crate::render_spdx("demo.tar.gz", &digest, "dx", "rules_dx").expect("render");
        let spdx = write_text(dir, "sbom_demo.spdx.json", &spdx_text);
        let prov_text =
            crate::render_provenance("demo.tar.gz", &digest, crate::PROVENANCE_BUILDER_RELEASE)
                .expect("render");
        let provenance = write_text(dir, "sbom_demo.provenance.json", &prov_text);
        let (notice_manifest, notice_texts) = notice_fixture(dir);
        let joined = crate::join_notice_entries(
            &std::fs::read_to_string(&notice_manifest).expect("manifest"),
            &notice_texts,
        )
        .expect("join");
        let notice_text = crate::render_notice("//demo:root", &joined);
        let notice = write_text(dir, "notice_demo.NOTICE", &notice_text);
        let release_artifacts_list = write_text(
            dir,
            "release-artifacts.txt",
            "license.toml\nsbom_demo.spdx.json\nsbom_demo.provenance.json\nnotice_demo.NOTICE\n",
        );
        let draft_log = write_text(
            dir,
            "draft-dry-run.log",
            "v0.0.0-dryrun\n--draft --verify-tag\npublishing nothing\n",
        );
        let signing_log = write_text(
            dir,
            "signing-dry-run.log",
            "https://tuf-repo-cdn.sigstore.dev\ncosign sign-blob\nsbom_demo.spdx.json\nsbom_demo.provenance.json\nnotice_demo.NOTICE\n",
        );
        let bcr_log = write_text(dir, "bcr-dry-run.log", "would submit, submitting nothing\n");
        let human_run_log = write_text(
            dir,
            "human-run-dry-run.log",
            "dry run (RELEASE_DRY_RUN=1)\n",
        );
        let release_tests_log = write_text(dir, "release-tests.log", "9 tests pass\n");
        let module_bazel = write_text(
            dir,
            "MODULE.bazel",
            &format!(
                "module(\n    name = \"rules_dx\",\n    version = \"{}\",\n)\nbazel_dep(name = \"x\", version = \"9.9.9\")\n",
                release.expected.version
            ),
        );
        let verify_refusal_log = write_text(
            dir,
            "verify-refusal.log",
            "checksum-only verification is not publisher-identity proof\n",
        );
        PublishDryRunInputs {
            matrix,
            records: release.records(),
            archives: release.archives(),
            expected: release.expected.clone(),
            sbom_artifact,
            spdx,
            provenance,
            notice,
            notice_manifest,
            notice_texts,
            release_artifacts_list,
            draft_log,
            signing_log,
            bcr_logs: vec![bcr_log],
            human_run_log,
            release_tests_log,
            module_bazel,
            verify_refusal_log,
            approve: false,
        }
    }

    fn report_of(outcome: &PublishDryRunOutcome) -> serde_json::Value {
        serde_json::from_str(&outcome.report).expect("report is JSON")
    }

    #[test]
    fn qualified_cells_verify_and_report_from_records() {
        let release = release();
        let dir = scratch();
        let inputs = valid_inputs(dir.path(), &release);
        let outcome = publish_dry_run_check(&inputs).expect("valid stage verifies");
        assert!(outcome.qualified, "{}", outcome.verification);
        assert_ne!(outcome.sbom_digest, "");
        let report = report_of(&outcome);
        assert_eq!(report["schema"], serde_json::json!(REPORT_SCHEMA));
        assert_eq!(report["approved"], serde_json::json!(false));
        assert_eq!(report["published"], serde_json::json!(false));
        assert!(report.get("would_publish").is_none());
        assert!(report.get("not_attempted").is_none());
        let operations = report["operations"].as_array().expect("operations array");
        let names: Vec<_> = operations
            .iter()
            .map(|op| op["operation"].clone())
            .collect();
        for operation in ["bcr", "docs", "publish", "release-upload", "signing"] {
            assert!(
                names.contains(&serde_json::Value::from(operation)),
                "{operation}"
            );
        }
        assert!(
            operations
                .iter()
                .all(|op| op["state"] == serde_json::json!("not-authorized"))
        );
        assert_eq!(report["stray"], serde_json::json!([]));
        let record: cell::CellRecord = serde_json::from_str(
            &std::fs::read_to_string(release.records().join(format!("{TAR}.json")))
                .expect("read record"),
        )
        .expect("record");
        let entry = &report["release_matrix"][0];
        assert_eq!(entry["name"], serde_json::json!(TAR));
        assert_eq!(entry["status"], serde_json::json!("qualified"));
        assert_eq!(entry["archive"], serde_json::json!(record.archive.name));
        assert_eq!(entry["sha256"], serde_json::json!(record.archive.sha256));
        assert_eq!(entry["sha"], serde_json::json!(record.sha));
        assert_eq!(entry["version"], serde_json::json!(record.version));
        assert_eq!(entry["job"], serde_json::json!(record.job));
        assert_eq!(entry["run_id"], serde_json::json!(record.run_id));
        assert_eq!(entry["reasons"], serde_json::json!([]));
        assert_eq!(
            report["artifacts"][0]["sidecar"],
            serde_json::json!(format!("{TAR}.tar.gz.sha256"))
        );
        assert_eq!(report["artifacts"].as_array().map(Vec::len), Some(2));
        assert_eq!(
            report["sbom"]["subject_digest"],
            serde_json::json!(outcome.sbom_digest)
        );
        assert_eq!(report["sbom"]["linkage_ok"], serde_json::json!(true));
        assert_eq!(report["notice"]["header_ok"], serde_json::json!(true));
        assert_eq!(report["packaging"]["ok"], serde_json::json!(true));
        assert_eq!(report["draft_dry_run"]["ok"], serde_json::json!(true));
        assert_eq!(report["signing_dry_run"]["ok"], serde_json::json!(true));
        assert!(outcome.report.ends_with('\n'));
        assert!(!outcome.report.contains("qualified-host-evidence"));
        assert!(!outcome.report.contains("dx_standalone"));
        assert!(outcome.verification.contains(&format!("{TAR} qualified")));
    }

    #[test]
    fn report_release_matrix_follows_matrix_order() {
        let release = release();
        let dir = scratch();
        let outcome = publish_dry_run_check(&valid_inputs(dir.path(), &release)).expect("ok");
        let names: Vec<String> = report_of(&outcome)["release_matrix"]
            .as_array()
            .expect("release_matrix is an array")
            .iter()
            .map(|cell| cell["name"].as_str().expect("name").to_owned())
            .collect();
        assert_eq!(names, vec![TAR, ZIP]);
    }

    fn rejected(release: &Release) -> PublishDryRunOutcome {
        let dir = scratch();
        let outcome = publish_dry_run_check(&valid_inputs(dir.path(), release))
            .expect("a rejected cell still renders the report");
        assert!(!outcome.qualified);
        outcome
    }

    #[test]
    fn missing_record_rejects_only_that_cell() {
        let release = release();
        std::fs::remove_file(release.records().join(format!("{ZIP}.json"))).expect("remove");
        let outcome = rejected(&release);
        let report = report_of(&outcome);
        assert_eq!(
            report["release_matrix"][0]["status"],
            serde_json::json!("qualified")
        );
        assert_eq!(
            report["release_matrix"][1]["status"],
            serde_json::json!("rejected")
        );
        assert_eq!(
            report["release_matrix"][1]["reasons"],
            serde_json::json!(["no record"])
        );
        assert_eq!(report["artifacts"].as_array().map(Vec::len), Some(1));
    }

    #[test]
    fn swapped_archive_rejects_its_cell() {
        let release = release();
        std::fs::write(
            release.archives().join(format!("{TAR}.tar.gz")),
            b"tampered\n",
        )
        .expect("swap");
        let report = report_of(&rejected(&release));
        assert_eq!(
            report["release_matrix"][0]["status"],
            serde_json::json!("rejected")
        );
    }

    #[test]
    fn missing_or_wrong_sidecar_rejects_its_cell() {
        let release = release();
        std::fs::remove_file(release.archives().join(format!("{TAR}.tar.gz.sha256")))
            .expect("remove");
        std::fs::write(
            release.archives().join(format!("{ZIP}.zip.sha256")),
            format!("{}  {ZIP}.zip\n", "0".repeat(64)),
        )
        .expect("wrong");
        let report = report_of(&rejected(&release));
        for index in 0..2 {
            let entry = &report["release_matrix"][index];
            assert_eq!(entry["status"], serde_json::json!("rejected"));
            assert!(
                entry["reasons"][0]
                    .as_str()
                    .is_some_and(|reason| reason.contains("sidecar")),
                "{entry}"
            );
        }
    }

    #[test]
    fn wrong_version_or_sha_rejects_the_cells() {
        let mut release = release();
        release.expected.version = "9.9.9".to_owned();
        release.expected.sha = "b".repeat(40);
        let outcome = rejected(&release);
        assert!(outcome.verification.contains("version is"));
        assert!(outcome.verification.contains("sha is"));
    }

    #[test]
    fn unknown_cell_record_is_stray_and_not_qualified() {
        let release = release();
        release.edit(&format!("{TAR}.json"), |value| {
            value["cell"] = "dx-mystery".into();
        });
        let _unused = std::fs::copy(
            release.records().join(format!("{ZIP}.json")),
            release.records().join("copy.json"),
        )
        .expect("copy");
        let report = report_of(&rejected(&release));
        assert!(
            report["stray"][0]
                .as_str()
                .is_some_and(|stray| stray.contains("unknown cell"))
        );
    }

    #[test]
    fn approved_flag_is_recorded_without_publishing() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        inputs.approve = true;
        let outcome = publish_dry_run_check(&inputs).expect("approved stage verifies");
        let report: serde_json::Value =
            serde_json::from_str(&outcome.report).expect("report is JSON");
        assert_eq!(report["approved"], serde_json::json!(true));
        assert_eq!(report["published"], serde_json::json!(false));
        assert_eq!(report["sbom"]["published"], serde_json::json!(false));
        assert_eq!(
            report["signing_dry_run"]["published"],
            serde_json::json!(false)
        );
    }

    #[test]
    fn mismatched_sbom_digest_fails_closed() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        let zeros = "0".repeat(64);
        let bad = crate::render_spdx("demo.tar.gz", &zeros, "dx", "rules_dx").expect("render");
        inputs.spdx = write_text(dir.path(), "bad.spdx.json", &bad);
        let error = publish_dry_run_check(&inputs).expect_err("mismatched SBOM must fail");
        assert!(
            error.to_string().contains("SBOM validation failed"),
            "got {error}"
        );
        assert!(matches!(error, PublishError::Sbom(_)), "got {error:?}");
    }

    #[test]
    fn malformed_spdx_json_fails_actionable() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        inputs.spdx = write_text(dir.path(), "broken.spdx.json", "{not json");
        let error = publish_dry_run_check(&inputs).expect_err("malformed SPDX must fail");
        assert!(
            error.to_string().contains("SBOM validation failed"),
            "got {error}"
        );
        assert!(matches!(error, PublishError::Sbom(_)), "got {error:?}");
    }

    #[test]
    fn forged_provenance_builder_is_unapproved() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        let digest = dx_digest::sha256_file_hex(&inputs.sbom_artifact).expect("digest");
        let forged =
            crate::render_provenance("demo.tar.gz", &digest, "https://example.test/builder")
                .expect("render");
        inputs.provenance = write_text(dir.path(), "forged.prov.json", &forged);
        let error = publish_dry_run_check(&inputs).expect_err("forged builder must fail");
        assert!(
            error.to_string().contains("SBOM validation failed"),
            "got {error}"
        );
        assert!(matches!(error, PublishError::Sbom(_)), "got {error:?}");
    }

    #[test]
    fn redacted_notice_fails_closed() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        let text = std::fs::read_to_string(&inputs.notice).expect("read notice");
        let redacted = text.replace("Fixture words for demo-lib-a", "REDACTED");
        inputs.notice = write_text(dir.path(), "redacted.NOTICE", &redacted);
        let error = publish_dry_run_check(&inputs).expect_err("redacted NOTICE must fail");
        assert!(
            error.to_string().contains("NOTICE validation failed"),
            "got {error}"
        );
        assert!(matches!(error, PublishError::Notice(_)), "got {error:?}");
    }

    #[test]
    fn release_list_missing_an_entry_fails() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        inputs.release_artifacts_list = write_text(
            dir.path(),
            "short.txt",
            "license.toml\nsbom_demo.spdx.json\n",
        );
        let error = publish_dry_run_check(&inputs).expect_err("short list must fail");
        assert!(
            error.to_string().contains("release artifacts list"),
            "got {error}"
        );
        assert!(
            matches!(
                error,
                PublishError::Missing {
                    what: "release artifacts list",
                    needle: _needle
                }
            ),
            "got {error:?}"
        );
    }

    #[test]
    fn unmarked_bcr_log_without_dry_run_marker_fails() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        let submitted = write_text(dir.path(), "bcr-unmarked.log", "submitted\n");
        inputs.bcr_logs.push(submitted);
        let error = publish_dry_run_check(&inputs).expect_err("unmarked BCR log must fail");
        assert!(error.to_string().contains("BCR dry-run log"), "got {error}");
        assert!(
            matches!(
                error,
                PublishError::Missing {
                    what: "BCR dry-run log",
                    needle: _needle
                }
            ),
            "got {error:?}"
        );
    }

    #[test]
    fn a_module_version_other_than_the_printed_one_fails() {
        let dir = scratch();
        let release = release();
        let inputs = valid_inputs(dir.path(), &release);
        std::fs::write(
            &inputs.module_bazel,
            format!(
                "module(\n    name = \"rules_dx\",\n    version = \"9.9.9\",\n)\nbazel_dep(name = \"x\", version = \"{}\")\n",
                release.expected.version
            ),
        )
        .expect("module");
        let error = publish_dry_run_check(&inputs).expect_err("another version must fail");
        assert!(
            matches!(&error, PublishError::ModuleVersion(version) if *version == release.expected.version),
            "got {error:?}"
        );
    }

    #[test]
    fn no_bcr_log_fails() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        inputs.bcr_logs.clear();
        let error = publish_dry_run_check(&inputs).expect_err("no BCR log must fail");
        assert!(
            error.to_string().contains("no BCR dry-run log"),
            "got {error}"
        );
        assert!(matches!(error, PublishError::NoBcrLog), "got {error:?}");
    }

    #[test]
    fn draft_log_without_placeholder_fails() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        inputs.draft_log = write_text(dir.path(), "draft.log", "--draft --verify-tag\n");
        let error = publish_dry_run_check(&inputs).expect_err("draft without placeholder fails");
        assert!(
            error.to_string().contains("draft dry-run log"),
            "got {error}"
        );
        assert!(
            matches!(
                error,
                PublishError::Missing {
                    what: "draft dry-run log",
                    needle: _needle
                }
            ),
            "got {error:?}"
        );
    }

    #[test]
    fn draft_log_without_publishing_nothing_fails() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        inputs.draft_log = write_text(
            dir.path(),
            "draft.log",
            "v0.0.0-dryrun\n--draft --verify-tag\n",
        );
        let error =
            publish_dry_run_check(&inputs).expect_err("draft without publishing nothing fails");
        assert!(
            error.to_string().contains("publishing nothing"),
            "got {error}"
        );
        assert!(
            matches!(
                error,
                PublishError::Missing {
                    needle: "publishing nothing",
                    what: _what
                }
            ),
            "got {error:?}"
        );
    }

    #[test]
    fn signing_log_without_cosign_fails() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        inputs.signing_log = write_text(
            dir.path(),
            "signing.log",
            "https://tuf-repo-cdn.sigstore.dev\nsbom_demo.spdx.json\nsbom_demo.provenance.json\nnotice_demo.NOTICE\n",
        );
        let error = publish_dry_run_check(&inputs).expect_err("signing without cosign fails");
        assert!(
            error.to_string().contains("signing dry-run log"),
            "got {error}"
        );
        assert!(
            matches!(
                error,
                PublishError::Missing {
                    what: "signing dry-run log",
                    ..
                }
            ),
            "got {error:?}"
        );
    }

    #[test]
    fn missing_matrix_is_a_read_error_with_a_source() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        inputs.matrix = dir.path().join("absent-matrix.json");
        let error = publish_dry_run_check(&inputs).expect_err("missing matrix must fail");
        assert!(
            error
                .to_string()
                .starts_with("publish dry-run: cannot read release matrix "),
            "got {error}"
        );
        assert!(matches!(
            error,
            PublishError::Read {
                what: "release matrix",
                ..
            }
        ));
        assert!(core::error::Error::source(&error).is_some());
    }

    #[test]
    fn bad_matrix_json_is_a_matrix_error() {
        let dir = scratch();
        let release = release();
        let mut inputs = valid_inputs(dir.path(), &release);
        inputs.matrix = write_text(dir.path(), "bad-matrix.json", "{not json");
        let error = publish_dry_run_check(&inputs).expect_err("bad matrix must fail");
        assert!(
            error
                .to_string()
                .starts_with("publish dry-run: release matrix: "),
            "got {error}"
        );
        assert!(matches!(error, PublishError::Matrix(_)), "got {error:?}");
    }

    #[test]
    fn sbom_subject_digest_errors_are_typed() {
        let dir = scratch();
        let bad = write_text(dir.path(), "bad.spdx.json", "{not json");
        let error = sbom_subject_digest(&bad).expect_err("bad JSON");
        assert!(matches!(error, PublishError::SpdxJson(_)), "got {error:?}");
        assert!(
            error
                .to_string()
                .starts_with("publish dry-run: SBOM SPDX is not JSON: ")
        );
        let empty = write_text(dir.path(), "empty.spdx.json", r#"{"packages":[]}"#);
        let empty_error = sbom_subject_digest(&empty).expect_err("no packages");
        assert!(
            matches!(empty_error, PublishError::SpdxNoDigest),
            "got {empty_error:?}"
        );
        assert_eq!(
            empty_error.to_string(),
            "publish dry-run: SBOM SPDX packages[0].checksums[0].checksumValue is missing"
        );
        let blank = write_text(
            dir.path(),
            "blank.spdx.json",
            r#"{"packages":[{"checksums":[{"checksumValue":""}]}]}"#,
        );
        let blank_error = sbom_subject_digest(&blank).expect_err("empty digest");
        assert!(
            matches!(blank_error, PublishError::SpdxEmptyDigest),
            "got {blank_error:?}"
        );
        assert_eq!(
            blank_error.to_string(),
            "publish dry-run: SBOM subject digest is empty"
        );
    }

    #[test]
    fn sha256sum_lines_match_host_format() {
        assert_eq!(
            sha256sum_line("abc", "dx-linux-x86_64"),
            "abc  dx-linux-x86_64\n"
        );
    }
}
use alloc::fmt;
use std::path::{Path, PathBuf};

use dx_atomic_fs::path_io::{self, PathIoError};

use super::cell::{self, CellError, CellOutcome, Expected};
use super::{NoticeError, OpRecord, OpState, SbomError, notice_verify_files, sbom_verify_files};

/// Report schema.
pub const REPORT_SCHEMA: &str = "publish-dry-run/v3";

pub(crate) const SIGNING_TRUST_ROOT: &str = super::SIGNING_TRUST_ROOT;

/// Publish dry run inputs.
#[derive(Debug)]
pub struct PublishDryRunInputs {
    /// The approve.
    pub approve: bool,
    /// The archives.
    pub archives: PathBuf,
    /// The bcr logs.
    pub bcr_logs: Vec<PathBuf>,
    /// The draft log.
    pub draft_log: PathBuf,
    /// The expected.
    pub expected: Expected,
    /// The human run log.
    pub human_run_log: PathBuf,
    /// The matrix.
    pub matrix: PathBuf,
    /// The module bazel.
    pub module_bazel: PathBuf,
    /// The notice.
    pub notice: PathBuf,
    /// The notice manifest.
    pub notice_manifest: PathBuf,
    /// The notice texts.
    pub notice_texts: Vec<PathBuf>,
    /// The provenance.
    pub provenance: PathBuf,
    /// The records.
    pub records: PathBuf,
    /// The release artifacts list.
    pub release_artifacts_list: PathBuf,
    /// The release tests log.
    pub release_tests_log: PathBuf,
    /// The sbom artifact.
    pub sbom_artifact: PathBuf,
    /// The signing log.
    pub signing_log: PathBuf,
    /// The spdx.
    pub spdx: PathBuf,
    /// The verify refusal log.
    pub verify_refusal_log: PathBuf,
}

/// Publish dry run outcome.
#[derive(Debug)]
pub struct PublishDryRunOutcome {
    /// The qualified.
    pub qualified: bool,
    /// The report.
    pub report: String,
    /// The sbom digest.
    pub sbom_digest: String,
    /// The verification.
    pub verification: String,
}

/// Publish error.
#[derive(Debug)]
pub enum PublishError {
    /// Matrix.
    Matrix(CellError),
    /// Missing.
    Missing {
        /// The needle.
        needle: &'static str,
        /// The what.
        what: &'static str,
    },
    /// Module version.
    ModuleVersion(String),
    /// No bcr log.
    NoBcrLog,
    /// Notice.
    Notice(NoticeError),
    /// Read.
    Read {
        /// The source.
        source: PathIoError,
        /// The what.
        what: &'static str,
    },
    /// Render.
    Render(dx_fingerprint::FingerprintError),
    /// Sbom.
    Sbom(SbomError),
    /// Spdx empty digest.
    SpdxEmptyDigest,
    /// Spdx json.
    SpdxJson(serde_json::Error),
    /// Spdx no digest.
    SpdxNoDigest,
}

impl fmt::Display for PublishError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Read {
                what,
                source:
                    PathIoError::Read {
                        ref path,
                        ref source,
                    }
                    | PathIoError::Write {
                        ref path,
                        ref source,
                    }
                    | PathIoError::List {
                        ref path,
                        ref source,
                    }
                    | PathIoError::Create {
                        ref path,
                        ref source,
                    },
            } => write!(
                f,
                "publish dry-run: cannot read {what} {}: {source}",
                path.display()
            ),
            Self::Missing { what, needle } => {
                write!(f, "publish dry-run: {what} missing {needle:?}")
            }
            Self::SpdxJson(ref source) => {
                write!(f, "publish dry-run: SBOM SPDX is not JSON: {source}")
            }
            Self::SpdxNoDigest => f.write_str(
                "publish dry-run: SBOM SPDX packages[0].checksums[0].checksumValue is missing",
            ),
            Self::SpdxEmptyDigest => f.write_str("publish dry-run: SBOM subject digest is empty"),
            Self::Matrix(ref source) => write!(f, "publish dry-run: {source}"),
            Self::Sbom(ref source) => {
                write!(f, "publish dry-run: SBOM validation failed: {source}")
            }
            Self::Notice(ref source) => {
                write!(f, "publish dry-run: NOTICE validation failed: {source}")
            }
            Self::NoBcrLog => f.write_str("publish dry-run: no BCR dry-run log"),
            Self::ModuleVersion(ref version) => write!(
                f,
                "publish dry-run: MODULE.bazel module() does not declare version {version:?}, the version dx prints"
            ),
            Self::Render(ref source) => write!(f, "publish dry-run: cannot render JSON: {source}"),
        }
    }
}

impl core::error::Error for PublishError {
    #[inline]
    fn cause(&self) -> Option<&dyn core::error::Error> {
        self.source()
    }

    #[inline]
    fn description(&self) -> &'static str {
        "description() is deprecated; use Display"
    }

    #[inline]
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match *self {
            Self::Read { ref source, .. } => Some(source),
            Self::SpdxJson(ref source) => Some(source),
            Self::Matrix(ref source) => Some(source),
            Self::Sbom(ref source) => Some(source),
            Self::Notice(ref source) => Some(source),
            Self::Render(ref source) => Some(source),
            Self::Missing { .. }
            | Self::SpdxNoDigest
            | Self::SpdxEmptyDigest
            | Self::NoBcrLog
            | Self::ModuleVersion(_) => None,
        }
    }
}

fn read_text(path: &Path, what: &'static str) -> Result<String, PublishError> {
    path_io::read_to_string(path).map_err(|source| PublishError::Read { what, source })
}

fn require_contains(
    haystack: &str,
    needle: &'static str,
    what: &'static str,
) -> Result<(), PublishError> {
    if haystack.contains(needle) {
        return Ok(());
    }
    Err(PublishError::Missing { what, needle })
}

fn sbom_subject_digest(spdx_path: &Path) -> Result<String, PublishError> {
    let text = read_text(spdx_path, "SBOM SPDX")?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(PublishError::SpdxJson)?;
    let digest = value
        .get("packages")
        .and_then(|packages| packages.as_array())
        .and_then(|packages| packages.first())
        .and_then(|package| package.get("checksums"))
        .and_then(|checksums| checksums.as_array())
        .and_then(|checksums| checksums.first())
        .and_then(|checksum| checksum.get("checksumValue"))
        .and_then(|digest| digest.as_str())
        .ok_or(PublishError::SpdxNoDigest)?;
    if digest.is_empty() {
        return Err(PublishError::SpdxEmptyDigest);
    }
    Ok(digest.to_owned())
}

fn sidecar_error(outcome: &CellOutcome, archives: &Path) -> Option<String> {
    let record = outcome.record.as_ref()?;
    let want = sha256sum_line(&record.archive.sha256, &record.archive.name);
    let path = archives.join(format!("{}.sha256", record.archive.name));
    match std::fs::read_to_string(&path) {
        Ok(text) if text == want => None,
        Ok(text) => Some(format!(
            "sidecar {} is {:?}, want {want:?}",
            path.display(),
            text
        )),
        Err(error) => Some(format!("cannot read sidecar {}: {error}", path.display())),
    }
}

fn cell_entry(outcome: &CellOutcome) -> serde_json::Value {
    let status = if outcome.qualified() {
        "qualified"
    } else {
        "rejected"
    };
    match &outcome.record {
        Some(record) => serde_json::json!({
            "name": outcome.cell,
            "status": status,
            "archive": record.archive.name,
            "sha256": record.archive.sha256,
            "sha": record.sha,
            "version": record.version,
            "job": record.job,
            "run_id": record.run_id,
            "reasons": outcome.reasons,
        }),
        None => serde_json::json!({
            "name": outcome.cell,
            "status": status,
            "archive": null,
            "sha256": null,
            "sha": null,
            "version": null,
            "job": null,
            "run_id": null,
            "reasons": outcome.reasons,
        }),
    }
}

/// Publish dry run check.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn publish_dry_run_check(
    inputs: &PublishDryRunInputs,
) -> Result<PublishDryRunOutcome, PublishError> {
    let matrix_text = read_text(&inputs.matrix, "release matrix")?;
    let matrix = cell::parse_matrix(&matrix_text).map_err(PublishError::Matrix)?;
    let mut verification =
        cell::verify_each(&matrix, &inputs.records, &inputs.archives, &inputs.expected);
    for outcome in &mut verification.cells {
        if let Some(reason) = sidecar_error(outcome, &inputs.archives) {
            outcome.reasons.push(reason);
        }
    }
    let qualified = verification.ok();
    let verification_text = cell::render_verification(&verification);
    let _unused = sbom_verify_files(
        &inputs.sbom_artifact,
        &inputs.spdx,
        &inputs.provenance,
        super::PROVENANCE_BUILDER_RELEASE,
    )
    .map_err(PublishError::Sbom)?;
    let _unused2 = notice_verify_files(
        &inputs.notice,
        &inputs.notice_manifest,
        &inputs.notice_texts,
    )
    .map_err(PublishError::Notice)?;
    check_dry_run_logs(inputs)?;
    let sbom_digest = sbom_subject_digest(&inputs.spdx)?;
    let report =
        render_dry_run_report(inputs, &verification, &sbom_digest).map_err(PublishError::Render)?;
    Ok(PublishDryRunOutcome {
        report,
        sbom_digest,
        qualified,
        verification: verification_text,
    })
}

fn check_dry_run_logs(inputs: &PublishDryRunInputs) -> Result<(), PublishError> {
    let artifacts_list = read_text(&inputs.release_artifacts_list, "release artifacts list")?;
    for required in [
        "license.toml",
        "sbom_demo.spdx.json",
        "sbom_demo.provenance.json",
        "notice_demo.NOTICE",
    ] {
        require_contains(&artifacts_list, required, "release artifacts list")?;
    }
    let draft_log = read_text(&inputs.draft_log, "draft dry-run log")?;
    require_contains(&draft_log, "v0.0.0-dryrun", "draft dry-run log")?;
    require_contains(&draft_log, "--draft --verify-tag", "draft dry-run log")?;
    require_contains(&draft_log, "publishing nothing", "draft dry-run log")?;
    let signing_log = read_text(&inputs.signing_log, "signing dry-run log")?;
    require_contains(&signing_log, "cosign sign-blob", "signing dry-run log")?;
    require_contains(&signing_log, SIGNING_TRUST_ROOT, "signing dry-run log")?;
    require_contains(&signing_log, "sbom_demo.spdx.json", "signing dry-run log")?;
    require_contains(
        &signing_log,
        "sbom_demo.provenance.json",
        "signing dry-run log",
    )?;
    require_contains(&signing_log, "notice_demo.NOTICE", "signing dry-run log")?;
    if inputs.bcr_logs.is_empty() {
        return Err(PublishError::NoBcrLog);
    }
    for path in &inputs.bcr_logs {
        let bcr_log = read_text(path, "BCR dry-run log")?;
        require_contains(
            &bcr_log,
            "would submit, submitting nothing",
            "BCR dry-run log",
        )?;
    }
    let human_run_log = read_text(&inputs.human_run_log, "release driver dry-run log")?;
    require_contains(
        &human_run_log,
        "dry run (RELEASE_DRY_RUN=1)",
        "release driver dry-run log",
    )?;
    let release_tests_log = read_text(&inputs.release_tests_log, "release tests log")?;
    require_contains(&release_tests_log, "tests pass", "release tests log")?;
    let module_text = read_text(&inputs.module_bazel, "MODULE.bazel")?;
    require_contains(&module_text, "name = \"rules_dx\"", "MODULE.bazel")?;
    let module_block = module_text
        .split_once("module(")
        .and_then(|(_, rest)| rest.split_once(')'))
        .map_or("", |(block, _)| block);
    if !module_block.contains(&format!("version = \"{}\"", inputs.expected.version)) {
        return Err(PublishError::ModuleVersion(inputs.expected.version.clone()));
    }
    let verify_log = read_text(&inputs.verify_refusal_log, "install verifier refusal log")?;
    require_contains(
        &verify_log,
        "checksum-only verification is not publisher-identity proof",
        "install verifier refusal log",
    )?;
    Ok(())
}

fn render_dry_run_report(
    inputs: &PublishDryRunInputs,
    verification: &cell::Verification,
    sbom_digest: &str,
) -> Result<String, dx_fingerprint::FingerprintError> {
    let artifacts: Vec<serde_json::Value> = verification
        .cells
        .iter()
        .filter(|outcome| outcome.qualified())
        .filter_map(|outcome| outcome.record.as_ref())
        .map(|record| {
            serde_json::json!({
                "name": record.cell,
                "archive": record.archive.name,
                "sha256": record.archive.sha256,
                "sidecar": format!("{}.sha256", record.archive.name),
            })
        })
        .collect();
    let release_matrix: Vec<serde_json::Value> =
        verification.cells.iter().map(cell_entry).collect();
    crate::pretty_json(&serde_json::json!({
        "approved": inputs.approve,
        "artifacts": artifacts,
        "bcr_shape": {
            "checked": true,
            "mode": "BCR_DRY_RUN=1",
            "module": "rules_dx",
            "submitted": false,
            "target": "//deploy/private/release:bcr_demo",
            "version": "0.0.0",
        },
        "draft_dry_run": {
            "flags": "--draft --verify-tag",
            "ok": true,
            "placeholder": "v0.0.0-dryrun",
            "published": false,
            "target": "//cli/cli:github_draft",
        },
        "exercised": [
            "release cells built and qualified natively by .github/workflows/release-cells.yml on one runner per matrix cell (measured release-cell/v1 records, independent rebuild, consumer build), verified here with cell::verify_each",
            "host releasable unit //deploy/private/release:release_artifacts (audit curator plus host cell archive plus man page plus NOTICE plus SBOM/provenance, publishes nothing)",
            "SBOM/provenance generation //deploy/private/release:sbom_demo (SPDX-2.3 + SLSA v1, subject digest equal to artifact sha256, owner-gated, publishes nothing)",
            "aggregated NOTICE //deploy/private/release:notice_demo (hermetic notice_bundle, byte-identical, missing-notice-text fails, publishes nothing)",
            "draft-only publisher //cli/cli:github_draft staged locally (placeholder v0.0.0-dryrun, draft-only flags, publishes nothing)",
            "owner-gated signing //deploy/private/release:signing_demo in RELEASE_SIGN_DRY_RUN=1 mode (Sigstore keyless + attestation over SBOM pair plus NOTICE, publishes nothing)",
            "Bazel Central Registry shape via //deploy/private/release:bcr_demo in BCR_DRY_RUN=1 mode (rules_dx at 0.0.0, checked not submitted)",
            "human-run driver //deploy/private/release:release_driver dry run (owner approval + tag ceiling, publishes nothing)",
            "install verifier //deploy/private/install:dx_verify refusal proof (checksum-only rejected, TUF trust root, fails before install)",
        ],
        "operations": operations(),
        "notice": {
            "header_ok": true,
            "signed_with_sbom": true,
            "target": "//deploy/private/release:notice_demo",
            "verified": true,
            "published": false,
        },
        "packaging": {
            "curator": "//:audit_curator",
            "ok": true,
            "published": false,
            "sbom_signed_with_notice": true,
            "target": "//deploy/private/release:release_artifacts",
        },
        "published": false,
        "release_matrix": release_matrix,
        "sbom": {
            "linkage_ok": true,
            "predicate": "https://slsa.dev/provenance/v1",
            "published": false,
            "spdx": "SPDX-2.3",
            "subject_digest": sbom_digest,
            "target": "//deploy/private/release:sbom_demo",
            "verified": true,
        },
        "schema": REPORT_SCHEMA,
        "stray": verification.stray,
        "signing_dry_run": {
            "mode": "RELEASE_SIGN_DRY_RUN=1",
            "ok": true,
            "published": false,
            "target": "//deploy/private/release:signing_demo",
            "trust_root": SIGNING_TRUST_ROOT,
        },
        "verify_refusal": {
            "checksum_only_refused": true,
            "installed": false,
            "trust_root": SIGNING_TRUST_ROOT,
            "verifier": "//deploy/private/install:dx_verify",
        },
    }))
}

fn operations() -> Vec<OpRecord> {
    let record = |operation: &str, subject: &str, detail: &str| {
        OpRecord::new(operation, subject, OpState::NotAuthorized, detail)
    };
    vec![
        record(
            "bcr",
            "rules_dx module",
            "BCR submission runs in the bcr job of .github/workflows/release-consumer.yml; dry run does not submit",
        ),
        record(
            "docs",
            ".github/workflows/reusable-docs.yml",
            "docs publishing runs in its own workflow; dry run does not dispatch it",
        ),
        record(
            "publish",
            "GitHub Release",
            "release creation needs owner approval; dry run stages a draft only (//cli/cli:github_draft)",
        ),
        record(
            "release-upload",
            "standalone dx binaries",
            "asset upload needs owner approval; dry run uploads nothing",
        ),
        record(
            "signing",
            "SBOM, provenance and NOTICE",
            "Sigstore signing and attestation run only on release (//deploy/private/release:signing_demo is RELEASE_SIGN_DRY_RUN=1)",
        ),
    ]
}

/// Sha256sum line.
#[must_use]
#[inline]
pub fn sha256sum_line(digest: &str, name: &str) -> String {
    format!("{digest}  {name}\n")
}
