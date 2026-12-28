use dx_error::DxError;

use super::{Candidate, Fetch, Findings, LookupError, Overridden, Scope, wanted};
use alloc::collections::BTreeMap;
use dx_manifest::{Format as _, VersionCatalog};
use mvn_version::ComparableVersion;

pub const DEFAULT_BASE: &str = "https://repo1.maven.org/maven2";

const NOT_ON_CENTRAL: &str = "not on Maven Central";

const PLATFORMS: [&str; 4] = ["android", "java", "jdk", "jre"];

const PRERELEASE: [&str; 6] = ["snapshot", "alpha", "beta", "rc", "cr", "preview"];

#[inline]
pub fn catalog_coordinates(text: &str) -> Result<Vec<String>, DxError> {
    let catalog = VersionCatalog
        .read(text)
        .map_err(|error| DxError::failure(error.to_string()))?;
    Ok(catalog
        .dependencies
        .into_iter()
        .filter(|library| !library.requirement.is_empty())
        .map(|library| format!("{}:{}", library.name, library.requirement))
        .collect())
}

#[inline]
pub fn outdated_coordinates(
    set: &str,
    coordinates: &[String],
    resolved: &BTreeMap<String, String>,
    scope: Scope<'_>,
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let mut found = Findings::default();
    for coordinate in coordinates {
        let parts: Vec<&str> = coordinate.split(':').collect();
        if !(3..=5).contains(&parts.len()) {
            continue;
        }
        let (Some(group), Some(artifact_id), Some(&requested)) =
            (parts.first(), parts.get(1), parts.last())
        else {
            continue;
        };
        let package = format!("{group}:{artifact_id}");
        if !wanted(scope.only, &package) {
            continue;
        }
        let current = resolved.get(&package).map_or(requested, String::as_str);
        if current != requested {
            found.overridden.push(Overridden {
                package: package.clone(),
                requested: requested.to_owned(),
                resolved: current.to_owned(),
                set: set.to_owned(),
            });
        }
        if !scope.may_look_up(set, &package, &mut found) {
            continue;
        }
        let url = metadata_url(base, group, artifact_id);
        match fetch
            .get(&url)
            .and_then(|body| newest(&body, Some(current), prereleases))
        {
            Ok(latest) => {
                if ComparableVersion::new(&latest) > ComparableVersion::new(current) {
                    let prerelease = !is_release(&latest);
                    found.candidates.push(Candidate {
                        current: current.to_owned(),
                        latest,
                        package,
                        prerelease,
                        published: None,
                        repo: None,
                        set: set.to_owned(),
                        tags: None,
                    });
                }
            }
            Err(reason) if reason.message() == "HTTP 404" => found.unknown.push(LookupError {
                location: None,
                package,
                reason: NOT_ON_CENTRAL.to_owned(),
                set: set.to_owned(),
            }),
            Err(reason) => found.errors.push(LookupError {
                location: None,
                package,
                reason: reason.to_string(),
                set: set.to_owned(),
            }),
        }
    }
    found
}

#[inline]
pub fn latest_stable(name: &str, base: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    let (group, artifact) = name
        .split_once(':')
        .ok_or_else(|| DxError::failure("expected <group>:<artifact>"))?;
    let body = fetch.get(&metadata_url(base, group, artifact))?;
    newest(&body, None, false)
}

fn metadata_url(base: &str, group: &str, artifact: &str) -> String {
    format!(
        "{base}/{}/{artifact}/maven-metadata.xml",
        group.replace('.', "/")
    )
}

fn is_release(version: &str) -> bool {
    !version.to_ascii_lowercase().split(['-', '.']).any(|token| {
        PRERELEASE.iter().any(|word| token.starts_with(word))
            || token == "milestone"
            || token.starts_with("milestone")
            || (token.starts_with('m')
                && token
                    .strip_prefix('m')
                    .is_some_and(|tail| tail.starts_with(|ch: char| ch.is_ascii_digit())))
    })
}

fn is_platform(token: &str) -> bool {
    let token = token.to_ascii_lowercase();
    PLATFORMS.iter().any(|word| {
        token
            .strip_prefix(word)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with(|ch: char| ch.is_ascii_digit()))
    })
}

fn split_platform(version: &str) -> (String, String) {
    let (platform, base): (Vec<&str>, Vec<&str>) = version
        .split_inclusive(['-', '.'])
        .partition(|token| is_platform(token.trim_end_matches(['-', '.'])));
    let joined = |tokens: Vec<&str>| tokens.concat().trim_end_matches(['-', '.']).to_owned();
    (joined(base), joined(platform).to_ascii_lowercase())
}

fn is_date(version: &str) -> bool {
    let first = version.split(['-', '.']).next().unwrap_or(version);
    first.len() == 8
        && first.chars().all(|ch| ch.is_ascii_digit())
        && (first.starts_with("19") || first.starts_with("20"))
}

fn newest(body: &str, current: Option<&str>, prereleases: bool) -> Result<String, DxError> {
    let inside = body
        .split_once("<versions>")
        .and_then(|(_, rest)| rest.split_once("</versions>"))
        .map(|(inside, _)| inside)
        .ok_or_else(|| DxError::failure("no versions in maven-metadata.xml"))?;
    let mut versions: Vec<&str> = inside
        .split("<version>")
        .skip(1)
        .filter_map(|chunk| {
            chunk
                .split_once("</version>")
                .map(|(value, _)| value.trim())
        })
        .filter(|version| !version.is_empty() && (prereleases || is_release(version)))
        .collect();
    if !current.is_some_and(is_date) && !versions.iter().copied().all(is_date) {
        versions.retain(|version| !is_date(version));
    }
    let pinned = current
        .map(|version| split_platform(version).1)
        .filter(|platform| !platform.is_empty());
    versions
        .into_iter()
        .map(|version| (version, split_platform(version)))
        .filter(|(_, (_, platform))| pinned.as_ref().is_none_or(|wanted| wanted == platform))
        .max_by_key(|(version, (base, platform))| {
            (
                ComparableVersion::new(base),
                platform.is_empty(),
                ComparableVersion::new(version),
            )
        })
        .map(|(version, _)| version.to_owned())
        .ok_or_else(|| DxError::failure("no release version"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use core::fmt::Write as _;

    fn coordinates() -> Vec<String> {
        [
            "junit:junit:4.12",
            "org.apache.commons:commons-lang3:3.12.0",
            "com.x:fresh:1.0",
            "com.x:gone:1.0",
            "com.x:down:1.0",
            "bad:coordinate",
            "g:a:jar:sources:1.0",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    fn metadata(versions: &[&str]) -> String {
        let list = versions.iter().fold(String::new(), |mut out, value| {
            write!(out, "<version>{value}</version>").unwrap_or_default();
            out
        });
        format!(
            "<metadata><versioning><latest>zzz</latest><versions>{list}</versions></versioning></metadata>"
        )
    }

    fn repo(url: &str) -> Result<String, DxError> {
        let path = url
            .strip_prefix("https://repo1.maven.org/maven2/")
            .unwrap_or(url);
        Ok(match path {
            "junit/junit/maven-metadata.xml" => metadata(&[
                "4.12",
                "4.13.2",
                "4.14-SNAPSHOT",
                "5.0.0-M1",
                "5.0.0-rc1",
                "5.0-alpha-2",
            ]),
            "org/apache/commons/commons-lang3/maven-metadata.xml" => {
                metadata(&["3.12.0", "3.13.0", "3.14.0-beta1"])
            }
            "com/x/fresh/maven-metadata.xml" => metadata(&["1.0", "1.0-RC1"]),
            "g/a/maven-metadata.xml" => metadata(&["1.0", "2.0"]),
            "com/x/down/maven-metadata.xml" => return Err(DxError::failure("HTTP 503")),
            _ => return Err(DxError::failure("HTTP 404")),
        })
    }

    fn run(only: &[String]) -> Findings {
        outdated_coordinates(
            "maven",
            &coordinates(),
            &BTreeMap::new(),
            Scope::public(only),
            false,
            DEFAULT_BASE,
            &repo,
        )
    }

    #[test]
    fn prereleases_on_lists_the_newest_prerelease() {
        let only = ["junit:junit".to_owned()];
        let found = outdated_coordinates(
            "maven",
            &coordinates(),
            &BTreeMap::new(),
            Scope::public(&only),
            true,
            DEFAULT_BASE,
            &repo,
        );
        assert_eq!(found.candidates[0].latest, "5.0.0-rc1");
        assert!(found.candidates[0].prerelease);
    }

    #[test]
    fn the_newest_release_is_listed() {
        let found = run(&[]);
        assert_eq!(
            found
                .candidates
                .iter()
                .find(|cand| cand.package == "junit:junit"),
            Some(&Candidate {
                current: "4.12".into(),
                latest: "4.13.2".into(),
                package: "junit:junit".into(),
                prerelease: false,
                published: None,
                repo: None,
                set: "maven".into(),
                tags: None,
            })
        );
        let lang = found
            .candidates
            .iter()
            .find(|cand| cand.package.contains("lang3"));
        assert_eq!(lang.map(|cand| cand.latest.as_str()), Some("3.13.0"));
    }

    #[test]
    fn prereleases_and_current_artifacts_are_not_listed() {
        let found = run(&[]);
        assert!(
            !found
                .candidates
                .iter()
                .any(|cand| cand.package == "com.x:fresh")
        );
    }

    #[test]
    fn short_coordinates_are_skipped_and_long_ones_use_the_last_part() {
        let found = run(&[]);
        assert!(
            !found
                .candidates
                .iter()
                .any(|cand| cand.package.contains("bad"))
        );
        let long = found.candidates.iter().find(|cand| cand.package == "g:a");
        assert_eq!(long.map(|cand| cand.current.as_str()), Some("1.0"));
        assert_eq!(long.map(|cand| cand.latest.as_str()), Some("2.0"));
    }

    #[test]
    fn an_artifact_that_central_lacks_is_unknown_and_a_failed_read_is_an_error() {
        let found = run(&[]);
        let names = |listed: &[LookupError]| -> Vec<String> {
            listed.iter().map(|entry| entry.package.clone()).collect()
        };
        assert_eq!(names(&found.unknown), ["com.x:gone"]);
        assert_eq!(names(&found.errors), ["com.x:down"]);
    }

    #[test]
    fn the_package_filter_limits_lookups() {
        let found = run(&["junit:junit".to_owned()]);
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }

    #[test]
    fn the_group_becomes_a_path() {
        let seen = RefCell::new(Vec::new());
        drop(outdated_coordinates(
            "maven",
            &coordinates(),
            &BTreeMap::new(),
            Scope::public(&["org.apache.commons:commons-lang3".to_owned()]),
            false,
            "https://m",
            &|url: &str| {
                seen.borrow_mut().push(url.to_owned());
                Err(DxError::failure("HTTP 404"))
            },
        ));
        assert_eq!(
            seen.into_inner(),
            ["https://m/org/apache/commons/commons-lang3/maven-metadata.xml"]
        );
    }

    #[test]
    fn an_update_stays_in_the_pinned_variant_and_off_old_date_versions() {
        let guava = &[
            "33.5.0-android",
            "33.5.0-jre",
            "33.6.0-android",
            "33.6.0-jre",
        ][..];
        let driver = &["13.6.2.jre8", "13.6.2.jre11", "13.6.3.jre8", "13.6.3.jre11"][..];
        let plain = &["42.2.28", "42.2.29", "42.2.29.jre7"][..];
        let collections = &["3.2.1", "3.2.2", "20031027.000000", "20040616"][..];
        let dates = &["20250517", "20261213"][..];
        for (listed, current, latest) in [
            (guava, "33.5.0-android", Some("33.6.0-android")),
            (guava, "33.6.0-android", None),
            (guava, "33.5.0-jre", Some("33.6.0-jre")),
            (guava, "21.0", Some("33.6.0-jre")),
            (driver, "13.6.2.jre8", Some("13.6.3.jre8")),
            (driver, "13.6.2.jre11", Some("13.6.3.jre11")),
            (plain, "42.2.28", Some("42.2.29")),
            (plain, "42.2.29", None),
            (collections, "3.2.1", Some("3.2.2")),
            (collections, "20031027.000000", Some("20040616")),
            (dates, "20250517", Some("20261213")),
        ] {
            let found = outdated_coordinates(
                "maven",
                &[format!("g:a:{current}")],
                &BTreeMap::new(),
                Scope::public(&[]),
                false,
                DEFAULT_BASE,
                &|_: &str| Ok(metadata(listed)),
            );
            assert_eq!(found.errors, Vec::<LookupError>::new(), "{current}");
            let offered: Vec<&str> = found
                .candidates
                .iter()
                .map(|cand| cand.latest.as_str())
                .collect();
            assert_eq!(offered, Vec::from_iter(latest), "{current}");
        }
        for (listed, latest) in [(collections, "3.2.2"), (dates, "20261213")] {
            assert_eq!(
                latest_stable("g:a", DEFAULT_BASE, &|_: &str| Ok(metadata(listed))),
                Ok(latest.to_owned())
            );
        }
    }

    #[test]
    fn a_version_catalog_is_read_as_toml() {
        let catalog = "[versions]\nlang = \"3.12.0\"\n\n[libraries]\njunit = { module = \"junit:junit\", version = \"4.12\" }\nlang3 = { group = \"org.apache.commons\", name = \"commons-lang3\", version.ref = \"lang\" }\nfresh = \"com.x:fresh:1.0\"\n";
        let found = outdated_coordinates(
            "dx_dokka",
            &catalog_coordinates(catalog).expect("catalog"),
            &BTreeMap::new(),
            Scope::public(&[]),
            false,
            DEFAULT_BASE,
            &repo,
        );
        assert_eq!(found.errors, Vec::<LookupError>::new());
        let latest: Vec<(&str, &str)> = found
            .candidates
            .iter()
            .map(|cand| (cand.package.as_str(), cand.latest.as_str()))
            .collect();
        assert_eq!(
            latest,
            [
                ("junit:junit", "4.13.2"),
                ("org.apache.commons:commons-lang3", "3.13.0")
            ]
        );
    }

    #[test]
    fn release_shape_skips_qualifier_tokens() {
        for bad in [
            "1.0-SNAPSHOT",
            "1.0-alpha-2",
            "1.0.beta1",
            "1.0-rc1",
            "1.0-CR2",
            "1.0-M3",
            "1.0-milestone-1",
            "1.0-preview",
        ] {
            assert!(!is_release(bad), "{bad}");
        }
        for good in ["1.0", "2.0.0", "33.0.0-jre", "1.0.Final"] {
            assert!(is_release(good), "{good}");
        }
    }

    #[test]
    fn the_resolved_version_is_current_and_an_override_is_flagged() {
        let resolved = BTreeMap::from([
            ("junit:junit".to_owned(), "4.13.2".to_owned()),
            ("g:a".to_owned(), "1.0".to_owned()),
        ]);
        let found = outdated_coordinates(
            "maven",
            &coordinates(),
            &resolved,
            Scope::public(&["junit:junit".to_owned(), "g:a".to_owned()]),
            false,
            DEFAULT_BASE,
            &repo,
        );
        assert!(
            !found
                .candidates
                .iter()
                .any(|cand| cand.package == "junit:junit")
        );
        assert_eq!(
            found.overridden,
            [Overridden {
                package: "junit:junit".into(),
                requested: "4.12".into(),
                resolved: "4.13.2".into(),
                set: "maven".into(),
            }]
        );
        let long = found.candidates.iter().find(|cand| cand.package == "g:a");
        assert_eq!(long.map(|cand| cand.current.as_str()), Some("1.0"));
    }
}
