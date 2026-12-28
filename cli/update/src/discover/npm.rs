use super::{Fetch, Findings, Latest, ParseFault, Scope, list_outdated};
use dx_error::DxError;
use nodejs_semver::{Range, Version};
use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://registry.npmjs.org";

const DEP_KEYS: [&str; 3] = ["dependencies", "devDependencies", "optionalDependencies"];

const SKIPPED_PREFIXES: [&str; 9] = [
    "workspace:",
    "file:",
    "link:",
    "portal:",
    "catalog:",
    "npm:",
    "git",
    "github:",
    "http",
];

type Release = Option<(Version, Option<String>)>;

#[inline]
pub fn manifest(text: &str) -> Result<Value, ParseFault> {
    serde_json::from_str(text).map_err(|error| ParseFault {
        line: Some(error.line()),
        message: error.to_string(),
    })
}

#[inline]
pub fn outdated(
    set: &str,
    manifests: &[Value],
    scope: Scope<'_>,
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let mut declared = Vec::new();
    for doc in manifests {
        for key in DEP_KEYS {
            let Some(table) = doc.get(key).and_then(Value::as_object) else {
                continue;
            };
            for (name, spec) in table {
                let Some(trimmed_spec) = spec.as_str().map(str::trim) else {
                    continue;
                };
                if skipped(trimmed_spec) {
                    continue;
                }
                declared.push((name.clone(), trimmed_spec.to_owned()));
            }
        }
    }
    list_outdated(
        set,
        declared,
        scope,
        |latest: &Version, current| {
            let range = Range::parse(current)
                .map_err(|_error| DxError::failure(format!("invalid range {current}")))?;
            let above = Range::parse(format!(">{latest}"))
                .map_err(|error| DxError::failure(error.to_string()))?;
            Ok(!range.satisfies(latest) && !range.allows_any(&above))
        },
        |name| {
            let body = fetch.get(&format!("{base}/{name}"))?;
            let release = latest(&body, prereleases)?;
            Ok(release.map(|(version, published)| Latest {
                prerelease: version.is_prerelease(),
                published,
                repo: repo(&body),
                version,
            }))
        },
    )
}

#[inline]
pub fn latest_stable(name: &str, base: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    let body = fetch.get(&format!("{base}/{name}"))?;
    match latest(&body, false)? {
        Some((version, _)) => Ok(version.to_string()),
        None => Err(DxError::failure("no stable version")),
    }
}

fn skipped(spec: &str) -> bool {
    SKIPPED_PREFIXES
        .iter()
        .any(|prefix| spec.starts_with(prefix))
        || (spec.contains('/') && !spec.starts_with('@'))
        || (dist_tag(spec) && Range::parse(spec).is_err())
}

fn dist_tag(spec: &str) -> bool {
    spec.starts_with(|ch: char| ch.is_ascii_alphabetic())
        && spec
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

fn repo(body: &str) -> Option<String> {
    let doc: Value = serde_json::from_str(body).ok()?;
    let field = doc.get("repository");
    let text = field.and_then(Value::as_str).or_else(|| {
        field
            .and_then(|file| file.get("url"))
            .and_then(Value::as_str)
    })?;
    super::github_repo(text)
}

fn latest(body: &str, prereleases: bool) -> Result<Release, DxError> {
    let doc: Value =
        serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))?;
    if prereleases {
        let newest = doc
            .get("versions")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(key, _)| Some((Version::parse(key).ok()?, key)))
            .max_by(|first, second| first.0.cmp(&second.0));
        if let Some((version, key)) = newest {
            let published = doc
                .get("time")
                .and_then(|time| time.get(key.as_str()))
                .and_then(Value::as_str)
                .map(str::to_owned);
            return Ok(Some((version, published)));
        }
    }
    let tag = doc
        .get("dist-tags")
        .and_then(|tags| tags.get("latest"))
        .and_then(Value::as_str)
        .ok_or_else(|| DxError::failure("no latest tag"))?;
    let version = Version::parse(tag).map_err(|error| DxError::failure(error.to_string()))?;
    if version.is_prerelease() {
        return Ok(None);
    }
    let published = doc
        .get("time")
        .and_then(|time| time.get(tag))
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok(Some((version, published)))
}

#[cfg(test)]
mod tests {
    use super::super::{Candidate, LookupError};
    use super::*;

    const MANIFEST: &str = r#"{
  "dependencies": {
    "fresh": "^1.2.0",
    "old": "^1.0.0",
    "@scope/pkg": "~2.0.0",
    "local": "workspace:*",
    "file": "file:../x",
    "repo": "user/repo",
    "tarball": "https://example.com/a.tgz",
    "alias": "npm:other@1",
    "broken": "^1.0.0",
    "bad": "not a range!!"
  },
  "devDependencies": { "tool": ">=3" },
  "optionalDependencies": { "pre": "^1.0.0" }
}"#;

    fn doc(latest: &str, time: &str) -> String {
        format!(
            r#"{{"dist-tags":{{"latest":"{latest}"}},"versions":{{"{latest}":{{}}}},"time":{{"{latest}":"{time}"}}}}"#
        )
    }

    fn registry(name: &str) -> Result<String, DxError> {
        match name {
            "fresh" => Ok(doc("1.9.0", "2026-01-01T00:00:00.000Z")),
            "old" => Ok(doc("2.0.0", "2026-01-02T00:00:00.000Z")),
            "@scope/pkg" => Ok(doc("2.1.0", "2026-01-03T00:00:00.000Z")),
            "tool" => Ok(doc("3.1.0", "2026-01-04T00:00:00.000Z")),
            "bad" => Ok(doc("1.0.0", "2026-01-05T00:00:00.000Z")),
            "pre" => Ok(doc("2.0.0-beta.1", "2026-01-06T00:00:00.000Z")),
            _ => Err(DxError::failure("HTTP 404")),
        }
    }

    fn run(only: &[String]) -> Findings {
        run_with(only, false)
    }

    fn run_with(only: &[String], prereleases: bool) -> Findings {
        outdated(
            "npm",
            &[manifest(MANIFEST).expect("manifest")],
            Scope::public(only),
            prereleases,
            DEFAULT_BASE,
            &|url: &str| {
                registry(
                    url.strip_prefix("https://registry.npmjs.org/")
                        .unwrap_or(url),
                )
            },
        )
    }

    fn names(found: &Findings) -> Vec<&str> {
        found
            .candidates
            .iter()
            .map(|cand| cand.package.as_str())
            .collect()
    }

    #[test]
    fn the_repository_field_may_be_a_string_or_an_object() {
        let object = r#"{"repository":{"type":"git","url":"git+https://github.com/o/r.git"}}"#;
        assert_eq!(repo(object).as_deref(), Some("o/r"));
        assert_eq!(
            repo(r#"{"repository":"github:o/r"}"#).as_deref(),
            Some("o/r")
        );
        assert_eq!(repo("{}"), None);
    }

    #[test]
    fn a_range_that_still_matches_is_current() {
        let found = run(&[]);
        assert!(!names(&found).contains(&"fresh"));
        assert!(!names(&found).contains(&"tool"));
    }

    #[test]
    fn a_latest_outside_the_range_is_listed_with_its_publish_time() {
        let found = run(&[]);
        assert!(found.candidates.contains(&Candidate {
            current: "^1.0.0".into(),
            latest: "2.0.0".into(),
            package: "old".into(),
            prerelease: false,
            published: Some("2026-01-02T00:00:00.000Z".into()),
            repo: None,
            set: "npm".into(),
            tags: None,
        }));
    }

    #[test]
    fn scoped_names_are_looked_up_as_is() {
        assert!(names(&run(&[])).contains(&"@scope/pkg"));
    }

    #[test]
    fn local_git_url_and_alias_specs_are_skipped() {
        let found = run(&[]);
        let all: Vec<_> = names(&found)
            .into_iter()
            .chain(found.errors.iter().map(|error| error.package.as_str()))
            .collect();
        for skipped in ["local", "file", "repo", "tarball", "alias"] {
            assert!(!all.contains(&skipped), "{skipped}");
        }
    }

    #[test]
    fn a_range_ahead_of_the_latest_tag_is_not_a_downgrade() {
        for range in ["^3.0.0-rc.1", "^3", "3.0.0", ">=2.1", "^1 || ^3"] {
            let found = outdated(
                "npm",
                &[
                    manifest(&format!(r#"{{"dependencies":{{"old":"{range}"}}}}"#))
                        .expect("manifest"),
                ],
                Scope::public(&[]),
                false,
                DEFAULT_BASE,
                &|_: &str| registry("old"),
            );
            assert_eq!(found.candidates, Vec::<Candidate>::new(), "{range}");
            assert_eq!(found.errors, Vec::<LookupError>::new(), "{range}");
        }
    }

    #[test]
    fn dist_tags_are_skipped() {
        let found = outdated(
            "npm",
            &[manifest(
                r#"{"dependencies":{"typescript":"latest","react":"next","lib":"beta-2"}}"#,
            )
            .expect("manifest")],
            Scope::public(&[]),
            false,
            DEFAULT_BASE,
            &|url: &str| Err(DxError::failure(format!("unexpected lookup {url}"))),
        );
        assert_eq!(found, Findings::default());
    }

    #[test]
    fn prereleases_on_lists_the_newest_prerelease() {
        let found = run_with(&["pre".to_owned()], true);
        assert_eq!(found.candidates[0].latest, "2.0.0-beta.1");
        assert!(found.candidates[0].prerelease);
        assert_eq!(
            found.candidates[0].published.as_deref(),
            Some("2026-01-06T00:00:00.000Z")
        );
    }

    #[test]
    fn prerelease_latest_lists_nothing() {
        assert!(!names(&run(&[])).contains(&"pre"));
    }

    #[test]
    fn failed_lookups_and_bad_ranges_are_errors() {
        let found = run(&[]);
        let errors: Vec<_> = found
            .errors
            .iter()
            .map(|error| (error.package.as_str(), error.reason.as_str()))
            .collect();
        assert!(errors.contains(&("broken", "HTTP 404")));
        assert!(errors.contains(&("bad", "invalid range not a range!!")));
    }

    #[test]
    fn the_package_filter_limits_lookups() {
        let found = run(&["old".to_owned()]);
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }
}
