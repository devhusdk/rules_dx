use super::{Candidate, Fetch, Findings, LookupError};
use crate::edit::gha::{
    parse_workflow_pins, resolve_sha_from_commit_response, split_pin, version_numbers as numbers,
};
use alloc::collections::BTreeMap;
use dx_adopt::scaffold::is_dx_bazel_pin;
use dx_error::DxError;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://api.github.com";

pub const ACTIONS_SET: &str = "github-actions";

const BAZELVERSION_SET: &str = super::bcr::SET;

pub const BAZELVERSION_PACKAGE: &str = ".bazelversion";

const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

const NO_RELEASE: &str = "no GitHub release";

pub(crate) struct Release {
    pub(crate) assets_updated: Option<String>,
    pub(crate) published: Option<String>,
    pub(crate) tag: String,
}

#[inline]
pub fn actions(
    workflows: &[(String, String)],
    only: &[String],
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let mut found = Findings::default();
    let mut pins: BTreeMap<String, Vec<Option<String>>> = BTreeMap::new();
    for entry in workflows {
        let (path, text) = (&entry.0, &entry.1);
        let parsed = match parse_workflow_pins(text) {
            Ok(parsed) => parsed,
            Err(error) => {
                found
                    .errors
                    .push(problem(ACTIONS_SET, path, error.to_string()));
                continue;
            }
        };
        for pin in parsed.pins {
            let Some((action, reference)) = split_pin(&pin.value) else {
                continue;
            };
            if action.starts_with("./") || action.starts_with("docker://") {
                continue;
            }
            let mut parts = action.split('/');
            let (Some(owner), Some(repo)) = (parts.next(), parts.next()) else {
                continue;
            };
            let package = format!("{owner}/{repo}").to_ascii_lowercase();
            if !only.is_empty() && !only.iter().any(|name| name.eq_ignore_ascii_case(&package)) {
                continue;
            }
            pins.entry(package)
                .or_default()
                .push(current_version(reference, pin.comment.as_deref()));
        }
    }
    for (package, currents) in pins {
        let mut release = None;
        for current in currents {
            let Some(known) = current else {
                found.unknown.push(problem(
                    ACTIONS_SET,
                    &package,
                    "no version tag or `# vN` comment".to_owned(),
                ));
                continue;
            };
            if release.is_none() {
                release = Some(stable_release(&package, base, fetch));
            }
            judge(ACTIONS_SET, &package, known, release.as_ref(), &mut found);
        }
    }
    found.unknown.dedup();
    found.errors.dedup();
    found.candidates.dedup();
    found
}

#[inline]
pub fn bazelversion(text: &str, base: &str, fetch: &dyn Fetch) -> Findings {
    let mut found = Findings::default();
    let current = text.trim();
    if is_dx_bazel_pin(current) {
        return found;
    }
    if numbers(current).is_none() {
        found.unknown.push(problem(
            BAZELVERSION_SET,
            BAZELVERSION_PACKAGE,
            format!("`{current}` is not a version number"),
        ));
        return found;
    }
    let release = stable_release("bazelbuild/bazel", base, fetch);
    judge(
        BAZELVERSION_SET,
        BAZELVERSION_PACKAGE,
        current.to_owned(),
        Some(&release),
        &mut found,
    );
    for candidate in &mut found.candidates {
        candidate.repo = Some("bazelbuild/bazel".to_owned());
    }
    found
}

fn problem(set: &str, package: &str, reason: String) -> LookupError {
    LookupError {
        location: None,
        package: package.to_owned(),
        reason,
        set: set.to_owned(),
    }
}

pub(crate) fn is_commit(reference: &str) -> bool {
    reference.len() == 40 && reference.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn current_version(reference: &str, comment: Option<&str>) -> Option<String> {
    let candidate = if is_commit(reference) {
        comment?.split_whitespace().next()?
    } else {
        reference
    };
    numbers(candidate).map(|_| candidate.to_owned())
}

fn judge(
    set: &str,
    package: &str,
    current: String,
    release: Option<&Result<Release, LookupError>>,
    found: &mut Findings,
) {
    let latest = match release.map(Result::as_ref) {
        Some(Ok(fresh)) => fresh,
        Some(Err(error)) => {
            let lookup_error = LookupError {
                location: None,
                package: package.to_owned(),
                reason: error.reason.clone(),
                set: set.to_owned(),
            };
            if lookup_error.reason == NO_RELEASE {
                found.unknown.push(lookup_error);
            } else {
                found.errors.push(lookup_error);
            }
            return;
        }
        None => return,
    };
    let (Some(have), Some(newest)) = (numbers(&current), numbers(&latest.tag)) else {
        return;
    };
    let mut padded = newest;
    padded.resize(padded.len().max(have.len()), 0);
    if padded
        .get(..have.len())
        .is_some_and(|head| head > have.as_slice())
    {
        found.candidates.push(Candidate {
            current,
            latest: latest.tag.clone(),
            package: package.to_owned(),
            prerelease: false,
            published: latest.published.clone(),
            repo: super::github_repo(&format!("github.com/{package}")),
            set: set.to_owned(),
            tags: None,
        });
    }
}

#[inline]
pub fn commit_sha(
    package: &str,
    tag: &str,
    base: &str,
    fetch: &dyn Fetch,
) -> Result<String, DxError> {
    let encoded = utf8_percent_encode(tag, UNRESERVED);
    let body = fetch.get(&format!("{base}/repos/{package}/commits/{encoded}"))?;
    resolve_sha_from_commit_response(&body).map_err(|error| DxError::failure(error.to_string()))
}

fn stable_release(package: &str, base: &str, fetch: &dyn Fetch) -> Result<Release, LookupError> {
    let release = latest_release(package, base, fetch)
        .map_err(|error| problem("", package, error.to_string()))?;
    if release.tag.contains('-') {
        return Err(problem("", package, NO_RELEASE.to_owned()));
    }
    Ok(release)
}

pub(crate) fn latest_release(
    package: &str,
    base: &str,
    fetch: &dyn Fetch,
) -> Result<Release, DxError> {
    let body = fetch
        .get(&format!("{base}/repos/{package}/releases/latest"))
        .map_err(|error| {
            if error.message() == "HTTP 404" {
                DxError::failure(NO_RELEASE)
            } else {
                error
            }
        })?;
    read_release(&parse(&body)?)
}

pub(crate) fn recent_releases(
    package: &str,
    base: &str,
    fetch: &dyn Fetch,
) -> Result<Vec<Release>, DxError> {
    let listing = parse(&fetch.get(&format!("{base}/repos/{package}/releases"))?)?;
    listing
        .as_array()
        .into_iter()
        .flatten()
        .filter(|release| {
            ["draft", "prerelease"]
                .iter()
                .all(|flag| release.get(flag).and_then(Value::as_bool) != Some(true))
        })
        .map(read_release)
        .collect()
}

fn parse(body: &str) -> Result<Value, DxError> {
    serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))
}

fn read_release(json: &Value) -> Result<Release, DxError> {
    let text = |key: &str| json.get(key).and_then(Value::as_str).map(str::to_owned);
    let assets = json.get("assets").and_then(Value::as_array);
    Ok(Release {
        assets_updated: assets
            .into_iter()
            .flatten()
            .filter_map(|asset| asset.get("updated_at")?.as_str())
            .max()
            .map(str::to_owned),
        published: text("published_at"),
        tag: text("tag_name").ok_or_else(|| DxError::failure("release has no tag_name"))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;
    use core::cell::RefCell;
    use dx_adopt::scaffold::plan_init_files;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn flow(uses: &str) -> (String, String) {
        (
            "w.yml".to_owned(),
            format!("jobs:\n  a:\n    steps:\n      - uses: {uses}\n"),
        )
    }

    fn release(tag: &str) -> String {
        format!("{{\"tag_name\":\"{tag}\",\"published_at\":\"2026-01-01T00:00:00Z\"}}")
    }

    fn run(uses: &str, body: Result<String, DxError>) -> Findings {
        actions(&[flow(uses)], &[], "b", &move |_: &str| body.clone())
    }

    #[test]
    fn recent_releases_leaves_out_drafts_and_prereleases() {
        let listing = r#"[
            {"tag_name":"v3","draft":true,"prerelease":false},
            {"tag_name":"nightly","draft":false,"prerelease":true},
            {"tag_name":"v2","draft":false,"prerelease":false,"published_at":"2026-01-01T00:00:00Z"},
            {"tag_name":"v1"}
        ]"#;
        let found = recent_releases("o/r", "b", &|url: &str| {
            assert_eq!(url, "b/repos/o/r/releases");
            Ok(listing.to_owned())
        })
        .expect("releases");
        let got: Vec<(&str, Option<&str>)> = found
            .iter()
            .map(|release| (release.tag.as_str(), release.published.as_deref()))
            .collect();
        assert_eq!(got, [("v2", Some("2026-01-01T00:00:00Z")), ("v1", None)]);
    }

    #[test]
    fn commit_sha_asks_for_the_encoded_tag() {
        let seen = RefCell::new(String::new());
        let got = commit_sha("o/r", "release/v5", "b", &|url: &str| {
            *seen.borrow_mut() = url.to_owned();
            Ok(format!("{{\"sha\":\"{SHA}\"}}"))
        });
        assert_eq!(got.as_deref(), Ok(SHA));
        assert_eq!(*seen.borrow(), "b/repos/o/r/commits/release%2Fv5");
    }

    #[test]
    fn commit_sha_reports_fetch_and_upstream_errors() {
        let missing = commit_sha("o/r", "v9", "b", &|_: &str| {
            Err(DxError::failure("HTTP 404"))
        });
        assert_eq!(missing, Err(DxError::failure("HTTP 404")));
        let upstream = commit_sha("o/r", "v9", "b", &|_: &str| {
            Ok("{\"message\":\"No commit found\"}".to_owned())
        });
        assert!(
            upstream
                .expect_err("error")
                .message()
                .contains("No commit found")
        );
    }

    #[test]
    fn comment_version_behind_is_a_candidate() {
        let found = run(&format!("o/r@{SHA} # v4"), Ok(release("v5.0.0")));
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.candidates[0].current, "v4");
        assert_eq!(found.candidates[0].latest, "v5.0.0");
        assert_eq!(
            found.candidates[0].published.as_deref(),
            Some("2026-01-01T00:00:00Z")
        );
    }

    #[test]
    fn same_major_is_current() {
        let found = run("o/r@v7", Ok(release("v7.0.1")));
        assert_eq!(found, Findings::default());
    }

    #[test]
    fn newer_pin_is_not_a_downgrade() {
        assert_eq!(run("o/r@v9", Ok(release("v7.0.1"))), Findings::default());
    }

    #[test]
    fn unreadable_pins_are_unknown() {
        for uses in [format!("o/r@{SHA}"), "o/r@main".to_owned()] {
            let found = run(&uses, Ok(release("v5.0.0")));
            assert_eq!(found.unknown.len(), 1, "{uses}");
            assert_eq!(found.candidates, Vec::<Candidate>::new());
        }
    }

    #[test]
    fn local_and_docker_pins_are_skipped() {
        let fetch = |_: &str| -> Result<String, DxError> { panic!("no fetch") };
        let flows = [flow("./local"), flow("docker://alpine:3")];
        assert_eq!(actions(&flows, &[], "b", &fetch), Findings::default());
    }

    #[test]
    fn missing_release_is_unknown_and_bad_json_is_an_error() {
        let missing = run("o/r@v1", Err(DxError::failure("HTTP 404")));
        assert_eq!(missing.unknown[0].reason, "no GitHub release");
        assert_eq!(missing.errors, Vec::<LookupError>::new());
        let bad_json = run("o/r@v1", Ok("nope".into()));
        assert_eq!(bad_json.errors.len(), 1);
        let forbidden = run("o/r@v1", Err(DxError::failure("HTTP 403")));
        assert_eq!(forbidden.errors.len(), 1);
    }

    #[test]
    fn prerelease_tags_are_not_offered() {
        let found = run("o/r@v1", Ok(release("v2.0.0-rc1")));
        assert_eq!(found.candidates, Vec::<Candidate>::new());
    }

    #[test]
    fn one_fetch_per_repo() {
        let calls = Cell::new(0i32);
        let fetch = |url: &str| {
            calls.set(calls.get() + 1i32);
            assert_eq!(url, "b/repos/o/r/releases/latest");
            Ok(release("v5.0.0"))
        };
        let flows = [flow("o/r@v1"), flow("O/R/sub@v2")];
        let found = actions(&flows, &[], "b", &fetch);
        assert_eq!(calls.get(), 1i32);
        assert_eq!(found.candidates.len(), 2);
    }

    #[test]
    fn only_filters_repos() {
        let fetch = |_: &str| Ok(release("v5.0.0"));
        let flows = [flow("o/r@v1"), flow("x/y@v1")];
        let found = actions(&flows, &["x/y".to_owned()], "b", &fetch);
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.candidates[0].package, "x/y");
    }

    #[test]
    fn bazelversion_cases() {
        let fetch = |url: &str| {
            assert_eq!(url, "b/repos/bazelbuild/bazel/releases/latest");
            Ok(release("8.4.0"))
        };
        let found = bazelversion("8.3.1\n", "b", &fetch);
        assert_eq!(found.candidates[0].latest, "8.4.0");
        assert_eq!(found.candidates[0].package, ".bazelversion");
        assert_eq!(
            found.candidates[0].repo.as_deref(),
            Some("bazelbuild/bazel")
        );
        assert_eq!(bazelversion("9.0.0", "b", &fetch), Findings::default());
        assert_eq!(bazelversion("latest", "b", &fetch).unknown.len(), 1);
    }

    #[test]
    fn the_bazel_dx_init_pins_is_left_to_dx_upgrade() {
        let fetch = |url: &str| -> Result<String, DxError> { panic!("looked up {url}") };
        let files = plan_init_files("demo").expect("init plans");
        let pin = files
            .iter()
            .find(|file| file.path == ".bazelversion")
            .expect("init writes .bazelversion");
        assert_eq!(bazelversion(&pin.content, "b", &fetch), Findings::default());
        let newer = format!("{}0\n", pin.content.trim_end());
        assert_eq!(bazelversion(&newer, "b", &fetch), Findings::default());
    }
}
