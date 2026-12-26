use super::ResolveError;
use super::rule_graph::broken_packages;
use dx_tool_sys::text::plain_stderr;
use std::path::Path;

const MARKER: &str = "no targets found beneath '";

#[inline]
#[must_use]
pub fn no_targets(stderr: &str, workspace: &Path) -> Option<ResolveError> {
    let path = empty_folders(stderr, workspace)
        .into_iter()
        .find(|path| !path.is_empty())?;
    Some(ResolveError::NoTargets {
        scope: format!("//{path}/..."),
        suggestions: suggest_packages(&path, workspace),
    })
}

pub(super) fn has_no_packages(stderr: &str, workspace: &Path) -> bool {
    empty_folders(stderr, workspace)
        .iter()
        .any(String::is_empty)
}

fn empty_folders(stderr: &str, workspace: &Path) -> Vec<String> {
    let broken = broken_packages(workspace, stderr.as_bytes());
    if broken.has_external {
        return Vec::new();
    }
    plain_stderr(stderr.as_bytes())
        .lines()
        .filter_map(|line| line.split_once(MARKER)?.1.split('\'').next())
        .filter(|folder| {
            !broken
                .main
                .iter()
                .any(|package| Path::new(package).starts_with(folder))
        })
        .map(str::to_owned)
        .collect()
}

fn suggest_packages(rel: &str, workspace: &Path) -> Vec<String> {
    use std::fs;
    let mut parent = Path::new(rel.trim_end_matches('/'));
    let mut missing = String::new();
    while !workspace.join(parent).is_dir() {
        missing = parent
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        match parent.parent() {
            Some(up) => parent = up,
            None => return Vec::new(),
        }
    }
    if missing.is_empty() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(workspace.join(parent)) else {
        return Vec::new();
    };
    let mut ranked = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let dir = entry.path();
        let has_build = dir.join("BUILD").is_file() || dir.join("BUILD.bazel").is_file();
        let distance = edit_distance(&missing, &name);
        if dir.is_dir() && has_build && distance <= 2 {
            ranked.push((distance, name));
        }
    }
    ranked.sort();
    ranked
        .into_iter()
        .take(3)
        .map(|(_, name)| {
            let base = parent.to_string_lossy();
            if base.is_empty() {
                format!("//{name}")
            } else {
                format!("//{base}/{name}")
            }
        })
        .collect()
}

fn edit_distance(source: &str, target: &str) -> usize {
    let b_chars: Vec<char> = target.chars().collect();
    let mut row: Vec<usize> = (0..=b_chars.len()).collect();
    for (i, ca) in source.chars().enumerate() {
        let mut previous = i;
        let mut left = i + 1;
        for (cell, cb) in row.iter_mut().skip(1).zip(&b_chars) {
            let held = *cell;
            left = (previous + usize::from(ca != *cb))
                .min(left + 1)
                .min(held + 1);
            *cell = left;
            previous = held;
        }
        if let Some(first) = row.first_mut() {
            *first = i + 1;
        }
    }
    row.last().copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::FakeQuery;
    use dx_test_scratch::write;

    #[test]
    fn edit_distance_counts_changed_characters() {
        for (source, target, want) in [
            ("", "", 0),
            ("", "abc", 3),
            ("abc", "", 3),
            ("abc", "abc", 0),
            ("pythn", "python", 1),
            ("kitten", "sitting", 3),
            ("\u{e6}b", "ab", 1),
        ] {
            assert_eq!(edit_distance(source, target), want, "{source} {target}");
        }
    }

    #[test]
    fn bazels_answer_names_the_folder_and_similar_packages() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-no-targets-");
        let workspace = scratch.path();
        write(workspace, "cli/worktree/BUILD.bazel", "").unwrap();
        write(workspace, "cli/plan/BUILD", "").unwrap();
        write(workspace, "cli/notes/file.txt", "x").unwrap();
        for (plain, want) in [
            (
                "Loading:\nERROR: no targets found beneath 'cli/worktre'\n",
                Some(("//cli/worktre/...", &["//cli/worktree"][..])),
            ),
            (
                "ERROR: Skipping '//cli/notes/...': no targets found beneath 'cli/notes'\n",
                Some(("//cli/notes/...", &[])),
            ),
            (
                "ERROR: no targets found beneath 'cli/zzzzzz'\n",
                Some(("//cli/zzzzzz/...", &[])),
            ),
            ("ERROR: no targets found beneath ''\n", None),
            (
                "ERROR: error loading package 'cli/notes': cannot load '//:no.bzl': no such file\nERROR: no targets found beneath 'cli/notes'\n",
                None,
            ),
            (
                "ERROR: error loading package 'cli/notes/deep': cannot load '//:no.bzl': no such file\nERROR: no targets found beneath 'cli/notes'\n",
                None,
            ),
            (
                "ERROR: error loading package 'cli/plan': cannot load '//:no.bzl': no such file\nERROR: no targets found beneath 'cli/notes'\n",
                Some(("//cli/notes/...", &[])),
            ),
            (
                "ERROR: error loading package 'cli/plan': cannot load '//:no.bzl': no such file\nERROR: no targets found beneath 'cli/plan'\nERROR: no targets found beneath 'cli/notes'\n",
                Some(("//cli/notes/...", &[])),
            ),
            (
                "ERROR: no such package '@@rules_go+//go': java.io.IOException: Failed to download repository @@rules_go+: download is disabled.\nERROR: error loading package 'cli/plan': no such package '@@rules_rs+//rs': java.io.IOException: Failed to download repository @@rules_rs+: download is disabled.\nERROR: Skipping '//cli/notes/...': no targets found beneath 'cli/notes'\n",
                None,
            ),
            ("ERROR: no such package 'cli/worktre'\n", None),
            ("", None),
        ] {
            let want = want.map(|(scope, suggestions)| ResolveError::NoTargets {
                scope: scope.to_owned(),
                suggestions: suggestions.iter().map(|&name| name.to_owned()).collect(),
            });
            for stderr in [plain.to_owned(), FakeQuery::coloured(plain)] {
                assert_eq!(no_targets(&stderr, workspace), want, "{stderr}");
            }
        }
    }
}
