extern crate alloc;

pub mod proto_validate;
pub mod spelling;
pub mod uri;
pub mod verbatim;

pub use spelling::spell;
pub use spelling::{Spelling, manifest, msys, native, posix, posix_str};
pub use uri::{UriError, path_from_bytes, percent_decoded, uri, uri_to_path};
pub use verbatim::{verbatim, without_verbatim, without_verbatim_in, without_verbatim_str};

use dx_host::drive_prefix;
use idna_adapter as _;
use std::ffi::OsString;

pub const ARGV0_FLAG: &str = "--argv0";

#[must_use]
#[inline]
pub fn program_and_args(
    mut argv: impl Iterator<Item = OsString>,
) -> Option<(OsString, Vec<OsString>)> {
    let own = argv.next()?;
    let mut rest: Vec<OsString> = argv.collect();
    if rest.len() >= 2 && rest.first().is_some_and(|flag| flag == ARGV0_FLAG) {
        let named = rest.drain(..2).nth(1)?;
        return Some((named, rest));
    }
    Some((own, rest))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathProblem {
    Absolute,
    Backslash,
    ControlCharacter,
    Dot,
    DotDot,
    Empty,
    EmptyComponent,
}

impl PathProblem {
    #[must_use]
    #[inline]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Empty => "path must be non-empty",
            Self::Absolute => "path must be workspace-relative, not absolute",
            Self::Backslash => "path must use forward slashes",
            Self::Dot => "path must have no '.' component",
            Self::DotDot => "path must have no '..' component",
            Self::ControlCharacter => "path must have no control character",
            Self::EmptyComponent => "path must have no empty component",
        }
    }
}

#[must_use]
#[inline]
pub fn is_absolute(path: &str) -> bool {
    path.starts_with('/') || drive_prefix(path)
}

#[must_use]
#[inline]
pub fn drive_rooted(path: &str) -> bool {
    drive_prefix(path) && matches!(path.as_bytes().get(2), Some(b'/' | b'\\'))
}

#[must_use]
#[inline]
pub fn plain_relative(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && !rel.contains('\\')
        && !rel.contains(':')
        && rel
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

#[must_use]
#[inline]
pub fn join_relative(dir: &str, relative: &str) -> Option<String> {
    if relative.starts_with('/') {
        return None;
    }
    let mut parts = Vec::new();
    for part in dir.split('/').chain(relative.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                let _parent = parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

#[inline]
pub fn classify(path: &str) -> Option<PathProblem> {
    if path.is_empty() {
        return Some(PathProblem::Empty);
    }
    if is_absolute(path) {
        return Some(PathProblem::Absolute);
    }
    if path.contains('\\') {
        return Some(PathProblem::Backslash);
    }
    if path.split('/').any(|component| component == ".") {
        return Some(PathProblem::Dot);
    }
    if path.split('/').any(|component| component == "..") {
        return Some(PathProblem::DotDot);
    }
    if path.chars().any(char::is_control) {
        return Some(PathProblem::ControlCharacter);
    }
    if path.split('/').any(str::is_empty) {
        return Some(PathProblem::EmptyComponent);
    }
    None
}

#[inline]
pub fn reject_reason(path: &str) -> Option<&'static str> {
    classify(path).map(PathProblem::reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_path_joins_its_folder_and_never_leaves_the_root() {
        for (dir, relative, joined) in [
            ("a", "b.rs", Some("a/b.rs")),
            ("", "b.rs", Some("b.rs")),
            ("a/b", "./../c//d.rs", Some("a/c/d.rs")),
            ("a", "../b/..", Some("")),
            ("a", "", Some("a")),
            ("a", "..b/...", Some("a/..b/...")),
            ("a", "../../a/b.rs", None),
            ("", "..", None),
            ("a", "/b.rs", None),
        ] {
            assert_eq!(
                join_relative(dir, relative).as_deref(),
                joined,
                "{dir:?} {relative:?}"
            );
        }
    }

    #[test]
    fn valid_workspace_paths_pass() {
        for path in [
            "src/lib.rs",
            "a",
            "a/b/c",
            "a..b",
            "a.b/c",
            ".hidden/x",
            "src/a:b",
            "9:/x",
        ] {
            assert_eq!(classify(path), None, "path rejected: {path:?}");
        }
    }

    #[test]
    fn a_leading_drive_letter_is_absolute() {
        for path in [
            "C:/Windows/System32/drivers/etc/hosts",
            "C:relative",
            "c:/lowercase",
            "C:",
            "Z:/a/../../b",
        ] {
            assert_eq!(
                classify(path),
                Some(PathProblem::Absolute),
                "drive prefix accepted: {path:?}"
            );
            assert_eq!(
                reject_reason(path),
                Some("path must be workspace-relative, not absolute"),
                "path: {path:?}"
            );
        }
    }

    #[test]
    fn each_ladder_rung_classifies() {
        for (path, problem) in [
            ("", PathProblem::Empty),
            ("/absolute", PathProblem::Absolute),
            (
                "C:/Windows/System32/drivers/etc/hosts",
                PathProblem::Absolute,
            ),
            ("C:relative", PathProblem::Absolute),
            ("c:/lowercase", PathProblem::Absolute),
            ("C:", PathProblem::Absolute),
            ("back\\slash", PathProblem::Backslash),
            ("a/./b", PathProblem::Dot),
            (".", PathProblem::Dot),
            ("a/../b", PathProblem::DotDot),
            ("..", PathProblem::DotDot),
            ("a/\u{0}/b", PathProblem::ControlCharacter),
            ("a\u{85}b", PathProblem::ControlCharacter),
            ("a//b", PathProblem::EmptyComponent),
            ("trailing/", PathProblem::EmptyComponent),
        ] {
            assert_eq!(classify(path), Some(problem), "path: {path:?}");
        }
    }

    #[test]
    fn first_problem_in_ladder_order_wins() {
        assert_eq!(classify("/a//b"), Some(PathProblem::Absolute));
        assert_eq!(classify("C:\\a"), Some(PathProblem::Absolute));
        assert_eq!(classify("a\\//b"), Some(PathProblem::Backslash));
        assert_eq!(classify("a/./../b"), Some(PathProblem::Dot));
        assert_eq!(classify("a//./b"), Some(PathProblem::Dot));
        assert_eq!(classify("a//../b"), Some(PathProblem::DotDot));
        assert_eq!(classify("a//\u{0}/b"), Some(PathProblem::ControlCharacter));
        assert_eq!(
            classify("a//b\u{0}"),
            Some(PathProblem::ControlCharacter),
            "an empty component is the least structural rung"
        );
    }

    #[test]
    fn drive_rooted_is_the_prefix_and_a_separator() {
        for path in ["C:/a", "c:/lowercase", "Z:/a", "C:\\a"] {
            assert!(drive_rooted(path), "drive rooted missed: {path:?}");
        }
        for path in [
            "C:",
            "C:notes",
            "C:notes/notes.md",
            "a:b/c",
            "/C:/a",
            "src/a:b",
            "",
        ] {
            assert!(!drive_rooted(path), "drive rooted accepted: {path:?}");
        }
    }

    #[test]
    fn is_absolute_agrees_with_the_ladder() {
        for path in [
            "/absolute",
            "C:/Windows/System32/drivers/etc/hosts",
            "C:relative",
            "c:/lowercase",
            "C:",
            "",
            "src/lib.rs",
            "src/a:b",
            "a:b/c",
            "back\\slash",
            "a//b",
            "a/./b",
            "a/../b",
        ] {
            assert_eq!(
                is_absolute(path),
                classify(path) == Some(PathProblem::Absolute),
                "path: {path:?}"
            );
        }
        assert!(is_absolute("/"));
        assert!(is_absolute("C:"));
        assert!(!is_absolute("src/lib.rs"));
    }

    #[test]
    fn canonical_reasons_are_pinned() {
        for (problem, reason) in [
            (PathProblem::Empty, "path must be non-empty"),
            (
                PathProblem::Absolute,
                "path must be workspace-relative, not absolute",
            ),
            (PathProblem::Backslash, "path must use forward slashes"),
            (PathProblem::Dot, "path must have no '.' component"),
            (PathProblem::DotDot, "path must have no '..' component"),
            (
                PathProblem::ControlCharacter,
                "path must have no control character",
            ),
            (
                PathProblem::EmptyComponent,
                "path must have no empty component",
            ),
        ] {
            assert_eq!(problem.reason(), reason, "rung: {problem:?}");
        }
    }

    #[test]
    fn reject_reason_maps_ladder_in_order() {
        for (path, reason) in [
            ("", "path must be non-empty"),
            ("/absolute", "path must be workspace-relative, not absolute"),
            ("back\\slash", "path must use forward slashes"),
            ("a/./b", "path must have no '.' component"),
            ("a/../b", "path must have no '..' component"),
            ("a//b", "path must have no empty component"),
        ] {
            assert_eq!(reject_reason(path), Some(reason), "path: {path:?}");
        }
        assert_eq!(reject_reason("src/lib.rs"), None);
        assert_eq!(
            reject_reason("/a//b"),
            Some("path must be workspace-relative, not absolute")
        );
        assert_eq!(
            reject_reason("a/./../b"),
            Some("path must have no '.' component")
        );
        assert_eq!(
            reject_reason("a/\u{0}/b"),
            Some("path must have no control character")
        );
    }
}
