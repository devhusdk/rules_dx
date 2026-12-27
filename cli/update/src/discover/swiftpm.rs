use super::{Candidate, Fetch, Findings, LookupError, github_repo, wanted};
use dx_error::DxError;
use dx_lockfiles::package_resolved::Pin;
use semver::Version;
use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://api.github.com";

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
        let body = match fetch.get(&format!("{base}/repos/{repo}/tags?per_page=100")) {
            Ok(body) => body,
            Err(reason) => {
                found.errors.push(error(reason.to_string()));
                continue;
            }
        };
        let Some((latest, tag)) = newest(&body, prereleases) else {
            continue;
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
    let body = fetch.get(&format!("{base}/repos/{repo}/tags?per_page=100"))?;
    newest(&body, false)
        .map(|(version, _)| version.to_string())
        .ok_or_else(|| DxError::failure("no stable version"))
}

fn newest(body: &str, prereleases: bool) -> Option<(Version, String)> {
    let tags: Value = serde_json::from_str(body).ok()?;
    tags.as_array()?
        .iter()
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
