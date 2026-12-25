use dx_error::DxError;

use super::{Candidate, Fetch, Findings, LookupError, Overridden, Scope, wanted};
use alloc::collections::BTreeMap;
use dx_module_bazel::ModuleFile;
use mvn_version::ComparableVersion;
use toml_edit::{DocumentMut, Item};

pub const DEFAULT_BASE: &str = "https://repo1.maven.org/maven2";

const PRERELEASE: [&str; 6] = ["snapshot", "alpha", "beta", "rc", "cr", "preview"];

#[inline]
pub fn outdated(
    set: &str,
    module: &ModuleFile,
    resolved: &BTreeMap<String, String>,
    scope: Scope<'_>,
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    match module.maven_artifacts_of(set) {
        Ok(artifacts) => {
            let coordinates: Vec<&str> = artifacts
                .iter()
                .map(|artifact| artifact.value.as_str())
                .collect();
            outdated_coordinates(set, &coordinates, resolved, scope, prereleases, base, fetch)
        }
        Err(error) => lookup_failed(set, "maven.install", error.to_string()),
    }
}

#[inline]
pub fn outdated_catalog(
    set: &str,
    catalog: &str,
    resolved: &BTreeMap<String, String>,
    scope: Scope<'_>,
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    match catalog_coordinates(catalog) {
        Ok(coordinates) => {
            let borrowed: Vec<&str> = coordinates.iter().map(String::as_str).collect();
            outdated_coordinates(set, &borrowed, resolved, scope, prereleases, base, fetch)
        }
        Err(error) => lookup_failed(set, "libraries", error.to_string()),
    }
}

fn lookup_failed(set: &str, package: &str, reason: String) -> Findings {
    Findings {
        errors: vec![LookupError {
            location: None,
            package: package.to_owned(),
            reason,
            set: set.to_owned(),
        }],
        ..Findings::default()
    }
}

fn catalog_coordinates(text: &str) -> Result<Vec<String>, toml_edit::TomlError> {
    let doc: DocumentMut = text.parse()?;
    let versions = doc.get("versions").and_then(Item::as_table_like);
    let Some(libraries) = doc.get("libraries").and_then(Item::as_table_like) else {
        return Ok(Vec::new());
    };
    Ok(libraries
        .iter()
        .filter_map(|(_, entry)| {
            if let Some(coordinate) = entry.as_str() {
                return Some(coordinate.to_owned());
            }
            let table = entry.as_table_like()?;
            let module = match table.get("module").and_then(Item::as_str) {
                Some(module) => module.to_owned(),
                None => format!(
                    "{}:{}",
                    table.get("group")?.as_str()?,
                    table.get("name")?.as_str()?
                ),
            };
            let version = table.get("version")?;
            let version = match version.as_str() {
                Some(literal) => literal,
                None => versions?
                    .get(version.as_table_like()?.get("ref")?.as_str()?)?
                    .as_str()?,
            };
            Some(format!("{module}:{version}"))
        })
        .collect())
}

fn outdated_coordinates(
    set: &str,
    coordinates: &[&str],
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
        let url = format!(
            "{base}/{}/{}/maven-metadata.xml",
            group.replace('.', "/"),
            artifact_id
        );
        match fetch.get(&url).and_then(|body| newest(&body, prereleases)) {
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

fn newest(body: &str, prereleases: bool) -> Result<String, DxError> {
    let versions = body
        .split_once("<versions>")
        .and_then(|(_, rest)| rest.split_once("</versions>"))
        .map(|(inside, _)| inside)
        .ok_or_else(|| DxError::failure("no versions in maven-metadata.xml"))?;
    versions
        .split("<version>")
        .skip(1)
        .filter_map(|chunk| {
            chunk
                .split_once("</version>")
                .map(|(value, _)| value.trim())
        })
        .filter(|version| !version.is_empty() && (prereleases || is_release(version)))
        .max_by_key(|version| ComparableVersion::new(version))
        .map(str::to_owned)
        .ok_or_else(|| DxError::failure("no release version"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use core::fmt::Write as _;

    const MODULE: &str = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(artifacts = [\"junit:junit:4.12\", \"org.apache.commons:commons-lang3:3.12.0\", \"com.x:fresh:1.0\", \"com.x:gone:1.0\", \"bad:coordinate\", \"g:a:jar:sources:1.0\"])\n";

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
            _ => return Err(DxError::failure("HTTP 404")),
        })
    }

    fn run(only: &[String]) -> Findings {
        let module = ModuleFile::parse(MODULE).expect("parse");
        outdated(
            "maven",
            &module,
            &BTreeMap::new(),
            Scope::public(only),
            false,
            DEFAULT_BASE,
            &repo,
        )
    }

    #[test]
    fn prereleases_on_lists_the_newest_prerelease() {
        let module = ModuleFile::parse(MODULE).expect("parse");
        let only = ["junit:junit".to_owned()];
        let found = outdated(
            "maven",
            &module,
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
    fn failed_lookups_are_errors() {
        let found = run(&[]);
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "com.x:gone");
    }

    #[test]
    fn the_package_filter_limits_lookups() {
        let found = run(&["junit:junit".to_owned()]);
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }

    #[test]
    fn the_group_becomes_a_path() {
        let module = ModuleFile::parse(MODULE).expect("parse");
        let seen = RefCell::new(Vec::new());
        drop(outdated(
            "maven",
            &module,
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
    fn a_version_catalog_is_read_as_toml() {
        let catalog = "[versions]\nlang = \"3.12.0\"\n\n[libraries]\njunit = { module = \"junit:junit\", version = \"4.12\" }\nlang3 = { group = \"org.apache.commons\", name = \"commons-lang3\", version.ref = \"lang\" }\nfresh = \"com.x:fresh:1.0\"\n";
        let found = outdated_catalog(
            "dx_dokka",
            catalog,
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
    fn a_malformed_catalog_is_a_lookup_error() {
        let found = outdated_catalog(
            "dx_dokka",
            "[libraries\n",
            &BTreeMap::new(),
            Scope::public(&[]),
            false,
            DEFAULT_BASE,
            &repo,
        );
        let failed: Vec<(&str, &str)> = found
            .errors
            .iter()
            .map(|error| (error.set.as_str(), error.package.as_str()))
            .collect();
        assert_eq!(failed, [("dx_dokka", "libraries")]);
        assert_eq!(found.candidates, Vec::<Candidate>::new());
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
        let module = ModuleFile::parse(MODULE).expect("parse");
        let resolved = BTreeMap::from([
            ("junit:junit".to_owned(), "4.13.2".to_owned()),
            ("g:a".to_owned(), "1.0".to_owned()),
        ]);
        let found = outdated(
            "maven",
            &module,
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
