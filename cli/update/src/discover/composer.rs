use super::{Candidate, Fetch, Findings, LookupError, github_repo, wanted};
use alloc::collections::BTreeMap;
use dx_error::DxError;
use dx_version_order::ComposerVersion;
use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://repo.packagist.org";

struct Release {
    order: ComposerVersion,
    published: Option<String>,
    repo: Option<String>,
    version: String,
}

#[inline]
pub fn outdated(
    set: &str,
    manifests: &[String],
    locks: &[String],
    only: &[String],
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let mut found = Findings::default();
    let locked = locked_versions(locks);
    let mut direct: Vec<String> = manifests.iter().flat_map(|text| requires(text)).collect();
    direct.sort();
    direct.dedup();
    for name in direct {
        if !wanted(only, &name) {
            continue;
        }
        let Some(current) = locked.get(&name) else {
            continue;
        };
        let url = format!("{base}/p2/{name}.json");
        let release = installed_order(current).and_then(|installed| {
            let latest = newest(&fetch.get(&url)?, &name, prereleases)?;
            Ok((latest.order > installed).then_some(latest))
        });
        match release {
            Ok(Some(latest)) => found.candidates.push(Candidate {
                set: set.to_owned(),
                package: name,
                current: current.clone(),
                prerelease: latest.order.is_prerelease(),
                latest: latest.version,
                published: latest.published,
                repo: latest.repo,
                tags: None,
            }),
            Ok(None) => {}
            Err(reason) => found.errors.push(LookupError {
                location: None,
                set: set.to_owned(),
                package: name,
                reason: reason.to_string(),
            }),
        }
    }
    found
}

fn requires(text: &str) -> Vec<String> {
    let Ok(json) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    ["require", "require-dev"]
        .iter()
        .filter_map(|key| json.get(key)?.as_object())
        .flat_map(|map| map.keys())
        .filter(|name| name.contains('/'))
        .cloned()
        .collect()
}

fn locked_versions(locks: &[String]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for text in locks {
        let Ok(json) = serde_json::from_str::<Value>(text) else {
            continue;
        };
        for key in ["packages", "packages-dev"] {
            for entry in json
                .get(key)
                .and_then(|value| value.as_array())
                .into_iter()
                .flatten()
            {
                if let (Some(name), Some(version)) =
                    (entry["name"].as_str(), entry["version"].as_str())
                {
                    let bare_version = version.strip_prefix('v').unwrap_or(version);
                    if !bare_version.starts_with("dev-") && !bare_version.ends_with("-dev") {
                        drop(out.insert(name.to_owned(), bare_version.to_owned()));
                    }
                }
            }
        }
    }
    out
}

fn installed_order(version: &str) -> Result<ComposerVersion, DxError> {
    ComposerVersion::parse(version)
        .ok_or_else(|| DxError::failure(format!("cannot order the installed version {version:?}")))
}

fn newest(body: &str, name: &str, prereleases: bool) -> Result<Release, DxError> {
    let json: Value =
        serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))?;
    let entries = json
        .get("packages")
        .and_then(|packages| packages.get(name))
        .and_then(Value::as_array)
        .ok_or_else(|| DxError::failure("package not found"))?;
    entries
        .iter()
        .filter_map(|entry| {
            let version = entry.get("version")?.as_str()?;
            if version.starts_with("dev-") || version.ends_with("-dev") {
                return None;
            }
            let bare_version = version.strip_prefix('v').unwrap_or(version);
            let order = ComposerVersion::parse(bare_version)?;
            if order.is_prerelease() && !prereleases {
                return None;
            }
            let repo = entry
                .get("source")
                .and_then(|source| source.get("url"))
                .and_then(Value::as_str)
                .and_then(github_repo);
            Some(Release {
                order,
                published: entry.get("time").and_then(Value::as_str).map(str::to_owned),
                repo,
                version: bare_version.to_owned(),
            })
        })
        .max_by(|first, second| first.order.cmp(&second.order))
        .ok_or_else(|| DxError::failure("no stable version"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{"require":{"php":"^8.2","ext-json":"*","psr/log":"^1.0","acme/gone":"^1.0"},"require-dev":{"phpunit/phpunit":"^10.0","acme/fresh":"^2.0"}}"#;

    const LOCK: &str = r#"{"packages":[{"name":"psr/log","version":"1.1.3"},{"name":"acme/gone","version":"v1.0.0"},{"name":"acme/fresh","version":"2.0.0"},{"name":"psr/extra","version":"1.0.0"}],"packages-dev":[{"name":"phpunit/phpunit","version":"10.5.1"}]}"#;

    fn api(url: &str) -> Result<String, DxError> {
        let path = url
            .strip_prefix("https://repo.packagist.org/")
            .unwrap_or(url);
        Ok(match path {
            "p2/psr/log.json" => {
                r#"{"packages":{"psr/log":[{"version":"3.0.0-RC1","time":"2026-03-01T00:00:00+00:00"},{"version":"3.0.2","time":"2026-02-01T00:00:00+00:00","source":{"url":"https://github.com/php-fig/log.git"}},{"version":"dev-master"},{"version":"1.1.3"}]}}"#
            }
            "p2/phpunit/phpunit.json" => {
                r#"{"packages":{"phpunit/phpunit":[{"version":"v10.5.1"}]}}"#
            }
            "p2/acme/fresh.json" => r#"{"packages":{"acme/fresh":[{"version":"2.0.0"}]}}"#,
            _ => return Err(DxError::failure("HTTP 404")),
        }
        .to_owned())
    }

    fn run(only: &[String], prereleases: bool) -> Findings {
        outdated(
            "php",
            &[JSON.to_owned()],
            &[LOCK.to_owned()],
            only,
            prereleases,
            DEFAULT_BASE,
            &api,
        )
    }

    #[test]
    fn the_newest_stable_release_is_listed() {
        let found = run(&["psr/log".to_owned()], false);
        assert_eq!(
            found.candidates,
            [Candidate {
                set: "php".into(),
                package: "psr/log".into(),
                current: "1.1.3".into(),
                latest: "3.0.2".into(),
                published: Some("2026-02-01T00:00:00+00:00".into()),
                prerelease: false,
                repo: Some("php-fig/log".into()),
                tags: None,
            }]
        );
    }

    #[test]
    fn prereleases_on_lists_the_release_candidate_only_when_newer() {
        let found = run(&["psr/log".to_owned()], true);
        assert_eq!(found.candidates[0].latest, "3.0.2");
    }

    #[test]
    fn platform_requires_and_current_packages_are_not_listed() {
        let found = run(&[], false);
        let names: Vec<_> = found
            .candidates
            .iter()
            .map(|cand| cand.package.as_str())
            .collect();
        assert_eq!(names, ["psr/log"]);
    }

    #[test]
    fn failed_lookups_are_errors() {
        let found = run(&[], false);
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "acme/gone");
    }

    #[test]
    fn the_package_filter_limits_lookups() {
        let found = run(&["acme/fresh".to_owned()], false);
        assert!(found.candidates.is_empty() && found.errors.is_empty());
    }

    fn offered(installed: &str, published: &[&str], prereleases: bool) -> Findings {
        let entries: Vec<Value> = published
            .iter()
            .map(|version| serde_json::json!({"version": version}))
            .collect();
        let body = serde_json::json!({"packages": {"acme/shop": entries}}).to_string();
        let lock = serde_json::json!({
            "packages": [{"name": "acme/shop", "version": installed}],
        });
        outdated(
            "php",
            &[r#"{"require":{"acme/shop":"^1.0"}}"#.to_owned()],
            &[lock.to_string()],
            &[],
            prereleases,
            DEFAULT_BASE,
            &|_: &str| Ok(body.clone()),
        )
    }

    #[test]
    fn suffixes_follow_the_stability_order_of_composer() {
        for (installed, published, prereleases, expected) in [
            ("2.4.6-p1", ["2.4.5", "2.4.6"], false, None),
            ("2.4.6", ["2.4.6", "2.4.6-p1"], false, Some("2.4.6-p1")),
            (
                "2.4.6-p1",
                ["2.4.6-p2", "2.4.6-p10"],
                false,
                Some("2.4.6-p10"),
            ),
            ("0.9.0", ["0.9.0", "1.0.0-b1"], false, None),
            ("0.9.0", ["0.9.0", "1.0.0-a1"], false, None),
            ("0.9.0", ["1.0.0-a2", "1.0.0-b1"], true, Some("1.0.0-b1")),
            ("1.0.0-RC1", ["1.0.0-beta2", "1.0.0"], false, Some("1.0.0")),
        ] {
            let found = offered(installed, &published, prereleases);
            let latest = found.candidates.first().map(|item| item.latest.as_str());
            assert_eq!(latest, expected, "{installed} with {published:?}");
        }
    }

    #[test]
    fn an_installed_version_without_an_order_is_an_error() {
        let found = offered("2.0.0-beta2.1", &["1.9.0"], false);
        assert_eq!(found.candidates, Vec::<Candidate>::new());
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "acme/shop");
    }
}
