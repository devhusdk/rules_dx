#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;

    const FIRST: &str = "aa";
    const SECOND: &str = "bb";

    struct Fake {
        assets: RefCell<BTreeMap<String, Option<String>>>,
        draft: bool,
        fail_on: Option<&'static str>,
        uploads: RefCell<Vec<String>>,
    }

    impl Fake {
        fn new(draft: bool, assets: &[(&str, Option<&str>)]) -> Self {
            Self {
                draft,
                assets: RefCell::new(
                    assets
                        .iter()
                        .map(|(n, item)| (n.to_string(), item.map(str::to_owned)))
                        .collect(),
                ),
                uploads: RefCell::new(Vec::new()),
                fail_on: None,
            }
        }
    }

    impl ReleaseBackend for Fake {
        fn upload(&self, _tag: &str, path: &str) -> Result<String, LedgerError> {
            if self.fail_on.is_some_and(|bad| path.ends_with(bad)) {
                return Err(LedgerError::GhFailed {
                    stderr: "boom".to_owned(),
                });
            }
            let name = path.rsplit('/').next().unwrap_or(path).to_owned();
            let sha = if name == "a.bin" { FIRST } else { SECOND };
            self.uploads.borrow_mut().push(name.clone());
            let _unused = self.assets.borrow_mut().insert(name, Some(sha.to_owned()));
            Ok(String::new())
        }

        fn view(&self, _tag: &str) -> Result<String, LedgerError> {
            let assets: Vec<_> = self
                .assets
                .borrow()
                .iter()
                .map(|(n, digest)| {
                    serde_json::json!({"name": n, "digest": digest.as_ref().map(|item| format!("sha256:{item}"))})
                })
                .collect();
            Ok(serde_json::json!({"draft": self.draft, "assets": assets}).to_string())
        }
    }

    fn staged() -> Vec<(String, String)> {
        vec![
            ("a.bin".into(), FIRST.into()),
            ("b.bin".into(), SECOND.into()),
        ]
    }

    fn paths() -> BTreeMap<String, String> {
        staged()
            .into_iter()
            .map(|(name, _)| (name.clone(), format!("/out/{name}")))
            .collect()
    }

    fn run(fake: &Fake, approved: bool) -> Vec<OpRecord> {
        sync_assets(fake, "v1.2.3", &staged(), &paths(), approved)
    }

    fn states(records: &[OpRecord]) -> Vec<OpState> {
        records.iter().map(|item| item.state).collect()
    }

    #[test]
    fn absent_assets_are_uploaded_then_validated() {
        let fake = Fake::new(true, &[]);
        let records = run(&fake, true);
        assert_eq!(fake.uploads.borrow().len(), 2);
        assert_eq!(states(&records), vec![OpState::Validated; 2]);
        assert_eq!(ledger_exit(&records), 0i32);
    }

    #[test]
    fn repeat_run_uploads_nothing() {
        let fake = Fake::new(true, &[("a.bin", Some(FIRST)), ("b.bin", Some(SECOND))]);
        let records = run(&fake, true);
        assert!(fake.uploads.borrow().is_empty());
        assert_eq!(states(&records), vec![OpState::Validated; 2]);
    }

    #[test]
    fn mismatched_missing_digest_and_extra_assets_fail() {
        let fake = Fake::new(
            true,
            &[
                ("a.bin", Some("zz")),
                ("b.bin", None),
                ("c.bin", Some("cc")),
            ],
        );
        let records = run(&fake, true);
        assert_eq!(states(&records), vec![OpState::Failed; 3]);
        assert!(fake.uploads.borrow().is_empty());
        assert_eq!(ledger_exit(&records), 1i32);
    }

    #[test]
    fn published_release_is_never_uploaded_to() {
        let fake = Fake::new(false, &[("a.bin", Some(FIRST))]);
        let records = run(&fake, true);
        assert!(fake.uploads.borrow().is_empty());
        assert_eq!(states(&records), vec![OpState::Validated, OpState::Partial]);
        assert_eq!(ledger_exit(&records), 1i32);
    }

    #[test]
    fn upload_error_fails() {
        let mut fake = Fake::new(true, &[]);
        fake.fail_on = Some("a.bin");
        let records = run(&fake, true);
        assert!(records.iter().any(|item| item.state == OpState::Failed));
        assert!(
            records
                .iter()
                .any(|item| item.subject == "a.bin" && item.detail == "upload failed: boom")
        );
        assert_eq!(ledger_exit(&records), 1i32);
    }

    #[test]
    fn interrupted_second_upload_is_partial() {
        let mut fake = Fake::new(true, &[]);
        fake.fail_on = Some("b.bin");
        let records = run(&fake, true);
        assert_eq!(fake.uploads.borrow().as_slice(), ["a.bin"]);
        assert_eq!(states(&records), vec![OpState::Validated, OpState::Partial]);
        assert_eq!(ledger_exit(&records), 1i32);
    }

    #[test]
    fn assets_after_a_failed_upload_are_recorded() {
        let mut fake = Fake::new(true, &[]);
        fake.fail_on = Some("a.bin");
        let records = run(&fake, true);
        assert!(fake.uploads.borrow().is_empty());
        assert_eq!(states(&records), vec![OpState::Failed; 2]);
        assert_eq!(records[1].subject, "b.bin");
        assert_eq!(records[1].detail, "not uploaded: an earlier upload failed");
    }

    #[test]
    fn an_accepted_upload_the_release_does_not_list_fails() {
        struct Dropping;
        impl ReleaseBackend for Dropping {
            fn upload(&self, _: &str, _: &str) -> Result<String, LedgerError> {
                Ok(String::new())
            }
            fn view(&self, _: &str) -> Result<String, LedgerError> {
                Ok(r#"{"draft": true, "assets": []}"#.to_owned())
            }
        }
        let records = sync_assets(&Dropping, "v1", &staged(), &paths(), true);
        assert_eq!(states(&records), vec![OpState::Failed; 2]);
        assert_eq!(
            records[0].detail,
            "uploaded, but the release does not list the asset"
        );
        assert_eq!(ledger_exit(&records), 1i32);
    }

    #[test]
    fn unapproved_is_not_authorized_and_uploads_nothing() {
        let fake = Fake::new(true, &[]);
        let records = run(&fake, false);
        assert!(fake.uploads.borrow().is_empty());
        assert_eq!(states(&records), vec![OpState::NotAuthorized; 2]);
        assert_eq!(ledger_exit(&records), 0i32);
    }

    #[test]
    fn view_error_fails() {
        struct Down;
        impl ReleaseBackend for Down {
            fn upload(&self, _: &str, _: &str) -> Result<String, LedgerError> {
                Err(LedgerError::GhFailed {
                    stderr: "offline".to_owned(),
                })
            }
            fn view(&self, _: &str) -> Result<String, LedgerError> {
                Err(LedgerError::GhFailed {
                    stderr: "offline".to_owned(),
                })
            }
        }
        let records = sync_assets(&Down, "v1", &staged(), &paths(), true);
        assert_eq!(states(&records), vec![OpState::Failed]);
        assert_eq!(records[0].detail, "offline");
    }

    #[test]
    fn ledger_renders_sorted_kebab_case_json() {
        let text = render_ledger(&[
            OpRecord::new("z", "s", OpState::NotAuthorized, "d"),
            OpRecord::new("a", "s", OpState::Executed, "d"),
        ]);
        assert!(text.contains("\"schema\": \"release-ledger/v1\""));
        assert!(text.contains("not-authorized"));
        assert!(text.find("\"a\"").unwrap() < text.find("\"z\"").unwrap());
        let error = parse_release_assets("not json").unwrap_err();
        assert!(matches!(error, LedgerError::ReleaseJson(_)));
        assert!(
            error
                .to_string()
                .starts_with("release: cannot parse release JSON: ")
        );
    }
}
use alloc::collections::BTreeMap;
use alloc::fmt;

use serde::{Deserialize, Serialize};

/// Ledger schema.
pub const LEDGER_SCHEMA: &str = "release-ledger/v1";

/// Op state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OpState {
    /// Executed.
    Executed,
    /// Failed.
    Failed,
    /// Not authorized.
    NotAuthorized,
    /// Partial.
    Partial,
    /// Validated.
    Validated,
}

/// Op record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpRecord {
    /// The detail.
    pub detail: String,
    /// The operation.
    pub operation: String,
    /// The state.
    pub state: OpState,
    /// The subject.
    pub subject: String,
}

impl OpRecord {
    /// New.
    #[must_use]
    #[inline]
    pub fn new(operation: &str, subject: &str, state: OpState, detail: &str) -> Self {
        Self {
            operation: operation.to_owned(),
            subject: subject.to_owned(),
            state,
            detail: detail.to_owned(),
        }
    }
}

/// Ledger error.
#[derive(Debug)]
pub enum LedgerError {
    /// Gh failed.
    GhFailed {
        /// Standard error of the failed command.
        stderr: String,
    },
    /// Gh run.
    GhRun(dx_process_core::capture::RunError),
    /// Release json.
    ReleaseJson(serde_json::Error),
}

impl fmt::Display for LedgerError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::ReleaseJson(ref source) => {
                write!(f, "release: cannot parse release JSON: {source}")
            }
            Self::GhRun(ref source) => write!(f, "cannot run gh: {source}"),
            Self::GhFailed { ref stderr } => f.write_str(stderr),
        }
    }
}

impl core::error::Error for LedgerError {
    #[inline]
    fn cause(&self) -> Option<&dyn core::error::Error> {
        self.source()
    }

    #[inline]
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match *self {
            Self::ReleaseJson(ref source) => Some(source),
            Self::GhRun(ref source) => Some(source),
            Self::GhFailed { .. } => None,
        }
    }
}

/// Remote release.
#[derive(Debug, PartialEq, Eq)]
pub struct RemoteRelease {
    /// The assets.
    pub assets: BTreeMap<String, Option<String>>,
    /// The draft.
    pub draft: bool,
}

#[derive(Deserialize)]
struct ReleaseJson {
    #[serde(default)]
    assets: Vec<AssetJson>,
    #[serde(default)]
    draft: bool,
}

#[derive(Deserialize)]
struct AssetJson {
    digest: Option<String>,
    name: String,
}

/// Release backend.
pub trait ReleaseBackend {
    /// Upload.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    fn upload(&self, tag: &str, path: &str) -> Result<String, LedgerError>;
    /// View.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    fn view(&self, tag: &str) -> Result<String, LedgerError>;
}

/// Render ledger.
#[must_use]
#[inline]
pub fn render_ledger(records: &[OpRecord]) -> String {
    let mut sorted = records.to_vec();
    sorted.sort_by(|item, right| {
        (&item.operation, &item.subject).cmp(&(&right.operation, &right.subject))
    });
    let value = serde_json::json!({ "records": sorted, "schema": LEDGER_SCHEMA });
    let mut text = serde_json::to_string_pretty(&value).unwrap_or_default();
    text.push('\n');
    text
}

/// Ledger exit.
#[must_use]
#[inline]
pub fn ledger_exit(records: &[OpRecord]) -> i32 {
    let bad = records
        .iter()
        .any(|record| matches!(record.state, OpState::Failed | OpState::Partial));
    i32::from(bad)
}

/// Parse release assets.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse_release_assets(json: &str) -> Result<RemoteRelease, LedgerError> {
    let release: ReleaseJson = serde_json::from_str(json).map_err(LedgerError::ReleaseJson)?;
    let assets = release
        .assets
        .into_iter()
        .map(|asset| {
            let digest = asset
                .digest
                .as_deref()
                .and_then(|text| text.strip_prefix("sha256:"))
                .map(str::to_owned);
            (asset.name, digest)
        })
        .collect();
    Ok(RemoteRelease {
        draft: release.draft,
        assets,
    })
}

/// Reconcile assets.
#[must_use]
#[inline]
pub fn reconcile_assets(
    staged: &[(String, String)],
    remote: &RemoteRelease,
    approved: bool,
) -> (Vec<OpRecord>, Vec<String>) {
    let mut records = Vec::new();
    let mut pending = Vec::new();
    for (name, sha) in staged {
        match remote.assets.get(name) {
            None if !approved => records.push(OpRecord::new(
                "asset-upload",
                name,
                OpState::NotAuthorized,
                "upload needs owner approval",
            )),
            None if !remote.draft => records.push(OpRecord::new(
                "asset-upload",
                name,
                OpState::Partial,
                "release is published; asset is missing and will not be added",
            )),
            None => pending.push(name.clone()),
            Some(Some(digest)) if digest == sha => records.push(OpRecord::new(
                "asset-upload",
                name,
                OpState::Validated,
                "remote digest matches",
            )),
            Some(Some(digest)) => records.push(OpRecord::new(
                "asset-upload",
                name,
                OpState::Failed,
                &format!("mismatched existing asset: remote sha256 {digest}, staged {sha}"),
            )),
            Some(None) => records.push(OpRecord::new(
                "asset-upload",
                name,
                OpState::Failed,
                "mismatched existing asset: remote has no sha256 digest",
            )),
        }
    }
    for name in remote.assets.keys() {
        if !staged.iter().any(|(staged_name, _)| staged_name == name) {
            records.push(OpRecord::new(
                "asset-upload",
                name,
                OpState::Failed,
                "unexpected extra asset on the release",
            ));
        }
    }
    (records, pending)
}

/// Sync assets.
#[inline]
pub fn sync_assets(
    backend: &dyn ReleaseBackend,
    tag: &str,
    staged: &[(String, String)],
    paths: &BTreeMap<String, String>,
    approved: bool,
) -> Vec<OpRecord> {
    let first = backend
        .view(tag)
        .and_then(|json| parse_release_assets(&json));
    let remote = match first {
        Ok(remote) => remote,
        Err(err) => {
            return vec![OpRecord::new(
                "release-view",
                tag,
                OpState::Failed,
                &err.to_string(),
            )];
        }
    };
    let (records, pending) = reconcile_assets(staged, &remote, approved);
    if pending.is_empty() {
        return records;
    }
    let mut failures = Vec::new();
    let mut attempted = 0;
    for name in &pending {
        attempted += 1;
        let path = paths.get(name).map_or(name.as_str(), String::as_str);
        if let Err(err) = backend.upload(tag, path) {
            failures.push((name.clone(), err));
            break;
        }
    }
    let after = backend
        .view(tag)
        .and_then(|json| parse_release_assets(&json));
    let refreshed = match after {
        Ok(refreshed) => refreshed,
        Err(err) => {
            return vec![OpRecord::new(
                "release-view",
                tag,
                OpState::Failed,
                &err.to_string(),
            )];
        }
    };
    let (mut merged, missing) = reconcile_assets(staged, &refreshed, approved);
    for name in &missing {
        if failures.iter().any(|(failed, _)| failed == name) {
            continue;
        }
        let detail = if pending.iter().take(attempted).any(|asked| asked == name) {
            "uploaded, but the release does not list the asset"
        } else {
            "not uploaded: an earlier upload failed"
        };
        merged.push(OpRecord::new("asset-upload", name, OpState::Failed, detail));
    }
    let uploaded_any = pending
        .iter()
        .any(|name| refreshed.assets.contains_key(name));
    for (name, err) in failures {
        let state = if uploaded_any {
            OpState::Partial
        } else {
            OpState::Failed
        };
        merged.retain(|record| record.subject != name);
        merged.push(OpRecord::new(
            "asset-upload",
            &name,
            state,
            &format!("upload failed: {err}"),
        ));
    }
    merged.sort_by(|item, right| item.subject.cmp(&right.subject));
    merged
}
