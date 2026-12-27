use dx_error::DxError;
use dx_lockfiles::packages_props::Props;
use dx_version_order::NugetVersion;

use super::{Fetch, Findings, Latest, Scope, compare_declared};
use core::cmp::Ordering;
use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://api.nuget.org/v3-flatcontainer";

#[inline]
pub fn outdated(
    set: &str,
    files: &[Props],
    scope: Scope<'_>,
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let declared = files
        .iter()
        .flat_map(|props| &props.packages)
        .map(|entry| (entry.name.clone(), entry.version.clone()));
    compare_declared(set, declared, scope, nuget_cmp, |id| {
        let url = format!("{base}/{}/index.json", id.to_ascii_lowercase());
        let latest = fetch
            .get(&url)
            .and_then(|body| newest(&body, prereleases))?;
        Ok(Some(Latest {
            prerelease: latest.contains('-'),
            published: None,
            repo: None,
            version: latest,
        }))
    })
}

#[inline]
pub fn latest_stable(name: &str, base: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    let body = fetch.get(&format!("{base}/{}/index.json", name.to_ascii_lowercase()))?;
    newest(&body, false)
}

fn nuget_cmp(left: &str, right: &str) -> Ordering {
    NugetVersion::parse(left).cmp(&NugetVersion::parse(right))
}

fn newest(body: &str, prereleases: bool) -> Result<String, DxError> {
    let json: Value =
        serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))?;
    json.get("versions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|value| {
            (prereleases || !value.contains('-')) && NugetVersion::parse(value).is_some()
        })
        .max_by(|first, second| nuget_cmp(first, second))
        .map(str::to_owned)
        .ok_or_else(|| DxError::failure("no stable version"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Candidate;
    use core::cell::RefCell;
    use dx_lockfiles::packages_props::parse;

    const DECLARED: [(&str, &str); 4] = [
        ("Newtonsoft.Json", "12.0"),
        ("Fresh", "2.0.0"),
        ("Four.Part", "1.0.0.9"),
        ("Gone", "1.0.0"),
    ];

    fn props(declared: &[(&str, &str)]) -> Props {
        let entries: Vec<_> = declared
            .iter()
            .map(|&(name, version)| {
                [
                    "<PackageVersion Include=\"",
                    name,
                    "\" Version=\"",
                    version,
                    "\" />",
                ]
                .concat()
            })
            .collect();
        parse(&format!(
            "<Project><ItemGroup>{}</ItemGroup></Project>",
            entries.concat()
        ))
        .expect("props")
    }

    fn feed(url: &str) -> Result<String, DxError> {
        let path = url
            .strip_prefix("https://api.nuget.org/v3-flatcontainer/")
            .unwrap_or(url);
        Ok(match path {
            "newtonsoft.json/index.json" => {
                r#"{"versions":["12.0.1","13.0.1","13.0.3","14.0.0-beta1"]}"#
            }
            "fresh/index.json" => r#"{"versions":["2.0.0","2.1.0-rc.1"]}"#,
            "four.part/index.json" => r#"{"versions":["1.0.0.10","1.0.0.9","latest"]}"#,
            _ => return Err(DxError::failure("HTTP 404")),
        }
        .to_owned())
    }

    fn run(only: &[String]) -> Findings {
        outdated(
            "nuget",
            &[props(&DECLARED)],
            Scope::public(only),
            false,
            DEFAULT_BASE,
            &feed,
        )
    }

    #[test]
    fn prereleases_on_lists_the_newest_prerelease() {
        let only = ["Fresh".to_owned()];
        let found = outdated(
            "nuget",
            &[props(&DECLARED)],
            Scope::public(&only),
            true,
            DEFAULT_BASE,
            &feed,
        );
        assert_eq!(found.candidates[0].latest, "2.1.0-rc.1");
        assert!(found.candidates[0].prerelease);
    }

    #[test]
    fn the_newest_stable_version_is_listed_against_the_declared_one() {
        let found = run(&["Newtonsoft.Json".to_owned()]);
        assert_eq!(
            found.candidates,
            [Candidate {
                current: "12.0".into(),
                latest: "13.0.3".into(),
                package: "Newtonsoft.Json".into(),
                prerelease: false,
                published: None,
                repo: None,
                set: "nuget".into(),
                tags: None,
            }]
        );
    }

    #[test]
    fn versions_are_ordered_the_nuget_way() {
        for (declared, versions, latest) in [
            ("1.2", r#"["1.2.0"]"#, None),
            ("1.2.3", r#"["1.2.3-rc1"]"#, None),
            ("1.2.3-rc1", r#"["1.2.3"]"#, Some("1.2.3")),
            ("1.0.0.9", r#"["1.0.0.10","1.0.0.9"]"#, Some("1.0.0.10")),
            (
                "1.0.0-beta.2",
                r#"["1.0.0-beta.10"]"#,
                Some("1.0.0-beta.10"),
            ),
        ] {
            let found = outdated(
                "nuget",
                &[props(&[("Demo", declared)])],
                Scope::public(&[]),
                true,
                DEFAULT_BASE,
                &|_: &str| Ok(["{\"versions\":", versions, "}"].concat()),
            );
            assert_eq!(
                found.candidates.first().map(|cand| cand.latest.as_str()),
                latest,
                "{declared}"
            );
            assert!(found.errors.is_empty(), "{declared}");
        }
    }

    #[test]
    fn every_file_and_every_entry_is_compared() {
        let found = outdated(
            "nuget",
            &[props(&DECLARED[..2]), props(&DECLARED[2..3])],
            Scope::public(&[]),
            false,
            DEFAULT_BASE,
            &feed,
        );
        let packages: Vec<_> = found
            .candidates
            .iter()
            .map(|cand| cand.package.as_str())
            .collect();
        assert_eq!(packages, ["Four.Part", "Newtonsoft.Json"]);
    }

    #[test]
    fn failed_lookups_are_errors() {
        let found = run(&[]);
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "Gone");
    }

    #[test]
    fn the_package_filter_limits_lookups() {
        let found = run(&["Fresh".to_owned()]);
        assert!(found.candidates.is_empty() && found.errors.is_empty());
    }

    #[test]
    fn the_id_is_lowercased_in_the_url() {
        let seen = RefCell::new(Vec::new());
        drop(outdated(
            "nuget",
            &[props(&DECLARED)],
            Scope::public(&["Gone".to_owned()]),
            false,
            "https://n",
            &|url: &str| {
                seen.borrow_mut().push(url.to_owned());
                Err(DxError::failure("HTTP 404"))
            },
        ));
        assert_eq!(seen.into_inner(), ["https://n/gone/index.json"]);
    }
}
