use dx_error::DxError;

use super::{
    Fetch, Findings, Latest, compare_declared, github_repo, release_cmp, semver_cmp, unquote,
};
use core::cmp::Ordering;
use alloc::collections::BTreeMap;

/// Default registry base URL.
pub const DEFAULT_BASE: &str = "https://rubygems.org";

/// Finds declared versions that have a newer release.
#[inline]
pub fn outdated(
    set: &str,
    gemfiles: &[String],
    only: &[String],
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let declared = gemfiles
        .iter()
        .flat_map(|text| text.lines())
        .filter_map(declaration);
    let mut found = compare_declared(set, declared, only, release_cmp, |name| {
        let url = format!("{base}/api/v1/versions/{name}.json");
        let (latest, published, prerelease) = fetch
            .get(&url)
            .and_then(|body| newest(&body, prereleases))?;
        Ok(Some(Latest {
            version: latest,
            published,
            prerelease,
            repo: None,
        }))
    });
    let mut repos: BTreeMap<String, Option<String>> = BTreeMap::new();
    for candidate in &mut found.candidates {
        candidate.repo = repos
            .entry(candidate.package.clone())
            .or_insert_with(|| repository(base, &candidate.package, fetch))
            .clone();
    }
    found
}

/// Latest stable version of a package.
///
/// # Errors
///
/// Returns an error when the request or its response is invalid.
#[inline]
pub fn latest_stable(name: &str, base: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    let body = fetch.get(&format!("{base}/api/v1/versions/{name}.json"))?;
    newest(&body, false).map(|(version, _, _)| version)
}

fn repository(base: &str, name: &str, fetch: &dyn Fetch) -> Option<String> {
    let body = fetch.get(&format!("{base}/api/v1/gems/{name}.json")).ok()?;
    let json: serde_json::Value = serde_json::from_str(&body).ok()?;
    ["source_code_uri", "homepage_uri"]
        .iter()
        .find_map(|key| json.get(key).and_then(|value| value.as_str()).and_then(github_repo))
}

fn declaration(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix("gem ")?;
    let mut args = rest.split(',').map(str::trim);
    let name = unquote(args.next()?)?;
    let mut best: Option<&str> = None;
    for arg in args {
        let Some(requirement) = unquote(arg) else {
            break;
        };
        let literal = requirement.trim_start_matches(['>', '<', '=', '~', ' ']);
        if literal.starts_with(|character: char| character.is_ascii_digit())
            && best.is_none_or(|best_item| semver_cmp(literal, best_item) == Ordering::Greater)
        {
            best = Some(literal);
        }
    }
    best.map(|current| (name.to_owned(), current.to_owned()))
}

pub(in crate) fn newest(
    body: &str,
    prereleases: bool,
) -> Result<(String, Option<String>, bool), DxError> {
    let json: serde_json::Value =
        serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))?;
    json.as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let number = entry["number"].as_str()?;
            let prerelease = entry["prerelease"].as_bool().unwrap_or(false);
            if prerelease && !prereleases {
                return None;
            }
            Some((
                number.to_owned(),
                entry["created_at"].as_str().map(str::to_owned),
                prerelease,
            ))
        })
        .max_by(|left, right| release_cmp(&left.0, &right.0))
        .ok_or_else(|| DxError::failure("no stable version"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Candidate;

    const GEMFILE: &str = "source 'https://rubygems.org'\ngem 'rake'\ngem \"rails\", \"~> 7.0\", \">= 7.0.4\"\ngem 'fresh', '2.0', require: false\ngem 'gone', '1.0'\n  gem 'nokogiri', '>= 1.0'\n";

    fn api(url: &str) -> Result<String, DxError> {
        let path = url.strip_prefix("https://rubygems.org/").unwrap_or(url);
        Ok(match path {
            "api/v1/versions/rails.json" => {
                r#"[{"number":"8.0.0.rc1","prerelease":true,"created_at":"2026-03-01T00:00:00Z"},{"number":"7.2.1","prerelease":false,"created_at":"2026-02-01T00:00:00Z"},{"number":"7.0.4","prerelease":false,"created_at":"2025-01-01T00:00:00Z"}]"#
            }
            "api/v1/gems/rails.json" => {
                r#"{"source_code_uri":"https://example.org/rails","homepage_uri":"https://github.com/rails/rails"}"#
            }
            "api/v1/versions/fresh.json" => r#"[{"number":"2.0","prerelease":false}]"#,
            "api/v1/versions/nokogiri.json" => r#"[{"number":"1.16.0","prerelease":false}]"#,
            _ => return Err(DxError::failure("HTTP 404")),
        }
        .to_owned())
    }

    fn run(only: &[String]) -> Findings {
        outdated(
            "ruby",
            &[GEMFILE.to_owned()],
            only,
            false,
            DEFAULT_BASE,
            &api,
        )
    }

    #[test]
    fn prereleases_on_lists_the_newest_prerelease() {
        let only = ["rails".to_owned()];
        let found = outdated(
            "ruby",
            &[GEMFILE.to_owned()],
            &only,
            true,
            DEFAULT_BASE,
            &api,
        );
        assert_eq!(found.candidates[0].latest, "8.0.0.rc1");
        assert!(found.candidates[0].prerelease);
    }

    #[test]
    fn the_newest_release_is_listed_with_its_created_time() {
        let found = run(&["rails".to_owned()]);
        assert_eq!(
            found.candidates,
            [Candidate {
                set: "ruby".into(),
                package: "rails".into(),
                current: "7.0.4".into(),
                latest: "7.2.1".into(),
                published: Some("2026-02-01T00:00:00Z".into()),
                prerelease: false,
                repo: Some("rails/rails".into()),
                tags: None,
            }]
        );
    }

    #[test]
    fn a_failed_metadata_fetch_leaves_the_repository_empty() {
        let found = run(&["nokogiri".to_owned()]);
        assert_eq!(found.candidates[0].repo, None);
    }

    #[test]
    fn unversioned_and_current_gems_are_not_looked_up() {
        let found = run(&[]);
        let names: Vec<_> = found
            .candidates
            .iter()
            .map(|candidate| candidate.package.as_str())
            .collect();
        assert_eq!(names, ["nokogiri", "rails"]);
        assert!(!found.errors.iter().any(|error| error.package == "rake"));
    }

    #[test]
    fn the_highest_literal_pads_short_versions_and_ranks_prereleases_below_releases() {
        let current = |line: &str| declaration(line).map(|(_, version)| version);
        assert_eq!(
            current(r#"gem "foo", ">= 1.2", "< 1.2.0""#).as_deref(),
            Some("1.2")
        );
        assert_eq!(
            current(r#"gem "foo", ">= 1.2.3-rc1", "< 1.2.3""#).as_deref(),
            Some("1.2.3")
        );
        assert_eq!(
            current(r#"gem "foo", "< 1.2.3", ">= 1.2.3-rc1""#).as_deref(),
            Some("1.2.3")
        );
    }

    #[test]
    fn failed_lookups_are_errors() {
        let found = run(&[]);
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "gone");
    }

    #[test]
    fn the_package_filter_limits_lookups() {
        let found = run(&["fresh".to_owned()]);
        assert!(found.candidates.is_empty() && found.errors.is_empty());
    }
}
