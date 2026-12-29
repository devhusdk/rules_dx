use dx_error::DxError;

use super::{Candidate, Fetch, Findings, LookupError, wanted};
use alloc::collections::BTreeMap;
use core::cmp::Ordering;
use dx_module_bazel::{ModuleFile, RULES_DX, Value, compare_module_versions};

pub const DEFAULT_BASE: &str = "https://bcr.bazel.build";

pub const SET: &str = "bazel";

const NOT_LISTED: &str = "not in the Bazel Central Registry";

const SKIPPED_OVERRIDES: [&str; 3] = ["local_path_override", "git_override", "archive_override"];

const VERSION_OVERRIDES: [&str; 2] = ["single_version_override", "multiple_version_override"];

#[inline]
pub fn outdated(
    files: &[ModuleFile],
    only: &[String],
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let mut found = Findings::default();
    let Some((module, included)) = files.split_first() else {
        return found;
    };
    for call in module.calls_named("bazel_dep") {
        let Some(name) = call.str("name") else {
            continue;
        };
        let held = name == RULES_DX
            || is_skipped(module, name)
            || included.iter().any(|file| {
                is_skipped(file, name) || is_overridden(file, name, &VERSION_OVERRIDES)
            });
        if held || !wanted(only, name) {
            continue;
        }
        let error = |reason: String| LookupError {
            location: None,
            set: SET.to_owned(),
            package: name.to_owned(),
            reason,
        };
        let current = match module
            .override_version(name)
            .or_else(|_| module.bazel_dep_version(name))
        {
            Ok(version) => version.value.clone(),
            Err(reason) => {
                found.errors.push(error(reason.to_string()));
                continue;
            }
        };
        let url = format!("{base}/modules/{name}/metadata.json");
        let body = fetch.get(&url);
        let listed = prereleases || current.contains('-');
        match body.and_then(|text| Ok((newest(&text, listed)?, repo(&text)))) {
            Ok((latest, repo)) => {
                if compare_module_versions(&current, &latest) == Ordering::Less {
                    let prerelease = latest.contains('-');
                    found.candidates.push(Candidate {
                        set: SET.to_owned(),
                        package: name.to_owned(),
                        current,
                        latest,
                        published: None,
                        prerelease,
                        repo,
                        tags: None,
                    });
                }
            }
            Err(reason) if reason.message() == "HTTP 404" => {
                found.unknown.push(error(NOT_LISTED.to_owned()));
            }
            Err(reason) => found.errors.push(error(reason.to_string())),
        }
    }
    found
}

#[inline]
pub fn latest_stable(name: &str, base: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    newest(
        &fetch.get(&format!("{base}/modules/{name}/metadata.json"))?,
        false,
    )
}

#[inline]
pub fn newest_snapshot(
    module: &ModuleFile,
    base: &str,
    fetch: &dyn Fetch,
) -> Result<String, DxError> {
    let mut newest = BTreeMap::new();
    for call in module.calls_named("bazel_dep") {
        let Some(name) = call.str("name") else {
            continue;
        };
        if is_skipped(module, name) {
            continue;
        }
        let version = latest_stable(name, base, fetch)
            .map_err(|error| DxError::failure(format!("{name}: {error}")))?;
        drop(newest.insert(name.to_owned(), version));
    }
    let mut text = serde_json::to_string_pretty(&newest)
        .map_err(|error| DxError::failure(error.to_string()))?;
    text.push('\n');
    Ok(text)
}

fn repo(body: &str) -> Option<String> {
    let metadata: serde_json::Value = serde_json::from_str(body).ok()?;
    metadata
        .get("repository")?
        .as_array()?
        .iter()
        .filter_map(|entry| entry.as_str())
        .find_map(super::github_repo)
}

fn is_skipped(module: &ModuleFile, name: &str) -> bool {
    is_overridden(module, name, &SKIPPED_OVERRIDES)
}

fn is_overridden(module: &ModuleFile, name: &str, kinds: &[&str]) -> bool {
    kinds.iter().any(|kind| {
        module.calls_named(kind).any(|call| {
            matches!(call.arg("module_name"), Some(Value::Str(literal)) if literal.value == name)
        })
    })
}

fn newest(body: &str, prereleases: bool) -> Result<String, DxError> {
    let metadata: serde_json::Value =
        serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))?;
    let versions = metadata
        .get("versions")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| DxError::failure("metadata has no versions"))?;
    let yanked = metadata.get("yanked_versions");
    versions
        .iter()
        .filter_map(|value| value.as_str())
        .filter(|value| {
            (prereleases || !value.contains('-'))
                && yanked.and_then(|other| other.get(*value)).is_none()
        })
        .max_by(|first, second| compare_module_versions(first, second))
        .map(str::to_owned)
        .ok_or_else(|| DxError::failure("no stable version"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES_X: &str = "bazel_dep(name = \"rules_x\", version = \"1.0.0\")\n";

    const METADATA: &str = r#"{"versions":["1.0.0","1.2.0","2.0.0-rc1"],"yanked_versions":{}}"#;

    #[test]
    fn metadata_names_the_github_repository() {
        let body = r#"{"repository":["https://gitlab.com/x/y","github:o/rules_x"],"versions":[]}"#;
        assert_eq!(repo(body).as_deref(), Some("o/rules_x"));
        assert_eq!(repo(METADATA), None);
    }

    fn module(text: &str) -> ModuleFile {
        ModuleFile::parse(text).expect("parse")
    }

    fn run(text: &str, body: &'static str) -> Findings {
        outdated(&[module(text)], &[], false, DEFAULT_BASE, &|_: &str| {
            Ok(body.to_owned())
        })
    }

    #[test]
    fn prereleases_on_lists_the_newest_prerelease() {
        let found = outdated(&[module(RULES_X)], &[], true, DEFAULT_BASE, &|_: &str| {
            Ok(METADATA.to_owned())
        });
        assert_eq!(found.candidates[0].latest, "2.0.0-rc1");
        assert!(found.candidates[0].prerelease);
    }

    #[test]
    fn a_module_pinned_at_a_prerelease_follows_prereleases() {
        let found = run(
            "bazel_dep(name = \"rules_x\", version = \"2.0.0-rc0\")\n",
            r#"{"versions":["2.0.0-rc0","2.0.0-rc1"]}"#,
        );
        assert_eq!(found.candidates[0].latest, "2.0.0-rc1");
        assert!(found.candidates[0].prerelease);
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }

    #[test]
    fn behind_the_newest_stable_is_outdated() {
        let found = run(
            "bazel_dep(name = \"rules_x\", version = \"1.0.0\")\n",
            METADATA,
        );
        assert_eq!(
            found.candidates,
            vec![Candidate {
                set: "bazel".into(),
                package: "rules_x".into(),
                current: "1.0.0".into(),
                latest: "1.2.0".into(),
                published: None,
                prerelease: false,
                repo: None,
                tags: None,
            }]
        );
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }

    #[test]
    fn current_modules_are_not_listed() {
        let found = run(
            "bazel_dep(name = \"rules_x\", version = \"1.2.0\")\n",
            METADATA,
        );
        assert_eq!(found, Findings::default());
    }

    #[test]
    fn yanked_versions_are_skipped() {
        let body = r#"{"versions":["1.0.0","1.2.0"],"yanked_versions":{"1.2.0":"bad"}}"#;
        let found = run("bazel_dep(name = \"rules_x\", version = \"1.0.0\")\n", body);
        assert_eq!(found, Findings::default());
    }

    #[test]
    fn path_overrides_are_skipped() {
        let text = "bazel_dep(name = \"rules_x\", version = \"1.0.0\")\nlocal_path_override(module_name = \"rules_x\", path = \"x\")\n";
        assert_eq!(run(text, METADATA), Findings::default());
    }

    #[test]
    fn patched_single_version_overrides_are_checked_at_the_override_version() {
        let text = "bazel_dep(name = \"rules_x\", version = \"0.9.0\")\nsingle_version_override(\n    module_name = \"rules_x\",\n    patch_strip = 1,\n    patches = [\"//patches/rules_x:fix.patch\"],\n    version = \"1.0.0\",\n)\n";
        let found = run(text, METADATA);
        assert_eq!(
            found
                .candidates
                .iter()
                .map(|ch| (ch.package.as_str(), ch.current.as_str(), ch.latest.as_str()))
                .collect::<Vec<_>>(),
            [("rules_x", "1.0.0", "1.2.0")]
        );
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }

    #[test]
    fn the_newest_snapshot_lists_each_registry_module_once() {
        let text = "bazel_dep(name = \"rules_b\", version = \"1.0.0\")\n\
            bazel_dep(name = \"rules_a\", version = \"2.0.0\", dev_dependency = True)\n\
            bazel_dep(name = \"patched\", version = \"1.0.0\")\n\
            archive_override(module_name = \"patched\", urls = [\"https://example.com/p.tar.gz\"])\n";
        let snapshot = newest_snapshot(&module(text), DEFAULT_BASE, &|url: &str| {
            assert!(!url.contains("patched"), "{url}");
            Ok(METADATA.to_owned())
        });
        assert_eq!(
            snapshot.expect("snapshot"),
            "{\n  \"rules_a\": \"1.2.0\",\n  \"rules_b\": \"1.2.0\"\n}\n"
        );
        let failed = newest_snapshot(&module(text), DEFAULT_BASE, &|_: &str| {
            Err(DxError::failure("HTTP 404"))
        });
        assert!(
            failed
                .expect_err("lookup failure")
                .to_string()
                .contains("rules_b: HTTP 404"),
            "names the module"
        );
    }

    #[test]
    fn lookup_failures_are_reported_per_module() {
        let found = outdated(&[module(RULES_X)], &[], false, DEFAULT_BASE, &|_: &str| {
            Err(DxError::failure("HTTP 503"))
        });
        assert_eq!(found.candidates, Vec::<Candidate>::new());
        assert_eq!(found.errors[0].package, "rules_x");
        assert_eq!(found.errors[0].reason, "HTTP 503");
    }

    #[test]
    fn a_module_the_registry_does_not_have_is_unknown() {
        let found = outdated(&[module(RULES_X)], &[], false, DEFAULT_BASE, &|_: &str| {
            Err(DxError::failure("HTTP 404"))
        });
        assert_eq!(found.unknown[0].package, "rules_x");
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }

    #[test]
    fn modules_that_dx_moves_or_an_include_pins_are_left_alone() {
        let root = module(&format!(
            "bazel_dep(name = \"rules_dx\", version = \"0.0.1\")\nbazel_dep(name = \"rules_y\", version = \"1.0.0\")\n{RULES_X}"
        ));
        let included = module(
            "single_version_override(\n    module_name = \"rules_x\",\n    version = \"1.0.0\",\n)\n",
        );
        let found = outdated(&[root, included], &[], false, DEFAULT_BASE, &|_: &str| {
            Ok(METADATA.to_owned())
        });
        let listed: Vec<&str> = found
            .candidates
            .iter()
            .map(|candidate| candidate.package.as_str())
            .collect();
        assert_eq!(listed, ["rules_y"]);
    }

    #[test]
    fn the_package_filter_limits_lookups() {
        let found = outdated(
            &[module(RULES_X)],
            &["other".to_owned()],
            false,
            DEFAULT_BASE,
            &|_: &str| Err(DxError::failure("must not fetch")),
        );
        assert_eq!(found, Findings::default());
    }
}
