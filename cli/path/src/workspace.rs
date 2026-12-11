use super::{PathProblem, classify};
use alloc::fmt;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const LEAVES_WORKSPACE: &str = "path leaves the workspace";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkspaceRelativePath(String);

impl WorkspaceRelativePath {
    #[must_use]
    #[inline]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    #[inline]
    pub fn join_to_root(&self, root: &Path) -> PathBuf {
        root.join(&self.0)
    }

    #[inline]
    pub fn new(path: &str) -> Result<Self, PathProblem> {
        match classify(path) {
            Some(PathProblem::EmptyComponent) | None => {}
            Some(problem) => return Err(problem),
        }
        let canonical = path
            .split('/')
            .filter(|component| !component.is_empty())
            .collect::<Vec<&str>>()
            .join("/");
        Ok(Self(canonical))
    }
}

impl fmt::Display for WorkspaceRelativePath {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn leaves_workspace() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, LEAVES_WORKSPACE)
}

#[inline]
pub fn resolve_in_workspace(workspace: &Path, rel: &str) -> io::Result<PathBuf> {
    let root = fs::canonicalize(workspace)?;
    let target = fs::canonicalize(workspace.join(rel))?;
    if target.starts_with(&root) {
        Ok(target)
    } else {
        Err(leaves_workspace())
    }
}

#[inline]
pub fn resolve_target_in_workspace(workspace: &Path, rel: &str) -> io::Result<PathBuf> {
    let root = fs::canonicalize(workspace)?;
    #[cfg(windows)]
    if Path::new(rel).components().next_back() == Some(std::path::Component::ParentDir) {
        return Err(leaves_workspace());
    }
    let joined = workspace.join(rel);
    match fs::canonicalize(&joined) {
        Ok(target) => {
            return if target.starts_with(&root) {
                Ok(target)
            } else {
                Err(leaves_workspace())
            };
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    if fs::symlink_metadata(&joined).is_ok() {
        return Err(leaves_workspace());
    }
    let mut missing: Vec<OsString> = Vec::new();
    let mut cursor = joined.as_path();
    let existing = loop {
        if let Ok(canonical) = fs::canonicalize(cursor) {
            break canonical;
        }
        if fs::symlink_metadata(cursor).is_ok() {
            return Err(leaves_workspace());
        }
        match (cursor.file_name(), cursor.parent()) {
            (Some(name), Some(parent)) => {
                missing.push(name.to_owned());
                cursor = parent;
            }
            _ => return Err(leaves_workspace()),
        }
    };
    if !existing.starts_with(&root) {
        return Err(leaves_workspace());
    }
    #[cfg(windows)]
    if !missing.is_empty() && !existing.is_dir() {
        return Err(io::Error::from(io::ErrorKind::NotADirectory));
    }
    let mut resolved = existing;
    for name in missing.iter().rev() {
        resolved.push(name);
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind;

    #[cfg(unix)]
    fn link(target: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    #[cfg(windows)]
    fn link(target: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
        let target = target.as_ref();
        if target.is_dir() {
            std::os::windows::fs::symlink_dir(target, link)
        } else {
            std::os::windows::fs::symlink_file(target, link)
        }
    }

    #[test]
    fn resolve_in_workspace_reads_a_file_inside() {
        let dir = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        fs::create_dir_all(dir.path().join("apps")).unwrap();
        fs::write(dir.path().join("apps/target.lock"), "x").unwrap();
        let resolved = resolve_in_workspace(dir.path(), "apps/target.lock").unwrap();
        assert_eq!(fs::read_to_string(resolved).unwrap(), "x");
    }

    #[test]
    fn resolve_in_workspace_passes_not_found_through() {
        let dir = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        let error = resolve_in_workspace(dir.path(), "missing.lock").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::NotFound);
    }

    #[test]
    fn resolve_in_workspace_rejects_a_symlink_leaving_the_workspace() {
        let outer = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        let workspace = outer.path().join("ws");
        fs::create_dir_all(&workspace).unwrap();
        let outside = outer.path().join("target.lock");
        fs::write(&outside, "x").unwrap();
        link(&outside, workspace.join("target.lock")).unwrap();
        let error = resolve_in_workspace(&workspace, "target.lock").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
        assert!(error.to_string().contains(LEAVES_WORKSPACE), "{error}");
    }

    #[test]
    fn resolve_in_workspace_follows_a_symlink_inside_the_workspace() {
        let outer = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        let real = outer.path().join("real");
        fs::create_dir_all(real.join("locks")).unwrap();
        fs::write(real.join("locks/target.lock"), "x").unwrap();
        link(real.join("locks/target.lock"), real.join("target.lock")).unwrap();
        let linked = outer.path().join("linked");
        link(&real, &linked).unwrap();
        let resolved = resolve_in_workspace(&linked, "target.lock").unwrap();
        assert_eq!(fs::read_to_string(resolved).unwrap(), "x");
    }

    #[test]
    fn target_existing_inside_is_accepted() {
        let dir = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        fs::write(dir.path().join("target.lock"), "x").unwrap();
        let resolved = resolve_target_in_workspace(dir.path(), "target.lock").unwrap();
        assert_eq!(fs::read_to_string(resolved).unwrap(), "x");
    }

    #[test]
    fn target_existing_outside_is_rejected() {
        let outer = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        let workspace = outer.path().join("ws");
        fs::create_dir_all(&workspace).unwrap();
        fs::write(outer.path().join("target.lock"), "x").unwrap();
        let error = resolve_target_in_workspace(&workspace, "../target.lock").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn target_below_a_file_reports_the_io_error() {
        let dir = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        fs::write(dir.path().join("file"), "x").unwrap();
        let error = resolve_target_in_workspace(dir.path(), "file/target.lock").unwrap_err();
        assert_ne!(error.kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn target_in_a_link_loop_reports_the_io_error() {
        let dir = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        link(dir.path().join("b"), dir.path().join("a")).unwrap();
        link(dir.path().join("a"), dir.path().join("b")).unwrap();
        let error = resolve_target_in_workspace(dir.path(), "a").unwrap_err();
        assert_ne!(error.kind(), ErrorKind::NotFound);
        assert_ne!(error.kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn target_climbing_through_a_missing_parent_is_rejected() {
        let dir = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        let error =
            resolve_target_in_workspace(dir.path(), "missing/deeper/../target.lock").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn target_under_a_dangling_parent_link_is_rejected() {
        let dir = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        link(dir.path().join("nope"), dir.path().join("apps")).unwrap();
        let error = resolve_target_in_workspace(dir.path(), "apps/target.lock").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn target_ending_in_a_parent_component_is_rejected() {
        let dir = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        let error = resolve_target_in_workspace(dir.path(), "missing/..").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn target_missing_leaf_with_parent_inside_is_accepted() {
        let dir = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        fs::create_dir_all(dir.path().join("apps")).unwrap();
        let resolved = resolve_target_in_workspace(dir.path(), "apps/target.lock").unwrap();
        assert!(resolved.ends_with("apps/target.lock"));
    }

    #[test]
    fn target_dangling_leaf_link_is_rejected() {
        let outer = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        let workspace = outer.path().join("ws");
        fs::create_dir_all(&workspace).unwrap();
        link(outer.path().join("nope"), workspace.join("target.lock")).unwrap();
        let error = resolve_target_in_workspace(&workspace, "target.lock").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn target_under_a_parent_linking_outside_is_rejected() {
        let outer = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        let workspace = outer.path().join("ws");
        let outside = outer.path().join("out");
        fs::create_dir_all(&workspace).unwrap();
        fs::create_dir_all(&outside).unwrap();
        link(&outside, workspace.join("apps")).unwrap();
        let error = resolve_target_in_workspace(&workspace, "apps/target.lock").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn target_under_a_missing_parent_inside_is_accepted() {
        let dir = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        let resolved = resolve_target_in_workspace(dir.path(), "a/b/target.lock").unwrap();
        assert!(resolved.ends_with("a/b/target.lock"));
    }

    #[test]
    fn target_missing_root_is_not_found() {
        let dir = dx_test_scratch::scratch("dx-path-workspace-").unwrap();
        let error =
            resolve_target_in_workspace(&dir.path().join("gone"), "target.lock").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::NotFound);
    }

    #[test]
    fn canonical_spellings_drop_empty_components() {
        for (path, canonical) in [
            ("gen/out.rs", "gen/out.rs"),
            ("a", "a"),
            ("a/b/c", "a/b/c"),
            ("a//b", "a/b"),
            ("a///b//c", "a/b/c"),
            ("src/", "src"),
            (".hidden/x", ".hidden/x"),
            ("a..b", "a..b"),
            ("a.b/c", "a.b/c"),
            ("src/a:b", "src/a:b"),
            ("9:/x", "9:/x"),
            ("caf\u{e9}/na\u{ef}ve.rs", "caf\u{e9}/na\u{ef}ve.rs"),
            (
                "\u{65e5}\u{672c}\u{8a9e}/\u{30d5}\u{30a1}\u{30a4}\u{30eb}.rs",
                "\u{65e5}\u{672c}\u{8a9e}/\u{30d5}\u{30a1}\u{30a4}\u{30eb}.rs",
            ),
        ] {
            assert_eq!(
                WorkspaceRelativePath::new(path).expect("valid").as_str(),
                canonical,
                "path: {path:?}"
            );
        }
    }

    #[test]
    fn the_ladder_rejects_every_escaping_spelling() {
        for (path, problem) in [
            ("", PathProblem::Empty),
            ("/", PathProblem::Absolute),
            ("//server/share/gen", PathProblem::Absolute),
            (
                "C:/Windows/System32/drivers/etc/hosts",
                PathProblem::Absolute,
            ),
            ("C:", PathProblem::Absolute),
            ("C:relative", PathProblem::Absolute),
            ("c:/lowercase", PathProblem::Absolute),
            ("\\\\?\\C:\\gen", PathProblem::Backslash),
            ("gen\\out.rs", PathProblem::Backslash),
            ("gen/./out.rs", PathProblem::Dot),
            (".", PathProblem::Dot),
            ("gen/../out.rs", PathProblem::DotDot),
            ("..", PathProblem::DotDot),
            ("gen/\u{0}/out.rs", PathProblem::ControlCharacter),
            ("gen/\n/out.rs", PathProblem::ControlCharacter),
            ("gen/\u{7f}/out.rs", PathProblem::ControlCharacter),
            ("gen/\u{85}/out.rs", PathProblem::ControlCharacter),
        ] {
            assert_eq!(
                WorkspaceRelativePath::new(path),
                Err(problem),
                "path: {path:?}"
            );
        }
    }

    #[test]
    fn an_empty_component_never_hides_a_later_rung() {
        for (path, problem) in [
            ("a//./b", PathProblem::Dot),
            ("a//../b", PathProblem::DotDot),
            ("a//\u{0}/b", PathProblem::ControlCharacter),
            ("a//b\u{0}", PathProblem::ControlCharacter),
            ("a//\\b", PathProblem::Backslash),
        ] {
            assert_eq!(
                WorkspaceRelativePath::new(path),
                Err(problem),
                "path: {path:?}"
            );
        }
        assert_eq!(
            WorkspaceRelativePath::new("a//b").expect("valid").as_str(),
            "a/b",
            "an empty component alone is canonicalized away"
        );
    }

    #[test]
    fn a_windows_absolute_spelling_is_rejected_on_every_host() {
        for path in [
            "C:/gen/out.rs",
            "C:gen/out.rs",
            "\\\\?\\C:\\gen\\out.rs",
            "gen\\..\\out.rs",
            "\\\\server\\share\\gen\\out.rs",
        ] {
            assert!(
                WorkspaceRelativePath::new(path).is_err(),
                "path {path:?} must fail on every host"
            );
        }
    }

    #[test]
    fn joining_onto_a_root_never_leaves_it() {
        let root = Path::new("/workspace");
        let path = WorkspaceRelativePath::new("a//b/c.rs").expect("valid");
        assert_eq!(
            path.join_to_root(root),
            Path::new("/workspace/a/b/c.rs"),
            "canonical join"
        );
        assert_eq!(path.to_string(), "a/b/c.rs");
    }
}
