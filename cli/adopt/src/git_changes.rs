use core::str::from_utf8;
use dx_error::DxError;
use dx_path::bazel_package::is_package_dir as is_bazel_package_dir;
use dx_path::state::LOCAL_DIR;
use dx_process_core::capture::{DEFAULT_TIMEOUT, git, run_captured};
use std::path::Path;

/// Branch names tried, in order, as the diff base.
pub const DEFAULT_BRANCH_CANDIDATES: [&str; 4] = ["origin/main", "main", "origin/master", "master"];

/// Kind of change git reports for a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    /// New file.
    Added,
    /// Copied file.
    Copied,
    /// Removed file.
    Deleted,
    /// Edited file.
    Modified,
    /// Renamed file.
    Renamed,
    /// File type changed.
    TypeChanged,
    /// Unmerged path.
    Unmerged,
}

/// One changed path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitChange {
    /// Source path for renames and copies.
    pub from: Option<String>,
    /// Kind of change.
    pub kind: ChangeKind,
    /// Path after the change.
    pub path: String,
}

fn change_kind_from_status(status: &str) -> Result<(ChangeKind, bool), DxError> {
    let kind = match status.as_bytes().first() {
        Some(&b'A') => ChangeKind::Added,
        Some(&b'C') => ChangeKind::Copied,
        Some(&b'D') => ChangeKind::Deleted,
        Some(&b'M') => ChangeKind::Modified,
        Some(&b'R') => ChangeKind::Renamed,
        Some(&b'T') => ChangeKind::TypeChanged,
        Some(&b'U') => ChangeKind::Unmerged,
        _ => {
            return Err(DxError::failure(format!(
                "git change status {status:?} is not supported"
            )));
        }
    };
    let renamed = matches!(kind, ChangeKind::Renamed | ChangeKind::Copied);
    Ok((kind, renamed))
}

/// Sorts changes by path and drops duplicates, keeping rename sources.
#[inline]
#[must_use]
pub fn dedupe_changes(changes: Vec<GitChange>) -> Vec<GitChange> {
    let mut sorted = changes;
    sorted.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| right.from.is_some().cmp(&left.from.is_some()))
            .then_with(|| left.from.cmp(&right.from))
    });
    sorted.dedup_by(|next, current| next.path == current.path);
    sorted
}

/// True when git ignores the generated `.dx/BUILD.bazel`.
#[inline]
#[must_use]
pub fn dx_config_git_ignored(root: &Path) -> bool {
    run_captured(
        git(root).args(["check-ignore", "-q", ".dx/BUILD.bazel"]),
        DEFAULT_TIMEOUT,
    )
    .is_ok_and(|output| output.success())
}

/// True when the path is the dx local state directory or inside it.
#[inline]
#[must_use]
pub fn is_dx_state(path: &str) -> bool {
    let dir = LOCAL_DIR;
    path == dir
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn is_package_dir(workspace: &Path, dir: &str) -> bool {
    let base = if dir.is_empty() {
        workspace.to_path_buf()
    } else {
        workspace.join(dir)
    };
    if !base.is_dir() {
        return false;
    }
    is_bazel_package_dir(&base)
}

/// Returns the Bazel pattern of the nearest package above a path.
#[inline]
#[must_use]
pub fn nearest_package_pattern(workspace: &Path, rel: &str) -> String {
    let mut dir = match rel.rsplit_once('/') {
        Some((parent, _)) => parent,
        None => "",
    };
    loop {
        if is_package_dir(workspace, dir) {
            if dir.is_empty() {
                return "//...".to_owned();
            }
            return format!("//{dir}/...");
        }
        if dir.is_empty() {
            return "//...".to_owned();
        }
        dir = match dir.rsplit_once('/') {
            Some((parent, _)) => parent,
            None => "",
        };
    }
}

/// Parses `git diff --name-status -z` output.
///
/// # Errors
/// Returns an error when the output is truncated, empty-fielded or not UTF-8.
#[inline]
pub fn parse_name_status_nul(output: &[u8]) -> Result<Vec<GitChange>, DxError> {
    let mut fields: Vec<&[u8]> = output.split(|byte| *byte == 0).collect();
    if fields.last().is_some_and(|field| field.is_empty()) {
        let _popped = fields.pop();
    }
    let mut changes = Vec::new();
    let mut index = 0;
    while index < fields.len() {
        let status = fields
            .get(index)
            .ok_or_else(|| DxError::failure("git change list ends before its status"))
            .and_then(|field| utf8_path(field))?;
        if status.is_empty() {
            return Err(DxError::failure(
                "git change list has an empty status field",
            ));
        }
        let (kind, renamed) = change_kind_from_status(&status)?;
        index = index.saturating_add(1);
        let first = fields
            .get(index)
            .ok_or_else(|| DxError::failure("git change list ends before its path"))
            .and_then(|field| utf8_path(field))?;
        if first.is_empty() {
            return Err(DxError::failure("git change list has an empty path"));
        }
        index = index.saturating_add(1);
        let (path, from) = if renamed {
            let second = fields
                .get(index)
                .ok_or_else(|| DxError::failure("git rename ends before its target path"))
                .and_then(|field| utf8_path(field))?;
            if second.is_empty() {
                return Err(DxError::failure("git rename has an empty target path"));
            }
            index = index.saturating_add(1);
            (second, Some(first))
        } else {
            (first, None)
        };
        changes.push(GitChange { from, kind, path });
    }
    Ok(changes)
}

fn utf8_path(bytes: &[u8]) -> Result<String, DxError> {
    from_utf8(bytes).map(ToOwned::to_owned).map_err(|error| {
        let lossy = String::from_utf8_lossy(bytes);
        DxError::failure(format!(
            "git path {lossy:?} is not UTF-8 ({error}): rename the file to a UTF-8 name"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::{
        ChangeKind, GitChange, dedupe_changes, is_dx_state, nearest_package_pattern,
        parse_name_status_nul,
    };
    use dx_test_scratch::scratch;
    use std::fs;

    #[test]
    fn change_selection_dedupes_and_falls_back_to_packages() {
        let scratch = scratch("dx-adopt-git-selection-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join("pkg")).expect("pkg");
        fs::write(root.join("pkg/BUILD.bazel"), "").expect("build");
        assert_eq!(nearest_package_pattern(&root, "pkg/gone.py"), "//pkg/...");
        assert_eq!(nearest_package_pattern(&root, "top.py"), "//...");
        assert_eq!(
            nearest_package_pattern(&root, "deep/nested/gone.py"),
            "//..."
        );
        let changes = vec![
            GitChange {
                from: None,
                kind: ChangeKind::Added,
                path: "pkg/b.py".to_owned(),
            },
            GitChange {
                from: Some("pkg/was.py".to_owned()),
                kind: ChangeKind::Renamed,
                path: "pkg/a.py".to_owned(),
            },
            GitChange {
                from: None,
                kind: ChangeKind::Modified,
                path: "pkg/a.py".to_owned(),
            },
        ];
        let deduped = dedupe_changes(changes);
        assert_eq!(deduped.len(), 2);
        assert_eq!(deduped[0].path, "pkg/a.py");
        assert_eq!(deduped[1].path, "pkg/b.py");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn dedupe_keeps_rename_source_in_either_order() {
        let modified = || GitChange {
            from: None,
            kind: ChangeKind::Modified,
            path: "pkg2/x.py".to_owned(),
        };
        let renamed = || GitChange {
            from: Some("pkg1/x.py".to_owned()),
            kind: ChangeKind::Renamed,
            path: "pkg2/x.py".to_owned(),
        };
        for input in [vec![modified(), renamed()], vec![renamed(), modified()]] {
            let deduped = dedupe_changes(input);
            assert_eq!(deduped.len(), 1);
            assert_eq!(deduped[0].from.as_deref(), Some("pkg1/x.py"));
            assert_eq!(deduped[0].kind, ChangeKind::Renamed);
        }
    }

    #[test]
    fn dx_state_matches_only_the_top_level_dx_directory() {
        assert!(!is_dx_state(".dx"));
        assert!(!is_dx_state(".dx/pins"));
        assert!(is_dx_state(".dx/local"));
        assert!(!is_dx_state(".dx/bazelrc"));
        assert!(!is_dx_state(".dx/BUILD.bazel"));
        assert!(!is_dx_state(".dx/config"));
        assert!(!is_dx_state(".dx/config/ruff/extra.toml"));
        assert!(is_dx_state(".dx/local/leases/process-groups/1-7.lock"));
        assert!(!is_dx_state(".dxfoo"));
        assert!(!is_dx_state("a/.dx/x"));
        assert!(!is_dx_state(""));
    }

    #[test]
    fn fallback_skips_build_directory_markers() {
        let scratch = scratch("dx-adopt-git-build-dir-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::write(root.join("BUILD.bazel"), "").expect("root build");
        fs::create_dir_all(root.join("web/BUILD")).expect("build dir");
        fs::create_dir_all(root.join("web/src")).expect("src dir");
        assert_eq!(nearest_package_pattern(&root, "web/src/gone.ts"), "//...");
        fs::write(root.join("web/BUILD.bazel"), "").expect("web build");
        assert_eq!(
            nearest_package_pattern(&root, "web/src/gone.ts"),
            "//web/..."
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn name_status_nul_keeps_verbatim_paths_and_rename_identities() {
        let output = b"M\x00pkg/a.py\x00A\x00pkg/space name.py\x00D\x00pkg/old.py\x00R100\x00pkg/was.py\x00pkg/now.py\x00";
        let changes = parse_name_status_nul(output).expect("parse");
        assert_eq!(changes.len(), 4);
        assert_eq!(changes[0].path, "pkg/a.py");
        assert_eq!(changes[0].kind, ChangeKind::Modified);
        assert_eq!(changes[0].from, None);
        assert_eq!(changes[1].path, "pkg/space name.py");
        assert_eq!(changes[1].kind, ChangeKind::Added);
        assert_eq!(changes[2].kind, ChangeKind::Deleted);
        assert_eq!(changes[3].path, "pkg/now.py");
        assert_eq!(changes[3].from.as_deref(), Some("pkg/was.py"));
        assert_eq!(changes[3].kind, ChangeKind::Renamed);
        assert_eq!(
            parse_name_status_nul(b"").expect("empty"),
            Vec::<GitChange>::new()
        );
    }

    #[test]
    fn name_status_nul_rejects_truncation_and_non_utf8() {
        drop(parse_name_status_nul(b"M\x00").unwrap_err());
        drop(parse_name_status_nul(b"R100\x00a\x00").unwrap_err());
        drop(parse_name_status_nul(b"Z\x00a\x00").unwrap_err());
        drop(parse_name_status_nul(b"M\x00\xff\x00").unwrap_err());
        drop(parse_name_status_nul(b"\x00a\x00").unwrap_err());
    }
}
