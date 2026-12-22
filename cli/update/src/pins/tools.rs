use super::version_of;
use crate::discover::{Fetch, pypi};
use crate::edit::request::plans::JsonScan;
use dx_error::DxError;
use serde_json::{Map, Value};

const VERSION: &str = "{version}";

pub(super) enum Release<'page> {
    GitHub {
        repo: &'page str,
        tag_prefix: &'page str,
    },
    PyPi {
        project: &'page str,
    },
}

struct Wheel<'tool> {
    filename: String,
    platform: &'tool str,
    url: String,
}

pub(super) fn entries(pins: &Value) -> Option<&Map<String, Value>> {
    pins.get("tools").and_then(Value::as_object)
}

pub(super) fn release(tool: &Value) -> Option<Release<'_>> {
    let page = tool.get("release_page").and_then(Value::as_str)?;
    if let Some(rest) = page.strip_prefix("https://pypi.org/project/") {
        let project = rest.strip_suffix('/')?.strip_suffix(VERSION)?;
        return Some(Release::PyPi {
            project: project.strip_suffix('/')?,
        });
    }
    let (repo, tag_prefix) = page
        .strip_prefix("https://github.com/")?
        .strip_suffix(VERSION)?
        .split_once("/releases/tag/")?;
    Some(Release::GitHub { repo, tag_prefix })
}

pub(super) fn rewrite(
    text: &str,
    tools: &Map<String, Value>,
    name: Option<&str>,
    latest: &str,
    fetch: &dyn Fetch,
) -> Result<Option<String>, DxError> {
    let found = name.ok_or_else(|| {
        DxError::failure("pins.json holds several tools; name one as pins:<path>#<tool>")
    })?;
    let tool = tools
        .get(found)
        .ok_or_else(|| DxError::failure(format!("pins.json has no tool {found}")))?;
    if version_of(tool)? == latest {
        return Ok(None);
    }
    let mut out = replace(text, &format!("tools/{found}/version"), latest)?;
    if let Some(Release::PyPi { project }) = release(tool) {
        for wheel in wheels(tool, project, latest, fetch)? {
            let cell = format!("tools/{found}/cells/{}", wheel.platform);
            out = replace(&out, &format!("{cell}/asset"), &wheel.filename)?;
            out = replace(&out, &format!("{cell}/pypi/filename"), &wheel.filename)?;
            out = replace(&out, &format!("{cell}/url"), &wheel.url)?;
        }
    }
    Ok(Some(out))
}

fn wheels<'tool>(
    tool: &'tool Value,
    project: &str,
    latest: &str,
    fetch: &dyn Fetch,
) -> Result<Vec<Wheel<'tool>>, DxError> {
    let page = format!("{}/{project}/{latest}/json", pypi::DEFAULT_BASE);
    let listing: Value = serde_json::from_str(&fetch.get(&page)?)
        .map_err(|error| DxError::failure(format!("{page}: {error}")))?;
    let files = listing.get("urls").and_then(Value::as_array);
    let cells = tool.get("cells").and_then(Value::as_object);
    cells
        .into_iter()
        .flatten()
        .map(|(platform, cell)| {
            let wanted = cell
                .pointer("/pypi/filename")
                .and_then(Value::as_str)
                .ok_or_else(|| DxError::failure(format!("{platform} names no PyPI file")))?
                .replace(VERSION, latest);
            let (dir, filename) = files
                .into_iter()
                .flatten()
                .filter_map(|file| file.get("url")?.as_str()?.rsplit_once('/'))
                .find(|&(_, filename)| name_parts(filename) == name_parts(&wanted))
                .ok_or_else(|| {
                    DxError::failure(format!("{project} {latest} has no file {wanted} on PyPI"))
                })?;
            let template = filename.replace(latest, VERSION);
            Ok(Wheel {
                platform,
                url: format!("{dir}/{template}"),
                filename: template,
            })
        })
        .collect()
}

fn name_parts(filename: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = filename.split(['-', '.']).collect();
    parts.sort_unstable();
    parts
}

fn replace(text: &str, path: &str, value: &str) -> Result<String, DxError> {
    let missing = || DxError::failure(format!("pins.json has no {path}"));
    let mut scan = JsonScan { at: 0, text };
    for key in path.split('/') {
        let members = scan.members().ok().ok_or_else(missing)?;
        scan.at = members
            .iter()
            .find(|member| member.0 == key)
            .ok_or_else(missing)?
            .1;
    }
    let before = text.get(..scan.at).ok_or_else(missing)?;
    scan.skip_value().ok().ok_or_else(missing)?;
    let after = text.get(scan.at..).ok_or_else(missing)?;
    Ok(format!("{before}{}{after}", Value::from(value)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Findings;
    use crate::pins;

    const PINS: &str = r#"{
  "tools": {
    "zlint": {
      "version": "1.0.0",
      "release_page": "https://github.com/Org/Zlint/releases/tag/zlint-v{version}",
      "cells": {
        "linux_x86_64": {
          "url": "https://github.com/Org/Zlint/releases/download/zlint-v{version}/zlint-{version}.tar.gz"
        }
      }
    },
    "alint": {
      "version": "1.0.0",
      "release_page": "https://pypi.org/project/a-lint/{version}/",
      "cells": {
        "macos_arm64": {
          "asset": "a_lint-{version}-macos.whl",
          "url": "https://files.pythonhosted.org/packages/11/22/33/a_lint-{version}-macos.whl",
          "pypi": {
            "project": "a-lint",
            "filename": "a_lint-{version}-macos.whl"
          }
        },
        "linux_x86_64": {
          "asset": "a_lint-{version}-linux_2_17.linux2014.whl",
          "url": "https://files.pythonhosted.org/packages/44/55/66/a_lint-{version}-linux_2_17.linux2014.whl",
          "pypi": {
            "project": "a-lint",
            "filename": "a_lint-{version}-linux_2_17.linux2014.whl"
          }
        }
      }
    },
    "frozen": {
      "version": "2025",
      "release_page": "https://example.com/frozen/",
      "cells": {}
    }
  }
}
"#;

    fn upstream(url: &str) -> Result<String, DxError> {
        match url {
            "https://api.github.com/repos/Org/Zlint/releases/latest" => {
                Ok(r#"{"tag_name":"zlint-v1.2.0","published_at":"2026-01-01T00:00:00Z"}"#.to_owned())
            }
            "https://pypi.org/pypi/a-lint/json" => {
                Ok(r#"{"releases":{"1.0.0":[{}],"1.3.0":[{"upload_time_iso_8601":"2026-01-01T00:00:00Z"}],"2.0.0rc1":[{}]}}"#.to_owned())
            }
            "https://pypi.org/pypi/a-lint/1.3.0/json" => Ok(r#"{"urls":[
                {"url":"https://files.pythonhosted.org/packages/77/88/99/a_lint-1.3.0-linux2014.linux_2_17.whl"},
                {"url":"https://files.pythonhosted.org/packages/aa/bb/cc/a_lint-1.3.0-macos.whl"}
            ]}"#
            .to_owned()),
            "https://pypi.org/pypi/a-lint/1.4.0/json" => Ok(r#"{"urls":[
                {"url":"https://files.pythonhosted.org/packages/77/88/99/a_lint-1.4.0-linux2014.linux_2_17.whl"}
            ]}"#
            .to_owned()),
            other => Err(DxError::failure(format!("unexpected {other}"))),
        }
    }

    fn outdated(fetch: &dyn Fetch) -> Findings {
        pins::outdated(
            pins::QUALITY_FILE,
            PINS,
            "https://api.github.com",
            "https://rubygems.org",
            fetch,
        )
    }

    fn rewrite(tool: Option<&str>, latest: &str) -> Result<Option<String>, DxError> {
        pins::rewrite(pins::QUALITY_FILE, PINS, tool, latest, &upstream)
            .map(|moved| moved.map(|rewritten| rewritten.text))
    }

    #[test]
    fn outdated_follows_the_release_page_of_each_tool() {
        let found = outdated(&upstream);
        let mut got: Vec<(&str, &str, &str)> = found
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
        got.sort_unstable();
        assert_eq!(
            got,
            [
                ("core/quality/artifacts/pins.json#alint", "1.0.0", "1.3.0"),
                ("core/quality/artifacts/pins.json#zlint", "1.0.0", "1.2.0"),
            ]
        );
        assert_eq!(found.errors, []);
        assert_eq!(found.unknown.len(), 1);
        assert_eq!(
            found.unknown[0].package,
            "core/quality/artifacts/pins.json#frozen"
        );
    }

    #[test]
    fn outdated_reports_each_failed_lookup() {
        let found = outdated(&|_: &str| Err(DxError::failure("HTTP 500")));
        assert_eq!(found.candidates, []);
        assert_eq!(found.errors.len(), 2);
    }

    #[test]
    fn rewrite_moves_the_version_of_one_github_tool() {
        assert_eq!(
            rewrite(Some("zlint"), "1.2.0").unwrap().unwrap(),
            PINS.replacen("\"1.0.0\"", "\"1.2.0\"", 1)
        );
    }

    #[test]
    fn rewrite_takes_the_files_of_a_pypi_tool_from_its_new_release() {
        let (before, after) = PINS.split_once("\"alint\"").unwrap();
        let moved = after
            .replace("1.0.0", "1.3.0")
            .replace("44/55/66", "77/88/99")
            .replace("linux_2_17.linux2014", "linux2014.linux_2_17")
            .replace("11/22/33", "aa/bb/cc");
        assert_eq!(
            rewrite(Some("alint"), "1.3.0").unwrap().unwrap(),
            format!("{before}\"alint\"{moved}")
        );
    }

    #[test]
    fn rewrite_to_the_same_version_changes_nothing() {
        assert_eq!(rewrite(Some("alint"), "1.0.0").unwrap(), None);
    }

    #[test]
    fn rewrite_names_what_it_cannot_find() {
        let reason = |tool, latest| {
            rewrite(tool, latest)
                .expect_err("expected an error")
                .to_string()
        };
        assert!(reason(None, "1.2.0").contains("#<tool>"));
        assert!(reason(Some("missing"), "1.2.0").contains("missing"));
        assert!(reason(Some("alint"), "1.4.0").contains("a_lint-1.4.0-macos.whl"));
    }
}
