mod tools;
mod ubuntu;

use crate::discover::{Candidate, Fetch, Findings, LookupError, github, pypi, release_cmp, ruby};
use alloc::collections::BTreeMap;
use core::cmp::Ordering;
use dx_error::DxError;
use serde_json::{Map, Value};
use std::fs;
use std::path::Component;
use std::path::Path;

pub const SET: &str = "pins";

pub const DATA_TARGET: &str = "//core/modules:update_pins_data";

pub const DATA_FILE: &str = "core/pins_data.bzl";

pub const QUALITY_FILE: &str = "core/quality/artifacts/pins.json";

pub const QUALITY_LOCK: &str = "core/quality/artifacts/lock.json";

pub const QUALITY_LOCK_TARGET: &str = "//core/quality/artifacts:update";

struct FollowedArchive<'input> {
    repo: String,
    tag_prefix: String,
    version: &'input str,
}

#[inline]
pub fn listed(workspace: &Path) -> Vec<String> {
    let mut found = Vec::new();
    if workspace.join(QUALITY_FILE).is_file() {
        found.push(QUALITY_FILE.to_owned());
    }
    let Ok(entries) = fs::read_dir(workspace) else {
        return found;
    };
    for entry in entries.flatten() {
        let Ok(dir) = entry.file_name().into_string() else {
            continue;
        };
        let Ok(text) = fs::read_to_string(entry.path().join("lang.json")) else {
            continue;
        };
        let Ok(lang) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let Some(pins) = lang.get("pins").and_then(Value::as_array) else {
            continue;
        };
        for pin in pins.iter().filter_map(Value::as_str) {
            let path = Path::new(pin);
            let inside = path
                .components()
                .all(|part| matches!(part, Component::Normal(_)));
            if inside
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            {
                found.push(format!("{dir}/{pin}"));
            }
        }
    }
    found.sort();
    found
}

#[inline]
pub fn outdated(
    path: &str,
    text: &str,
    github_base: &str,
    rubygems_base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let mut found = Findings::default();
    let problem = |package: &str, reason: String| LookupError {
        package: package.to_owned(),
        reason,
        set: SET.to_owned(),
    };
    let pins: Value = match serde_json::from_str(text) {
        Ok(pins) => pins,
        Err(error) => {
            found.errors.push(problem(path, error.to_string()));
            return found;
        }
    };
    let archives = pins.get("archives").and_then(Value::as_object);
    let quality = quality_tools(path, &pins);
    if pins.get("cells").is_some() || (archives.is_none() && quality.is_none()) {
        match version_of(&pins) {
            Ok(current) => match newest_version(&pins, github_base, rubygems_base, fetch) {
                Ok(latest) => push_newer(&mut found, path, current, latest),
                Err(error) => found.errors.push(problem(path, error.to_string())),
            },
            Err(error) => found.errors.push(problem(path, error.to_string())),
        }
    }
    let mut tags: BTreeMap<(String, String), Result<String, String>> = BTreeMap::new();
    let mut latest_tag = |repo: &str, prefix: &str| {
        tags.entry((repo.to_owned(), prefix.to_owned()))
            .or_insert_with(|| {
                github::latest_tag(repo, prefix, github_base, fetch)
                    .map_err(|error| error.to_string())
            })
            .clone()
    };
    for (name, archive) in archives.into_iter().flatten() {
        let Some(followed) = followed_archive(archive) else {
            continue;
        };
        let package = format!("{path}#{name}");
        match latest_tag(&followed.repo, &followed.tag_prefix) {
            Ok(latest) => push_newer(&mut found, &package, followed.version, latest),
            Err(reason) => found.errors.push(problem(&package, reason)),
        }
    }
    for (name, tool) in quality.into_iter().flatten() {
        let package = format!("{path}#{name}");
        let newest = match tools::release(tool) {
            Some(tools::Release::GitHub { repo, tag_prefix }) => latest_tag(repo, tag_prefix),
            Some(tools::Release::PyPi { project }) => {
                pypi::latest_stable(project, pypi::DEFAULT_BASE, fetch)
                    .map_err(|error| error.to_string())
            }
            None => {
                let reason = "its release_page is not on GitHub or PyPI".to_owned();
                found.unknown.push(problem(&package, reason));
                continue;
            }
        };
        let current = version_of(tool).map_err(|error| error.to_string());
        match current.and_then(|version| Ok((version, newest?))) {
            Ok((version, latest)) => push_newer(&mut found, &package, version, latest),
            Err(reason) => found.errors.push(problem(&package, reason)),
        }
    }
    found
}

fn quality_tools<'pins>(path: &str, pins: &'pins Value) -> Option<&'pins Map<String, Value>> {
    if path == QUALITY_FILE {
        tools::entries(pins)
    } else {
        None
    }
}

fn push_newer(found: &mut Findings, package: &str, current: &str, latest: String) {
    if release_cmp(&latest, current) == Ordering::Greater {
        found.candidates.push(Candidate {
            current: current.to_owned(),
            latest,
            package: package.to_owned(),
            prerelease: false,
            published: None,
            repo: None,
            set: SET.to_owned(),
            tags: None,
        });
    }
}

fn followed_archive(archive: &Value) -> Option<FollowedArchive<'_>> {
    let version = archive.get("version").and_then(Value::as_str)?;
    let url = first_url(archive).ok()?;
    let path = url.strip_prefix("https://github.com/")?;
    let parts: Vec<&str> = path.split('/').collect();
    let tag = match *parts.as_slice() {
        [_, _, "releases", "download", tag, _] => tag,
        [_, _, "archive", "refs", "tags", file] | [_, _, "archive", file] => {
            [".tar.gz", ".tar.xz", ".tar.bz2", ".tgz", ".zip"]
                .iter()
                .find_map(|ext| file.strip_suffix(ext))?
        }
        _ => return None,
    };
    let (owner, repo) = (parts.first()?, parts.get(1)?);
    let tag_prefix = tag.strip_suffix(version)?;
    if version.is_empty() || github::is_commit(version) || owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some(FollowedArchive {
        repo: format!("{owner}/{repo}"),
        tag_prefix: tag_prefix.to_owned(),
        version,
    })
}

#[inline]
#[must_use]
pub fn split(package: &str) -> (&str, Option<&str>) {
    match package.split_once('#') {
        Some((path, archive)) => (path, Some(archive)),
        None => (package, None),
    }
}

#[inline]
pub fn newest_version(
    pins: &Value,
    github_base: &str,
    rubygems_base: &str,
    fetch: &dyn Fetch,
) -> Result<String, DxError> {
    if let Some(suite) = ubuntu::suite(pins) {
        return ubuntu::latest(pins, suite, fetch);
    }
    let (_, cell) = first_cell(pins)?;
    let url = first_url(cell)?;
    if cell["type"] == "gem" {
        let version = version_of(pins)?;
        let name = gem_name(url, version)?;
        let body = fetch.get(&format!("{rubygems_base}/api/v1/versions/{name}.json"))?;
        return ruby::newest(&body, false).map(|(number, _, _)| number);
    }
    let repo = github_repo(url)?;
    let tag = github::latest_tag(&repo, "", github_base, fetch)?;
    Ok(tag.strip_prefix('v').unwrap_or(&tag).to_owned())
}

#[inline]
pub fn rewrite(
    path: &str,
    text: &str,
    archive: Option<&str>,
    latest: &str,
    fetch: &dyn Fetch,
) -> Result<Option<String>, DxError> {
    let mut pins: Value =
        serde_json::from_str(text).map_err(|error| DxError::failure(error.to_string()))?;
    if let Some(quality) = quality_tools(path, &pins) {
        return tools::rewrite(text, quality, archive, latest, fetch);
    }
    let download = |url: &str| fetch.download_sha256(url);
    let Some(found) = archive else {
        if let Some(suite) = ubuntu::suite(&pins) {
            return ubuntu::rewrite(&pins, suite, latest, fetch);
        }
        return rewrite_cells(pins, latest, &download);
    };
    let entry = pins
        .get_mut("archives")
        .and_then(|archives| archives.get_mut(found))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| DxError::failure(format!("pins.json has no archive {found}")))?;
    let old = entry
        .get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| DxError::failure(format!("archive {found} has no version")))?
        .to_owned();
    if old == latest {
        return Ok(None);
    }
    let mut digests = BTreeMap::new();
    move_entry(entry, &old, latest, &mut digests, &download)?;
    let _unused = entry.insert("version".to_owned(), Value::String(latest.to_owned()));
    render(&pins).map(Some)
}

fn rewrite_cells(
    mut pins: Value,
    latest: &str,
    download: &dyn Fn(&str) -> Result<String, DxError>,
) -> Result<Option<String>, DxError> {
    let old = version_of(&pins)?.to_owned();
    if old == latest {
        return Ok(None);
    }
    let mut digests: BTreeMap<String, String> = BTreeMap::new();
    let cells = pins
        .get_mut("cells")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| DxError::failure("pins.json has no cells"))?;
    for cell in cells.values_mut().filter_map(Value::as_object_mut) {
        if cell.contains_key("stub") || !cell.contains_key("urls") {
            continue;
        }
        move_entry(cell, &old, latest, &mut digests, download)?;
    }
    let _unused = pins
        .as_object_mut()
        .ok_or_else(|| DxError::failure("pins.json is not an object"))?
        .insert("version".to_owned(), Value::String(latest.to_owned()));
    render(&pins).map(Some)
}

fn move_entry(
    entry: &mut Map<String, Value>,
    old: &str,
    latest: &str,
    digests: &mut BTreeMap<String, String>,
    download: &dyn Fn(&str) -> Result<String, DxError>,
) -> Result<(), DxError> {
    let urls: Vec<String> = entry
        .get("urls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|url| url.replace(old, latest))
        .collect();
    let first = urls
        .first()
        .ok_or_else(|| DxError::failure("an entry lists no url"))?;
    let digest = if let Some(digest) = digests.get(first) {
        digest.clone()
    } else {
        let digest = download(first)?;
        drop(digests.insert(first.clone(), digest.clone()));
        digest
    };
    drop(entry.insert("sha256".to_owned(), Value::String(digest)));
    drop(entry.insert(
        "urls".to_owned(),
        Value::Array(urls.into_iter().map(Value::String).collect()),
    ));
    if let Some(prefix) = entry.get("strip_prefix").and_then(Value::as_str) {
        let moved = prefix.replace(old, latest);
        drop(entry.insert("strip_prefix".to_owned(), Value::String(moved)));
    }
    Ok(())
}

#[inline]
pub fn render(pins: &Value) -> Result<String, DxError> {
    let mut out = serde_json::to_string_pretty(&sorted(pins))
        .map_err(|error| DxError::failure(error.to_string()))?;
    out.push('\n');
    Ok(out)
}

fn sorted(value: &Value) -> Value {
    match *value {
        Value::Object(ref map) => {
            let ordered: BTreeMap<&String, Value> = map
                .iter()
                .map(|(name, child)| (name, sorted(child)))
                .collect();
            let mut out = Map::new();
            for (name, child) in ordered {
                let _unused = out.insert(name.clone(), child);
            }
            Value::Object(out)
        }
        Value::Array(ref items) => Value::Array(items.iter().map(sorted).collect()),
        ref other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) => {
            other.clone()
        }
    }
}

fn version_of(pins: &Value) -> Result<&str, DxError> {
    pins.get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| DxError::failure("pins.json has no version"))
}

fn first_cell(pins: &Value) -> Result<(&String, &Value), DxError> {
    pins.get("cells")
        .and_then(Value::as_object)
        .and_then(|cells| cells.iter().find(|entry| entry.1.get("stub").is_none()))
        .ok_or_else(|| DxError::failure("pins.json has no downloadable cell"))
}

fn first_url(cell: &Value) -> Result<&str, DxError> {
    cell.get("urls")
        .and_then(|urls| urls.get(0))
        .and_then(Value::as_str)
        .ok_or_else(|| DxError::failure("an entry lists no url"))
}

fn github_repo(url: &str) -> Result<String, DxError> {
    let path = url
        .strip_prefix("https://github.com/")
        .ok_or_else(|| DxError::failure("the first url is not on github.com"))?;
    let mut parts = path.split('/');
    match (parts.next(), parts.next()) {
        (Some(owner), Some(repo)) if !owner.is_empty() && !repo.is_empty() => {
            Ok(format!("{owner}/{repo}"))
        }
        _ => Err(DxError::failure("the first url names no GitHub repository")),
    }
}

fn gem_name<'input>(url: &'input str, version: &str) -> Result<&'input str, DxError> {
    let file = url.rsplit('/').next().unwrap_or(url);
    file.split_once(&format!("-{version}"))
        .map(|(name, _)| name)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| DxError::failure("the gem url does not hold the version"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;

    const PINS: &str = r#"{
  "cells": {
    "linux_x86_64": {
      "binary": "bin/tool",
      "executable": true,
      "sha256": "aa",
      "urls": [
        "https://github.com/Org/Tool/releases/download/v1.0.0/tool-1.0.0-linux.tar.gz"
      ]
    },
    "macos_arm64": {
      "binary": "bin/tool",
      "sha256": "aa",
      "urls": [
        "https://github.com/Org/Tool/releases/download/v1.0.0/tool-1.0.0-linux.tar.gz"
      ]
    },
    "windows_x86_64": {
      "binary": "tool.exe",
      "stub": "exit 2\n"
    }
  },
  "version": "1.0.0"
}
"#;

    const GEM: &str = r#"{"cells":{"linux_x86_64":{"binary":"b","sha256":"aa","type":"gem","urls":["https://rubygems.org/downloads/sorbet-static-0.6.1-x86_64-linux.gem"]}},"version":"0.6.1"}"#;

    const ARCHIVES: &str = r#"{
  "archives": {
    "lib": {
      "sha256": "aa",
      "strip_prefix": "lib-lib-v2.0.0",
      "urls": [
        "https://github.com/Org/Lib/archive/refs/tags/lib-v2.0.0.tar.gz"
      ],
      "version": "2.0.0"
    },
    "lib_tool": {
      "sha256": "aa",
      "urls": [
        "https://github.com/Org/Lib/releases/download/lib-v2.0.0/tool"
      ],
      "version": "2.0.0"
    },
    "nightly": {
      "sha256": "aa",
      "urls": [
        "https://github.com/Org/Tool/releases/download/10082026/tool-1.0.0.tar.xz"
      ],
      "version": "1.0.0"
    },
    "odd": {
      "sha256": "aa",
      "urls": [
        "https://github.com/Org/Odd/archive/v2.0.0.zip"
      ],
      "version": "2.0.0"
    },
    "unversioned": {
      "sha256": "aa"
    },
    "vendor": {
      "sha256": "aa",
      "urls": [
        "https://example.com/vendor-1.0.0.tar.gz"
      ],
      "version": "1.0.0"
    }
  }
}
"#;

    fn fake(url: &str) -> Result<String, DxError> {
        match url {
            "https://api.github.com/repos/Org/Tool/releases/latest" => {
                Ok(r#"{"tag_name":"v1.2.0","published_at":"2026-01-01T00:00:00Z"}"#.to_owned())
            }
            "https://api.github.com/repos/Org/Lib/releases/latest" => {
                Ok(r#"{"tag_name":"lib-v2.1.0"}"#.to_owned())
            }
            "https://api.github.com/repos/Org/Odd/releases/latest" => {
                Ok(r#"{"tag_name":"3.0.0"}"#.to_owned())
            }
            "https://rubygems.org/api/v1/versions/sorbet-static.json" => Ok(
                r#"[{"number":"0.7.0.pre","prerelease":true},{"number":"0.6.9","prerelease":false},{"number":"0.6.1","prerelease":false}]"#
                    .to_owned(),
            ),
            other => Err(DxError::failure(format!("unexpected {other}"))),
        }
    }

    struct Downloads<'run>(&'run dyn Fn(&str) -> Result<String, DxError>);

    impl Fetch for Downloads<'_> {
        fn download_sha256(&self, url: &str) -> Result<String, DxError> {
            (self.0)(url)
        }

        fn get(&self, url: &str) -> Result<String, DxError> {
            Err(DxError::failure(format!("unexpected {url}")))
        }
    }

    fn parse(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn github_pins_follow_the_latest_release() {
        let found = newest_version(
            &parse(PINS),
            "https://api.github.com",
            "https://rubygems.org",
            &fake,
        );
        assert_eq!(found.unwrap(), "1.2.0");
    }

    #[test]
    fn gem_pins_follow_the_newest_stable_gem() {
        let found = newest_version(
            &parse(GEM),
            "https://api.github.com",
            "https://rubygems.org",
            &fake,
        );
        assert_eq!(found.unwrap(), "0.6.9");
    }

    #[test]
    fn rewrite_moves_version_urls_and_digests_and_skips_stubs() {
        let seen = RefCell::new(Vec::new());
        let download = |url: &str| {
            seen.borrow_mut().push(url.to_owned());
            Ok("bb".repeat(32))
        };
        let out = rewrite("a/pins.json", PINS, None, "1.2.0", &Downloads(&download))
            .unwrap()
            .unwrap();
        let want = PINS
            .replace("1.0.0", "1.2.0")
            .replace("\"aa\"", &format!("\"{}\"", "bb".repeat(32)));
        assert_eq!(out, want);
        assert_eq!(seen.borrow().len(), 1);
    }

    #[test]
    fn rewrite_to_the_same_version_changes_nothing() {
        let download = |_: &str| Err(DxError::failure("no download"));
        assert_eq!(
            rewrite("a/pins.json", PINS, None, "1.0.0", &Downloads(&download)).unwrap(),
            None
        );
    }

    #[test]
    fn outdated_reports_a_newer_release_once() {
        let found = outdated(
            "a/pins.json",
            PINS,
            "https://api.github.com",
            "https://rubygems.org",
            &fake,
        );
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.candidates[0].package, "a/pins.json");
        assert_eq!(found.candidates[0].latest, "1.2.0");
        let current = PINS.replace("1.0.0", "1.2.0");
        let found_2 = outdated(
            "a/pins.json",
            &current,
            "https://api.github.com",
            "https://rubygems.org",
            &fake,
        );
        assert!(found_2.candidates.is_empty() && found_2.errors.is_empty());
    }

    #[test]
    fn a_pin_newer_than_the_latest_release_is_not_a_downgrade() {
        for text in [
            PINS.replace("1.0.0", "1.10.0"),
            ARCHIVES.replace("2.0.0", "2.10.0"),
        ] {
            let found = outdated(
                "a/pins.json",
                &text,
                "https://api.github.com",
                "https://rubygems.org",
                &fake,
            );
            assert_eq!(found.candidates, [], "{text}");
        }
    }

    #[test]
    fn an_archive_of_a_commit_has_no_release_to_follow() {
        let commit = "82a5df325c8b68d7f08d78293fd541047503ddac";
        let text = format!(
            r#"{{"archives":{{"lib":{{"sha256":"aa","urls":["https://github.com/Org/Tool/archive/{commit}.tar.gz"],"version":"{commit}"}}}}}}"#
        );
        let found = outdated("a/pins.json", &text, "", "", &|url: &str| {
            Err(DxError::failure(format!("unexpected {url}")))
        });
        assert_eq!(found, Findings::default());
    }

    #[test]
    fn tools_outside_the_quality_file_leave_its_cells_in_charge() {
        let php = PINS.replacen(
            "\n  },\n  \"version\"",
            r#"
  },
  "tools": {
    "phpstan": {
      "sha256": "cc",
      "urls": [
        "https://github.com/phpstan/phpstan/releases/download/2.3.5/phpstan.phar"
      ],
      "version": "2.3.5"
    }
  },
  "version""#,
            1,
        );
        let path = "php/pins.json";
        let found = outdated(
            path,
            &php,
            "https://api.github.com",
            "https://rubygems.org",
            &fake,
        );
        let packages: Vec<&str> = found
            .candidates
            .iter()
            .map(|cand| cand.package.as_str())
            .collect();
        assert_eq!(packages, [path]);
        assert_eq!((found.errors, found.unknown), (vec![], vec![]));
        let digest = |_: &str| Ok("bb".repeat(32));
        let download = Downloads(&digest);
        assert_eq!(
            rewrite(path, &php, None, "1.2.0", &download)
                .unwrap()
                .unwrap(),
            php.replace("1.0.0", "1.2.0")
                .replace("\"aa\"", &format!("\"{}\"", "bb".repeat(32)))
        );
        let error = rewrite(path, &php, Some("phpstan"), "2.3.6", &download).unwrap_err();
        assert!(error.to_string().contains("no archive phpstan"), "{error}");
    }

    #[test]
    fn outdated_reports_a_failed_lookup() {
        let found = outdated(
            "a/pins.json",
            PINS,
            "https://api.github.com",
            "https://rubygems.org",
            &|_: &str| Err(DxError::failure("HTTP 500")),
        );
        assert_eq!(found.errors.len(), 1);
    }

    #[test]
    fn listed_reads_json_pins_of_each_lang_json() {
        let scratch = dx_test_scratch::tempdir("pins_listed");
        let root = scratch.path();
        fs::create_dir_all(root.join("b")).unwrap();
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(
            root.join("b/lang.json"),
            r#"{"pins":["toolchain/pins.json","x/pins.bzl"]}"#,
        )
        .unwrap();
        fs::write(root.join("a/lang.json"), r#"{"pins":["pins.json"]}"#).unwrap();
        assert_eq!(listed(root), vec!["a/pins.json", "b/toolchain/pins.json"]);
    }

    #[test]
    fn listed_adds_the_quality_tools_when_the_workspace_has_them() {
        let scratch = dx_test_scratch::tempdir("pins_quality");
        let file = scratch.path().join(QUALITY_FILE);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "{}").unwrap();
        assert_eq!(listed(scratch.path()), vec![QUALITY_FILE]);
    }

    #[test]
    fn render_keeps_sorted_keys_and_a_trailing_newline() {
        assert_eq!(render(&parse(PINS)).unwrap(), PINS);
        let shuffled = r#"{"version":"1.0.0","cells":{"b":{"urls":[],"binary":"x"},"a":{}}}"#;
        let out = render(&parse(shuffled)).unwrap();
        assert!(out.ends_with("}\n"));
        assert!(out.find("\"a\"").unwrap() < out.find("\"b\"").unwrap());
        assert!(out.find("\"binary\"").unwrap() < out.find("\"urls\"").unwrap());
        assert!(out.find("\"cells\"").unwrap() < out.find("\"version\"").unwrap());
    }

    #[test]
    fn a_failed_download_fails_the_rewrite() {
        let download = |_: &str| Err(DxError::failure("HTTP 404"));
        drop(
            rewrite("a/pins.json", PINS, None, "1.2.0", &Downloads(&download))
                .expect_err("expected an error"),
        );
    }

    #[test]
    fn listed_skips_pins_that_leave_their_directory() {
        let scratch = dx_test_scratch::tempdir("pins_escape");
        let root = scratch.path();
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(
            root.join("a/lang.json"),
            r#"{"pins":["../x.json","/abs/x.json","ok/pins.json","./y.json"]}"#,
        )
        .unwrap();
        assert_eq!(listed(root), vec!["a/ok/pins.json"]);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn listed_skips_directories_whose_names_are_not_utf8() {
        let scratch = dx_test_scratch::tempdir("pins_bytes");
        let root = scratch.path();
        let odd = root.join(dx_test_scratch::non_utf8_name("bad", ""));
        fs::create_dir_all(&odd).unwrap();
        fs::write(odd.join("lang.json"), r#"{"pins":["pins.json"]}"#).unwrap();
        assert_eq!(listed(root), Vec::<String>::new());
    }

    #[test]
    fn outdated_follows_each_github_archive_that_names_its_version_in_the_tag() {
        let seen = RefCell::new(Vec::new());
        let fetch = |url: &str| {
            seen.borrow_mut().push(url.to_owned());
            fake(url)
        };
        let found = outdated(
            "a/pins.json",
            ARCHIVES,
            "https://api.github.com",
            "https://rubygems.org",
            &fetch,
        );
        let got: Vec<(&str, &str, &str)> = found
            .candidates
            .iter()
            .map(|cand| {
                (
                    cand.package.as_str(),
                    cand.current.as_str(),
                    cand.latest.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("a/pins.json#lib", "2.0.0", "2.1.0"),
                ("a/pins.json#lib_tool", "2.0.0", "2.1.0"),
            ]
        );
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "a/pins.json#odd");
        assert!(found.errors[0].reason.contains("does not start with \"v\""));
        assert_eq!(seen.borrow().len(), 2);
    }

    #[test]
    fn outdated_checks_cells_and_archives_of_one_file() {
        let both = PINS.replacen(
            "{\n",
            r#"{"archives":{"lib":{"sha256":"aa","urls":["https://github.com/Org/Lib/archive/refs/tags/lib-v2.0.0.tar.gz"],"version":"2.0.0"}},"#,
            1,
        );
        let found = outdated(
            "a/pins.json",
            &both,
            "https://api.github.com",
            "https://rubygems.org",
            &fake,
        );
        let packages: Vec<&str> = found
            .candidates
            .iter()
            .map(|cand| cand.package.as_str())
            .collect();
        assert_eq!(packages, vec!["a/pins.json", "a/pins.json#lib"]);
        assert_eq!(found.errors, []);
    }

    #[test]
    fn rewrite_moves_one_archive_and_leaves_the_others() {
        let download = |url: &str| {
            assert_eq!(
                url,
                "https://github.com/Org/Lib/archive/refs/tags/lib-v2.1.0.tar.gz"
            );
            Ok("bb".repeat(32))
        };
        let out = rewrite(
            "a/pins.json",
            ARCHIVES,
            Some("lib"),
            "2.1.0",
            &Downloads(&download),
        )
        .unwrap()
        .unwrap();
        let pins = parse(&out);
        let lib = &pins["archives"]["lib"];
        assert_eq!(lib["version"], "2.1.0");
        assert_eq!(lib["strip_prefix"], "lib-lib-v2.1.0");
        assert_eq!(lib["sha256"], "bb".repeat(32));
        assert_eq!(
            pins["archives"]["lib_tool"],
            parse(ARCHIVES)["archives"]["lib_tool"]
        );
        assert_eq!(
            rewrite(
                "a/pins.json",
                ARCHIVES,
                Some("lib"),
                "2.0.0",
                &Downloads(&download)
            )
            .unwrap(),
            None
        );
        drop(
            rewrite(
                "a/pins.json",
                ARCHIVES,
                Some("missing"),
                "2.1.0",
                &Downloads(&download),
            )
            .expect_err("expected an error"),
        );
        drop(
            rewrite(
                "a/pins.json",
                ARCHIVES,
                Some("unversioned"),
                "2.1.0",
                &Downloads(&download),
            )
            .expect_err("expected an error"),
        );
    }

    #[test]
    fn rewrite_moves_the_strip_prefix_of_cells() {
        let text = r#"{"cells":{"linux_x86_64":{"sha256":"aa","strip_prefix":"tool-1.0.0-linux","urls":["https://github.com/Org/Tool/releases/download/v1.0.0/tool-1.0.0-linux.tar.xz"]}},"version":"1.0.0"}"#;
        let out = rewrite(
            "a/pins.json",
            text,
            None,
            "1.2.0",
            &Downloads(&|_: &str| Ok("bb".repeat(32))),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            parse(&out)["cells"]["linux_x86_64"]["strip_prefix"],
            "tool-1.2.0-linux"
        );
    }

    #[test]
    fn split_names_the_file_and_the_archive() {
        assert_eq!(split("a/pins.json"), ("a/pins.json", None));
        assert_eq!(split("a/pins.json#lib"), ("a/pins.json", Some("lib")));
    }
}
