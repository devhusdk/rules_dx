use dx_error::DxError;

use super::{Fetch, Findings, Latest, compare_declared, semver_cmp};
use alloc::collections::BTreeSet;
use core::ops::Range;
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Default base.
pub const DEFAULT_BASE: &str = "https://hackage.haskell.org";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Depend {
    pub bound: Range<usize>,
    pub name: String,
}

/// Outdated.
#[inline]
pub fn outdated(
    set: &str,
    cabal_files: &[String],
    freezes: &[String],
    only: &[String],
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let declared: BTreeSet<String> = cabal_files
        .iter()
        .flat_map(|text| build_depends(text))
        .map(|depend| depend.name)
        .collect();
    let pinned = freezes
        .iter()
        .flat_map(|text| frozen(text))
        .filter(|entry| declared.contains(&entry.0));
    compare_declared(set, pinned, only, semver_cmp, |name| {
        let url = format!("{base}/package/{name}/preferred");
        let latest = fetch.get(&url).and_then(|body| newest(&body))?;
        Ok(Some(Latest {
            version: latest,
            published: None,
            prerelease: false,
            repo: None,
        }))
    })
}

fn frozen(text: &str) -> Vec<(String, String)> {
    let mut constraints = String::new();
    let mut inside = false;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("constraints:") {
            inside = true;
            constraints.push_str(rest);
        } else if inside && line.starts_with([' ', '\t']) {
            constraints.push_str(line);
        } else {
            inside = false;
        }
    }
    constraints
        .split(',')
        .filter_map(|entry| {
            let trimmed_entry = entry.trim();
            let (name, version) = trimmed_entry.strip_prefix("any.")?.split_once("==")?;
            Some((name.trim().to_owned(), version.trim().to_owned()))
        })
        .collect()
}

fn newest(body: &str) -> Result<String, DxError> {
    let json: Value =
        serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))?;
    json.get("normal-version")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|version| version.as_str())
        .max_by(|first, second| semver_cmp(first, second))
        .map(str::to_owned)
        .ok_or_else(|| DxError::failure("no preferred version"))
}

pub(crate) fn build_depends(text: &str) -> Vec<Depend> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    let mut field_indent: Option<usize> = None;
    let mut entry: Option<(usize, usize)> = None;
    let mut finish = |pending: &mut Option<(usize, usize)>| {
        if let Some((start, end)) = pending.take()
            && let Some(depend) = parse_entry(text, start, end)
        {
            out.push(depend);
        }
    };
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let trimmed = body.trim_start();
        let indent = body.len().saturating_sub(trimmed.len());
        let content = if let Some(cut) = comment_start(body) {
            body.get(..cut).unwrap_or(body)
        } else {
            body
        };
        let continues = field_indent.is_some_and(|field| indent > field)
            || trimmed.is_empty()
            || trimmed.starts_with("--");
        let mut from = 0usize;
        if !continues {
            finish(&mut entry);
            field_indent = None;
            let lower = trimmed.to_ascii_lowercase();
            if lower.starts_with("build-depends:") {
                field_indent = Some(indent);
                from = indent.saturating_add("build-depends:".len());
            } else {
                offset = offset.saturating_add(line.len());
                continue;
            }
        }
        if field_indent.is_some() {
            let mut start = from;
            for (at, ch) in content
                .char_indices()
                .filter(|candidate| candidate.0 >= from)
            {
                if ch == ',' {
                    extend(
                        text,
                        &mut entry,
                        offset.saturating_add(start),
                        offset.saturating_add(at),
                    );
                    finish(&mut entry);
                    start = at.saturating_add(1);
                }
            }
            extend(
                text,
                &mut entry,
                offset.saturating_add(start),
                offset.saturating_add(content.len()),
            );
        }
        offset = offset.saturating_add(line.len());
    }
    finish(&mut entry);
    out
}

fn comment_start(line: &str) -> Option<usize> {
    let mut at = 0;
    while let Some(found) = line.get(at..).and_then(|rest| rest.find("--")) {
        let cut = at.saturating_add(found);
        if cut == 0
            || line
                .get(..cut)
                .is_some_and(|head| head.ends_with(char::is_whitespace))
        {
            return Some(cut);
        }
        at = cut.saturating_add(2);
    }
    None
}

fn extend(text: &str, entry: &mut Option<(usize, usize)>, start: usize, end: usize) {
    if entry.is_none()
        && start < end
        && text
            .get(start..end)
            .is_some_and(|piece| !piece.trim().is_empty())
    {
        *entry = Some((start, end));
    }
}

fn parse_entry(text: &str, start: usize, end: usize) -> Option<Depend> {
    let piece = text.get(start..end)?;
    let lead = piece.len().saturating_sub(piece.trim_start().len());
    let trimmed_piece = piece.trim();
    let name_end = trimmed_piece
        .find(|ch: char| ch.is_whitespace() || matches!(ch, '<' | '>' | '=' | '^' | '!'))
        .unwrap_or(trimmed_piece.len());
    let name = trimmed_piece.get(..name_end)?;
    if name.is_empty()
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | ':'))
    {
        return None;
    }
    let rest = trimmed_piece.get(name_end..)?;
    let gap = rest.len().saturating_sub(rest.trim_start().len());
    let bound_start = start
        .saturating_add(lead)
        .saturating_add(name_end)
        .saturating_add(gap);
    Some(Depend {
        name: name.to_owned(),
        bound: bound_start..bound_start.saturating_add(rest.trim().len()),
    })
}

#[must_use]
/// Cabal files.
#[inline]
pub fn cabal_files(workspace: &Path, projects: &[String]) -> Vec<String> {
    let mut files = Vec::new();
    for project in projects {
        let dir = project.rsplit_once('/').map_or("", |(dir, _)| dir);
        let Ok(entries) = fs::read_dir(workspace.join(dir)) else {
            continue;
        };
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if Path::new(&file)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("cabal"))
            {
                files.push(if dir.is_empty() {
                    file
                } else {
                    format!("{dir}/{file}")
                });
            }
        }
    }
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Candidate;
    use crate::discover::LookupError;
    use dx_ecosystems::Ecosystem;

    const CABAL: &str = "name: demo\nlibrary\n  build-depends: base, safe ==0.3.21, split ==0.2.5\n  -- note, ignored\n  default-language: Haskell2010\n";
    const FREEZE: &str = "constraints: any.base ==4.20.2.0,\n             any.safe ==0.3.21,\n             any.split ==0.2.5,\n             any.text ==2.1.2\nindex-state: hackage.haskell.org 2026-09-30T23:43:34Z\n";

    fn preferred(url: &str) -> Result<String, DxError> {
        let name = url
            .strip_prefix("https://hackage.haskell.org/package/")
            .and_then(|rest| rest.strip_suffix("/preferred"))
            .unwrap_or(url);
        Ok(match name {
            "safe" => {
                r#"{"normal-version":["0.3.21","0.3.22","0.3.9"],"deprecated-version":["0.4.0"]}"#
            }
            "split" => r#"{"normal-version":["0.2.5"],"deprecated-version":[]}"#,
            "base" => r#"{"normal-version":["4.20.2.0","4.9.0.0"]}"#,
            _ => return Err(DxError::failure(format!("unexpected lookup {name}"))),
        }
        .to_owned())
    }

    #[test]
    fn lists_declared_packages_behind_the_newest_normal_version() {
        let found = outdated(
            "hs",
            &[CABAL.to_owned()],
            &[FREEZE.to_owned()],
            &[],
            DEFAULT_BASE,
            &preferred,
        );
        let listed: Vec<_> = found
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
        assert_eq!(listed, [("safe", "0.3.21", "0.3.22")]);
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }

    #[test]
    fn newest_pads_short_versions_and_ranks_a_prerelease_below_its_release() {
        let pick = |body: &str| newest(body).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(pick(r#"{"normal-version":["1.2.0","1.2"]}"#), "1.2");
        assert_eq!(pick(r#"{"normal-version":["1.2","1.2.0"]}"#), "1.2.0");
        assert_eq!(pick(r#"{"normal-version":["1.3.0","1.3.0-rc1"]}"#), "1.3.0");
    }

    #[test]
    fn a_failed_lookup_is_an_error_not_a_candidate() {
        let fail = |_: &str| Err(DxError::failure("offline"));
        let found = outdated(
            "hs",
            &[CABAL.to_owned()],
            &[FREEZE.to_owned()],
            &["safe".to_owned()],
            DEFAULT_BASE,
            &fail,
        );
        assert_eq!(found.candidates, Vec::<Candidate>::new());
        assert_eq!(found.errors.len(), 1);
    }

    #[test]
    fn build_depends_reads_leading_comma_lists_and_bounds() {
        let text = "library\n  build-depends:\n      base >=4 && <5\n    , aeson ^>=2.2 -- json\n    , text\nexecutable x\n  build-depends: containers ==0.6.*\n";
        let depends = build_depends(text);
        let seen: Vec<_> = depends
            .iter()
            .map(|digit| {
                (
                    digit.name.as_str(),
                    text.get(digit.bound.clone()).unwrap_or("<out of range>"),
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("base", ">=4 && <5"),
                ("aeson", "^>=2.2"),
                ("text", ""),
                ("containers", "==0.6.*")
            ]
        );
    }

    #[test]
    fn cabal_files_lists_the_packages_next_to_each_project_sorted() {
        let dir = dx_test_scratch::scratch("cabal_files").unwrap();
        let root = dir.path();
        let project = Ecosystem::Cabal.manifest_name();
        let nested = format!("sub/{project}");
        for (path, text) in [
            (project, "packages: .\n"),
            ("zeta.cabal", ""),
            ("alpha.CABAL", ""),
            ("README.md", ""),
            (nested.as_str(), "packages: .\n"),
            ("sub/beta.cabal", ""),
        ] {
            dx_test_scratch::write(root, path, text).unwrap();
        }
        let projects = [project.to_owned(), nested];
        assert_eq!(
            cabal_files(root, &projects),
            vec!["alpha.CABAL", "sub/beta.cabal", "zeta.cabal"]
        );
    }
}
