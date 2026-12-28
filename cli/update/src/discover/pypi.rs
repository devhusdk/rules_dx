use super::{Fetch, Findings, Latest, ParseFault, Scope, list_outdated, toml_document};
use core::str::FromStr as _;
use dx_ecosystems::pep503_name;
use dx_error::DxError;
use pep440_rs::{Operator, Version, VersionSpecifiers};
use serde_json::Value;
use toml_edit::{DocumentMut, Item};

pub const DEFAULT_BASE: &str = "https://pypi.org/pypi";

#[inline]
pub fn manifest(text: &str) -> Result<DocumentMut, ParseFault> {
    toml_document(text)
}

#[inline]
pub fn outdated(
    set: &str,
    manifests: &[DocumentMut],
    scope: Scope<'_>,
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let mut declared = Vec::new();
    for doc in manifests {
        let mut entries = Vec::new();
        let project = doc.get("project").and_then(Item::as_table_like);
        collect(
            project.and_then(|path| path.get("dependencies")),
            &mut entries,
        );
        for table in [
            project.and_then(|path| path.get("optional-dependencies")),
            doc.get("dependency-groups"),
        ] {
            if let Some(dep_table) = table.and_then(Item::as_table_like) {
                for (_, list) in dep_table.iter() {
                    collect(Some(list), &mut entries);
                }
            }
        }
        declared.extend(entries.iter().filter_map(|entry| split(entry)));
    }
    list_outdated(
        set,
        declared,
        scope,
        |latest: &Version, current| {
            let specifiers = VersionSpecifiers::from_str(current)
                .map_err(|_error| DxError::failure(format!("invalid specifier {current}")))?;
            Ok(!specifiers.contains(latest) && !behind(latest, &specifiers))
        },
        |name| {
            let body = fetch.get(&format!("{base}/{name}/json"))?;
            let (version, published) = newest(&body, prereleases)?;
            Ok(Some(Latest {
                prerelease: version.any_prerelease(),
                published,
                repo: repo(&body),
                version,
            }))
        },
    )
}

fn behind(latest: &Version, specifiers: &VersionSpecifiers) -> bool {
    specifiers
        .iter()
        .any(|specifier| match *specifier.operator() {
            Operator::GreaterThan => latest <= specifier.version(),
            Operator::Equal
            | Operator::EqualStar
            | Operator::ExactEqual
            | Operator::TildeEqual
            | Operator::GreaterThanEqual => latest < specifier.version(),
            Operator::NotEqual
            | Operator::NotEqualStar
            | Operator::LessThan
            | Operator::LessThanEqual => false,
        })
}

#[inline]
pub fn latest_stable(name: &str, base: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    let body = fetch.get(&format!("{base}/{name}/json"))?;
    newest(&body, false).map(|(version, _)| version.to_string())
}

fn collect(item: Option<&Item>, into: &mut Vec<String>) {
    if let Some(list) = item.and_then(Item::as_array) {
        into.extend(
            list.iter()
                .filter_map(|value| value.as_str().map(str::to_owned)),
        );
    }
}

fn split(requirement: &str) -> Option<(String, String)> {
    let trimmed_requirement = requirement.split(';').next()?.trim();
    let name_end = trimmed_requirement
        .find(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.')))
        .unwrap_or(trimmed_requirement.len());
    let (name, mut rest) = trimmed_requirement.split_at(name_end);
    rest = rest.trim_start();
    if rest.starts_with('[') {
        rest = rest.get(rest.find(']')?.saturating_add(1)..)?.trim_start();
    }
    if rest.starts_with('@') {
        return None;
    }
    let spec = rest.trim_start_matches('(').trim_end_matches(')').trim();
    if name.is_empty() || spec.is_empty() {
        return None;
    }
    Some((pep503_name(name), spec.to_owned()))
}

fn repo(body: &str) -> Option<String> {
    let doc: Value = serde_json::from_str(body).ok()?;
    let urls = doc.get("info")?.get("project_urls")?.as_object()?;
    let mut keys: Vec<_> = urls.keys().collect();
    keys.sort_by_key(|key| {
        let lower_key = key.to_lowercase();
        ["source", "repository", "changelog"]
            .iter()
            .position(|word| lower_key.contains(word))
            .unwrap_or(usize::MAX)
    });
    keys.into_iter()
        .filter_map(|key| urls.get(key).and_then(Value::as_str))
        .find_map(super::github_repo)
}

#[inline]
pub fn yanked_releases(body: &str) -> Result<Vec<String>, DxError> {
    let doc: Value =
        serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))?;
    let releases = doc
        .get("releases")
        .and_then(Value::as_object)
        .ok_or_else(|| DxError::failure("no releases"))?;
    Ok(releases
        .iter()
        .filter(|entry| {
            let files = entry.1.as_array().map(Vec::as_slice).unwrap_or_default();
            !files.is_empty() && files.iter().all(is_yanked)
        })
        .map(|entry| entry.0.clone())
        .collect())
}

fn is_yanked(file: &Value) -> bool {
    file.get("yanked").and_then(Value::as_bool).unwrap_or(false)
}

pub(crate) fn newest(body: &str, prereleases: bool) -> Result<(Version, Option<String>), DxError> {
    let doc: Value =
        serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))?;
    let releases = doc
        .get("releases")
        .and_then(Value::as_object)
        .ok_or_else(|| DxError::failure("no releases"))?;
    let yanked = yanked_releases(body)?;
    let mut best: Option<(Version, Option<String>)> = None;
    for (key, files) in releases {
        if yanked.contains(key) {
            continue;
        }
        let Ok(version) = Version::from_str(key) else {
            continue;
        };
        if !prereleases && version.any_prerelease() {
            continue;
        }
        let live: Vec<_> = files
            .as_array()
            .into_iter()
            .flatten()
            .filter(|file| !is_yanked(file))
            .collect();
        if live.is_empty() {
            continue;
        }
        if best.as_ref().is_none_or(|known| version > known.0) {
            let published = live
                .iter()
                .filter_map(|file| file.get("upload_time_iso_8601").and_then(Value::as_str))
                .min()
                .map(str::to_owned);
            best = Some((version, published));
        }
    }
    best.ok_or_else(|| DxError::failure("no stable version"))
}

#[cfg(test)]
mod tests {
    use super::super::{Candidate, LookupError};
    use super::*;

    const MANIFEST: &str = r#"
[project]
dependencies = [
  "fresh>=1.0",
  "Old_Pkg[extra] (>=1,<2) ; python_version >= '3.9'",
  "direct @ https://example.com/d.whl",
  "bare",
  "yanked>=1,<2",
  "pre>=1,<2",
  "broken>=1",
]
[project.optional-dependencies]
dev = ["tool==1.0"]
[dependency-groups]
test = ["grouped<3", { include-group = "dev" }]
"#;

    #[test]
    fn a_release_is_yanked_when_every_file_is() {
        let body = r#"{"releases":{"1.0":[{"yanked":true},{"yanked":true}],"1.1":[{"yanked":true},{"yanked":false}],"1.2":[],"1.3":[{"yanked":false}]}}"#;
        assert_eq!(yanked_releases(body).unwrap(), vec!["1.0"]);
        drop(yanked_releases("not json").expect_err("expected an error"));
        drop(yanked_releases("{}").expect_err("expected an error"));
    }

    fn files(version: &str, time: &str, yanked: bool) -> String {
        format!(r#""{version}":[{{"yanked":{yanked},"upload_time_iso_8601":"{time}"}}]"#)
    }

    fn registry(name: &str) -> Result<String, DxError> {
        let releases = match name {
            "fresh" => files("1.5", "2026-01-01T00:00:00Z", false),
            "old-pkg" => format!(
                "{},{}",
                files("1.0", "2025-01-01T00:00:00Z", false),
                files("2.0", "2026-01-02T00:00:00Z", false)
            ),
            "tool" => files("1.0", "2026-01-03T00:00:00Z", false),
            "grouped" => files("3.1", "2026-01-04T00:00:00Z", false),
            "yanked" => format!(
                "{},{}",
                files("1.0", "2025-01-01T00:00:00Z", false),
                files("2.0", "2026-01-05T00:00:00Z", true)
            ),
            "pre" => format!(
                "{},{}",
                files("1.0", "2025-01-01T00:00:00Z", false),
                files("2.0rc1", "2026-01-06T00:00:00Z", false)
            ),
            _ => return Err(DxError::failure("HTTP 404")),
        };
        Ok(format!(r#"{{"releases":{{{releases}}}}}"#))
    }

    fn run_with(only: &[String], prereleases: bool) -> Findings {
        outdated(
            "pypi",
            &[manifest(MANIFEST).expect("manifest")],
            Scope::public(only),
            prereleases,
            DEFAULT_BASE,
            &|url: &str| {
                let name = url
                    .strip_prefix("https://pypi.org/pypi/")
                    .and_then(|rest| rest.strip_suffix("/json"))
                    .unwrap_or(url);
                registry(name)
            },
        )
    }

    fn run(only: &[String]) -> Findings {
        run_with(only, false)
    }

    #[test]
    fn prereleases_on_lists_the_newest_prerelease() {
        let found = run_with(&["pre".to_owned()], true);
        assert_eq!(found.candidates[0].latest, "2.0rc1");
        assert!(found.candidates[0].prerelease);
        assert_eq!(run(&["pre".to_owned()]).candidates, Vec::<Candidate>::new());
    }

    #[test]
    fn project_urls_prefer_source_over_the_homepage() {
        let body = r#"{"info":{"project_urls":{"Homepage":"https://github.com/o/home","Source":"https://github.com/o/src"}}}"#;
        assert_eq!(repo(body).as_deref(), Some("o/src"));
        assert_eq!(repo(r#"{"info":{"project_urls":null}}"#), None);
    }

    fn names(found: &Findings) -> Vec<&str> {
        found
            .candidates
            .iter()
            .map(|cand| cand.package.as_str())
            .collect()
    }

    #[test]
    fn a_specifier_that_still_matches_is_current() {
        let found = run(&[]);
        for current in ["fresh", "tool", "yanked", "pre"] {
            assert!(!names(&found).contains(&current), "{current}");
        }
    }

    #[test]
    fn a_specifier_ahead_of_the_newest_release_is_not_a_downgrade() {
        for specifier in ["==2.0.0rc1", ">=2", ">1.5", "~=2.1", "==2.*"] {
            let found = outdated(
                "pypi",
                &[manifest(&format!(
                    "[project]\ndependencies = [\"fresh{specifier}\"]\n"
                ))
                .expect("manifest")],
                Scope::public(&[]),
                false,
                DEFAULT_BASE,
                &|_: &str| registry("fresh"),
            );
            assert_eq!(found.candidates, Vec::<Candidate>::new(), "{specifier}");
            assert_eq!(found.errors, Vec::<LookupError>::new(), "{specifier}");
        }
    }

    #[test]
    fn a_latest_outside_the_specifier_is_listed_with_its_upload_time() {
        let found = run(&[]);
        assert!(found.candidates.contains(&Candidate {
            current: ">=1,<2".into(),
            latest: "2.0".into(),
            package: "old-pkg".into(),
            prerelease: false,
            published: Some("2026-01-02T00:00:00Z".into()),
            repo: None,
            set: "pypi".into(),
            tags: None,
        }));
        assert!(names(&found).contains(&"grouped"));
    }

    #[test]
    fn direct_references_bare_names_and_include_groups_are_skipped() {
        let found = run(&[]);
        let all: Vec<_> = names(&found)
            .into_iter()
            .chain(found.errors.iter().map(|error| error.package.as_str()))
            .collect();
        for skipped in ["direct", "bare", "dev"] {
            assert!(!all.contains(&skipped), "{skipped}");
        }
    }

    #[test]
    fn failed_lookups_are_errors() {
        let found = run(&[]);
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "broken");
    }

    #[test]
    fn the_package_filter_limits_lookups() {
        let found = run(&["old-pkg".to_owned()]);
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }

    #[test]
    fn requirements_split_into_name_and_specifier() {
        assert_eq!(
            split("Foo.Bar[x,y] (>=1.0) ; marker"),
            Some(("foo-bar".into(), ">=1.0".into()))
        );
        assert_eq!(split("foo>=1"), Some(("foo".into(), ">=1".into())));
        assert_eq!(split("foo @ url"), None);
    }
}
