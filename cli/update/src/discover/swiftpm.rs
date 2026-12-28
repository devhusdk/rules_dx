use super::{Candidate, Fetch, Findings, LookupError, github_repo, wanted};
use dx_error::DxError;
use dx_lockfiles::package_resolved::Pin;
use semver::Version;
use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://api.github.com";

const MAX_PAGES: usize = 50;
const NO_VERSION: &str = "no version tag";
const PER_PAGE: usize = 100;

#[inline]
pub fn outdated(
    set: &str,
    pins: &[Pin],
    only: &[String],
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let mut found = Findings::default();
    for pin in pins {
        let Some(current) = pin.version.as_deref() else {
            continue;
        };
        let package = pin.name();
        if !wanted(only, &package) || !package.starts_with("github.com/") {
            continue;
        }
        let Some(repo) = github_repo(&package) else {
            continue;
        };
        let error = |reason: String| LookupError {
            location: None,
            package: package.clone(),
            reason,
            set: set.to_owned(),
        };
        let Ok(current_version) = Version::parse(current) else {
            found
                .errors
                .push(error(format!("invalid version {current}")));
            continue;
        };
        let (latest, tag) = match newest_tag(base, &repo, prereleases, fetch) {
            Ok(Some(newest)) => newest,
            Ok(None) => {
                found.unknown.push(error(NO_VERSION.to_owned()));
                continue;
            }
            Err(reason) => {
                found.errors.push(error(reason.to_string()));
                continue;
            }
        };
        if latest <= current_version {
            continue;
        }
        let prefix = if tag.starts_with('v') { "v" } else { "" };
        found.candidates.push(Candidate {
            current: current.to_owned(),
            latest: latest.to_string(),
            package: package.clone(),
            prerelease: !latest.pre.is_empty(),
            published: None,
            repo: Some(repo),
            set: set.to_owned(),
            tags: Some((format!("{prefix}{current}"), tag)),
        });
    }
    found
}

#[inline]
pub fn latest_stable(name: &str, base: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    let repo =
        github_repo(name).ok_or_else(|| DxError::failure("dx reads tags from github.com only"))?;
    newest_tag(base, &repo, false, fetch)?
        .map(|(version, _)| version.to_string())
        .ok_or_else(|| DxError::failure(NO_VERSION))
}

fn newest_tag(
    base: &str,
    repo: &str,
    prereleases: bool,
    fetch: &dyn Fetch,
) -> Result<Option<(Version, String)>, DxError> {
    let first = format!("{base}/repos/{repo}/tags?per_page={PER_PAGE}");
    for page in 1..=MAX_PAGES {
        let url = match page {
            1 => first.clone(),
            _ => format!("{first}&page={page}"),
        };
        let tags: Vec<Value> = serde_json::from_str(&fetch.get(&url)?)
            .map_err(|error| DxError::failure(format!("invalid tag list from {url}: {error}")))?;
        let found = newest(&tags, prereleases);
        if found.is_some() || tags.len() < PER_PAGE {
            return Ok(found);
        }
    }
    Ok(None)
}

fn newest(tags: &[Value], prereleases: bool) -> Option<(Version, String)> {
    tags.iter()
        .filter_map(|tag| tag.get("name").and_then(Value::as_str))
        .filter_map(|tag| {
            let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()?;
            (prereleases || version.pre.is_empty()).then(|| (version, tag.to_owned()))
        })
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(location: &str, version: &str) -> Pin {
        Pin {
            branch: None,
            identity: "x".to_owned(),
            is_local: false,
            location: location.to_owned(),
            revision: Some("r".to_owned()),
            version: Some(version.to_owned()),
        }
    }

    fn tags(url: &str) -> Result<String, DxError> {
        Ok(match url.split("/repos/").nth(1).unwrap_or("") {
            unit if unit.starts_with("apple/swift-argument-parser/") => {
                r#"[{"name":"1.9.0-beta.1"},{"name":"1.8.3"},{"name":"1.8.2"},{"name":"docs"}]"#
            }
            unit if unit.starts_with("vapor/vapor/") => {
                r#"[{"name":"v4.50.0"},{"name":"v4.49.0"}]"#
            }
            _ => return Err(DxError::failure("HTTP 404")),
        }
        .to_owned())
    }

    fn run(pins: &[Pin], prereleases: bool) -> Findings {
        outdated("swift", pins, &[], prereleases, DEFAULT_BASE, &tags)
    }

    #[test]
    fn a_newer_stable_tag_is_listed_and_a_prerelease_tag_is_skipped() {
        let found = run(
            &[pin(
                "https://github.com/apple/swift-argument-parser.git",
                "1.8.2",
            )],
            false,
        );
        let listed: Vec<_> = found
            .candidates
            .iter()
            .map(|ch| (ch.package.as_str(), ch.current.as_str(), ch.latest.as_str()))
            .collect();
        assert_eq!(
            listed,
            [("github.com/apple/swift-argument-parser", "1.8.2", "1.8.3")]
        );
        assert_eq!(
            found.candidates[0].repo.as_deref(),
            Some("apple/swift-argument-parser")
        );
    }

    #[test]
    fn prerelease_tags_need_the_flag() {
        let pins = [pin(
            "https://github.com/apple/swift-argument-parser",
            "1.8.3",
        )];
        assert_eq!(run(&pins, false).candidates, Vec::<Candidate>::new());
        let found = run(&pins, true);
        assert!(found.candidates[0].prerelease);
        assert_eq!(found.candidates[0].latest, "1.9.0-beta.1");
    }

    #[test]
    fn a_current_pin_is_not_listed_and_v_tags_keep_their_prefix() {
        assert_eq!(
            run(&[pin("https://github.com/vapor/vapor", "4.50.0")], false).candidates,
            Vec::<Candidate>::new()
        );
        let found = run(&[pin("https://github.com/vapor/vapor", "4.49.0")], false);
        assert_eq!(
            found.candidates[0].tags,
            Some(("v4.49.0".to_owned(), "v4.50.0".to_owned()))
        );
    }

    fn answering(answer: fn(&str) -> String) -> Findings {
        outdated(
            "swift",
            &[pin("https://github.com/o/p", "1.0.0")],
            &[],
            false,
            DEFAULT_BASE,
            &|url: &str| Ok(answer(url)),
        )
    }

    fn snapshots() -> String {
        let tags = vec![r#"{"name":"swift-6.0-SNAPSHOT"}"#; PER_PAGE];
        format!("[{}]", tags.join(","))
    }

    #[test]
    fn a_version_tag_on_a_later_page_is_found() {
        let found = answering(|url| {
            if url.ends_with("&page=2") {
                r#"[{"name":"1.1.0"}]"#.to_owned()
            } else {
                snapshots()
            }
        });
        assert_eq!(found.candidates[0].latest, "1.1.0");
    }

    #[test]
    fn a_pin_with_no_version_tag_is_unknown() {
        let answers: [fn(&str) -> String; 2] = [|_| "[]".to_owned(), |_| snapshots()];
        for answer in answers {
            let found = answering(answer);
            assert_eq!(found.candidates, Vec::<Candidate>::new());
            assert_eq!(found.errors, Vec::<LookupError>::new());
            assert_eq!(found.unknown[0].package, "github.com/o/p");
        }
    }

    #[test]
    fn an_answer_that_is_not_a_tag_list_is_an_error() {
        let found = answering(|_| r#"{"message":"rate limited"}"#.to_owned());
        assert_eq!(found.candidates, Vec::<Candidate>::new());
        assert_eq!(found.errors[0].package, "github.com/o/p");
    }

    #[test]
    fn other_hosts_are_skipped_and_failed_lookups_are_errors() {
        let found = run(
            &[
                pin("https://gitlab.com/o/p.git", "1.0.0"),
                pin("https://github.com/o/gone", "1.0.0"),
            ],
            false,
        );
        assert_eq!(found.candidates, Vec::<Candidate>::new());
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "github.com/o/gone");
    }
}
