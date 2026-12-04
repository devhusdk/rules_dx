//! Renders unified diffs for file changes.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::fmt::Write as _;

const CONTEXT: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// How a file changes.
pub enum PatchKind {
    /// The file is created.
    Create,
    /// The file already exists and is modified.
    Modify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// One file change to render.
pub struct FilePatch<'src> {
    /// New file content.
    pub candidate: &'src str,
    /// Whether the file is created or modified.
    pub kind: PatchKind,
    /// Current file content.
    pub original: &'src str,
    /// Workspace-relative path.
    pub path: &'src str,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
/// Why a patch cannot be rendered.
pub enum DiffError {
    /// A create names original bytes.
    #[error("create {path:?} carries original bytes")]
    CreateWithOriginal {
        /// The offending path.
        path: String,
    },
    /// Two changes name the same path.
    #[error("duplicate path {path:?}")]
    DuplicatePath {
        /// The offending path.
        path: String,
    },
    /// A create has no content.
    #[error("cannot create empty {path:?}: a unified diff has no hunk for a file with no content")]
    EmptyCreate {
        /// The offending path.
        path: String,
    },
    /// The path is not a workspace-relative path.
    #[error("invalid path {path:?}: {reason}")]
    InvalidPath {
        /// The offending path.
        path: String,
        /// Why the path is rejected.
        reason: &'static str,
    },
    /// A modify leaves the content unchanged.
    #[error("no change for {path:?}: candidate is identical to original")]
    NoopPatch {
        /// The offending path.
        path: String,
    },
    /// The path holds a tab, carriage return, or line feed.
    #[error(
        "unrepresentable path {path:?}: paths with tab, carriage return, or line feed cannot be rendered"
    )]
    UnrepresentablePath {
        /// The offending path.
        path: String,
    },
}

fn check_path(path: &str) -> Result<(), DiffError> {
    if path.contains(['\t', '\r', '\n']) {
        return Err(DiffError::UnrepresentablePath {
            path: path.to_owned(),
        });
    }
    if let Some(reason) = dx_path::reject_reason(path) {
        return Err(DiffError::InvalidPath {
            path: path.to_owned(),
            reason,
        });
    }
    Ok(())
}

/// Renders the changes as one unified diff ordered by path.
///
/// # Errors
/// Returns the first change with an invalid, duplicate, empty or unchanged path.
#[inline]
pub fn render_patch(files: &[FilePatch<'_>]) -> Result<String, DiffError> {
    let mut ordered: Vec<&FilePatch<'_>> = files.iter().collect();
    ordered.sort_by(|left, right| left.path.as_bytes().cmp(right.path.as_bytes()));
    let mut previous: Option<&str> = None;
    for file in &ordered {
        check_path(file.path)?;
        if previous == Some(file.path) {
            return Err(DiffError::DuplicatePath {
                path: (*file.path).to_owned(),
            });
        }
        previous = Some(file.path);
        match file.kind {
            PatchKind::Create if !file.original.is_empty() => {
                return Err(DiffError::CreateWithOriginal {
                    path: file.path.to_owned(),
                });
            }
            PatchKind::Create if file.candidate.is_empty() => {
                return Err(DiffError::EmptyCreate {
                    path: file.path.to_owned(),
                });
            }
            PatchKind::Modify if file.original == file.candidate => {
                return Err(DiffError::NoopPatch {
                    path: file.path.to_owned(),
                });
            }
            PatchKind::Create | PatchKind::Modify => {}
        }
    }
    let mut out = String::new();
    for file in ordered {
        render_file(&mut out, file);
    }
    Ok(out)
}

fn render_file(out: &mut String, file: &FilePatch<'_>) {
    match file.kind {
        PatchKind::Modify => {
            out.push_str("--- a/");
            out.push_str(file.path);
            out.push('\n');
        }
        PatchKind::Create => {
            out.push_str("--- /dev/null\n");
        }
    }
    out.push_str("+++ b/");
    out.push_str(file.path);
    out.push('\n');
    let diff = similar::TextDiff::configure()
        .algorithm(similar::Algorithm::Myers)
        .diff_lines(file.original, file.candidate);
    let mut unified = diff.unified_diff();
    let _radius = unified.context_radius(CONTEXT);
    for hunk in unified.iter_hunks() {
        let ops = hunk.ops();
        let (Some(first), Some(last)) = (ops.first(), ops.last()) else {
            continue;
        };
        let old_start = first.old_range().start;
        let new_start = first.new_range().start;
        let old_len = last.old_range().end.saturating_sub(old_start);
        let new_len = last.new_range().end.saturating_sub(new_start);
        let old_head = if old_len == 0 {
            old_start
        } else {
            old_start.saturating_add(1)
        };
        let new_head = if new_len == 0 {
            new_start
        } else {
            new_start.saturating_add(1)
        };
        let _header = writeln!(
            out,
            "@@ -{old_head},{old_len} +{new_head},{new_len} @@"
        );
        for change in hunk.iter_changes() {
            let tag = match change.tag() {
                similar::ChangeTag::Equal => ' ',
                similar::ChangeTag::Delete => '-',
                similar::ChangeTag::Insert => '+',
            };
            out.push(tag);
            out.push_str(&change.to_string_lossy());
            if change.missing_newline() {
                out.push('\n');
                out.push_str("\\ No newline at end of file\n");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modify<'src>(path: &'src str, original: &'src str, candidate: &'src str) -> FilePatch<'src> {
        FilePatch {
            path,
            kind: PatchKind::Modify,
            original,
            candidate,
        }
    }

    #[test]
    fn empty_input_renders_no_bytes() {
        assert_eq!(render_patch(&[]).expect("empty"), "");
    }

    #[test]
    fn single_line_change() {
        let got = render_patch(&[modify("a.txt", "one\ntwo\n", "one\nTWO\n")]).expect("patch");
        assert_eq!(
            got,
            "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n one\n-two\n+TWO\n"
        );
    }

    #[test]
    fn create_uses_dev_null_header() {
        let patch = FilePatch {
            path: "new/f.txt",
            kind: PatchKind::Create,
            original: "",
            candidate: "hi\n",
        };
        let got = render_patch(&[patch]).expect("patch");
        assert_eq!(
            got,
            "--- /dev/null\n+++ b/new/f.txt\n@@ -0,0 +1,1 @@\n+hi\n"
        );
    }

    #[test]
    fn empty_create_is_rejected() {
        let patch = FilePatch {
            path: "empty/BUILD.bazel",
            kind: PatchKind::Create,
            original: "",
            candidate: "",
        };
        assert_eq!(
            render_patch(&[patch]).expect_err("must fail"),
            DiffError::EmptyCreate {
                path: "empty/BUILD.bazel".to_owned()
            }
        );
    }

    #[test]
    fn canonical_headers_always_carry_counts() {
        let got = render_patch(&[modify("a.txt", "a\n", "b\n")]).expect("patch");
        assert_eq!(got, "--- a/a.txt\n+++ b/a.txt\n@@ -1,1 +1,1 @@\n-a\n+b\n");
    }

    #[test]
    fn removed_final_newline_marks_new_only() {
        let got = render_patch(&[modify("a.txt", "one\n", "one")]).expect("patch");
        assert_eq!(
            got,
            "--- a/a.txt\n+++ b/a.txt\n@@ -1,1 +1,1 @@\n-one\n+one\n\\ No newline at end of file\n"
        );
    }

    #[test]
    fn files_sort_by_path_bytes() {
        let files = [modify("b.txt", "x\n", "y\n"), modify("a.txt", "x\n", "y\n")];
        let got = render_patch(&files).expect("patch");
        assert!(got.starts_with("--- a/a.txt\n"));
        assert!(got.contains("--- a/b.txt\n"));
    }

    #[test]
    fn unrepresentable_paths_fail() {
        for bad in ["a\tb", "a\rb", "a\nb"] {
            let err = render_patch(&[modify(bad, "x\n", "y\n")]).expect_err("must fail");
            assert_eq!(
                err,
                DiffError::UnrepresentablePath {
                    path: bad.to_owned()
                }
            );
        }
    }

    #[test]
    fn duplicate_paths_fail() {
        let files = [modify("a.txt", "x\n", "y\n"), modify("a.txt", "x\n", "z\n")];
        assert_eq!(
            render_patch(&files).expect_err("must fail"),
            DiffError::DuplicatePath {
                path: "a.txt".to_owned()
            }
        );
    }

    #[test]
    fn create_with_original_fails() {
        let patch = FilePatch {
            path: "n.txt",
            kind: PatchKind::Create,
            original: "x\n",
            candidate: "y\n",
        };
        assert_eq!(
            render_patch(&[patch]).expect_err("must fail"),
            DiffError::CreateWithOriginal {
                path: "n.txt".to_owned()
            }
        );
    }

    #[test]
    fn noop_modify_fails() {
        assert_eq!(
            render_patch(&[modify("a.txt", "x\n", "x\n")]).expect_err("must fail"),
            DiffError::NoopPatch {
                path: "a.txt".to_owned()
            }
        );
    }

    #[test]
    fn missing_final_newline_gets_marker() {
        let got = render_patch(&[modify("a.txt", "one\ntwo", "one\nTWO")]).expect("patch");
        assert_eq!(
            got,
            "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n one\n-two\n\\ No newline at end of file\n+TWO\n\\ No newline at end of file\n"
        );
    }

    #[test]
    fn added_final_newline_marks_old_only() {
        let got = render_patch(&[modify("a.txt", "one", "one\n")]).expect("patch");
        assert_eq!(
            got,
            "--- a/a.txt\n+++ b/a.txt\n@@ -1,1 +1,1 @@\n-one\n\\ No newline at end of file\n+one\n"
        );
    }

    #[test]
    fn distant_changes_split_hunks() {
        let old: String = (0..20_i32).fold(String::new(), |mut acc, index| {
            let _line = writeln!(acc, "line {index}");
            acc
        });
        let mut new = old.clone();
        new = new.replacen("line 1\n", "LINE 1\n", 1);
        new = new.replacen("line 18\n", "LINE 18\n", 1);
        let got = render_patch(&[modify("a.txt", &old, &new)]).expect("patch");
        assert_eq!(got.matches("@@ ").count(), 2_usize);
        assert!(got.contains("-line 1\n+LINE 1\n"));
        assert!(got.contains("-line 18\n+LINE 18\n"));
    }

    #[test]
    fn multibyte_lines_compare_by_bytes() {
        let got = render_patch(&[modify("a.txt", "h\u{e9}llo\n", "h\u{e9}llo!\n")]).expect("patch");
        assert!(got.contains("-h\u{e9}llo\n+h\u{e9}llo!\n"));
    }

    #[test]
    fn insertion_at_start_uses_zero_head() {
        let got = render_patch(&[modify("a.txt", "b\n", "a\nb\n")]).expect("patch");
        assert_eq!(got, "--- a/a.txt\n+++ b/a.txt\n@@ -1,1 +1,2 @@\n+a\n b\n");
    }

    #[test]
    fn deletion_renders_minus_only() {
        let got = render_patch(&[modify("a.txt", "a\nb\nc\n", "a\nc\n")]).expect("patch");
        assert_eq!(
            got,
            "--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,2 @@\n a\n-b\n c\n"
        );
    }

    #[test]
    fn full_deletion_renders_zero_new_head() {
        let got = render_patch(&[modify("a.txt", "a\nb\n", "")]).expect("patch");
        assert_eq!(got, "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +0,0 @@\n-a\n-b\n");
    }

    #[test]
    fn context_line_at_eof_gets_marker() {
        let got = render_patch(&[modify("a.txt", "a\nb\nc\nd", "a\nB\nc\nd")]).expect("patch");
        assert_eq!(
            got,
            "--- a/a.txt\n+++ b/a.txt\n@@ -1,4 +1,4 @@\n a\n-b\n+B\n c\n d\n\\ No newline at end of file\n"
        );
    }

    #[test]
    fn paths_outside_the_workspace_fail() {
        for bad in [
            "",
            "/etc/passwd",
            "C:/x",
            "C:x",
            "a\\b",
            "a/../b",
            "../b",
            "./a",
            "a/./b",
            "a//b",
            "a/",
            "a\0b",
            "a\u{7f}b",
        ] {
            let err = render_patch(&[modify(bad, "x\n", "y\n")]).expect_err(bad);
            assert!(
                matches!(&err, DiffError::InvalidPath { path, reason: _ } if path == bad),
                "{bad:?}: {err:?}"
            );
        }
    }

    #[test]
    fn invalid_path_message_names_the_reason() {
        let err = render_patch(&[modify("../x", "a\n", "b\n")]).expect_err("must fail");
        assert_eq!(
            err.to_string(),
            "invalid path \"../x\": path must have no '..' component"
        );
    }

    #[test]
    fn invalid_create_path_fails() {
        let patch = FilePatch {
            path: "/abs",
            kind: PatchKind::Create,
            original: "",
            candidate: "x\n",
        };
        assert!(matches!(
            render_patch(&[patch]),
            Err(DiffError::InvalidPath { path: _, reason: _ })
        ));
    }

    #[test]
    fn many_distinct_paths_render() {
        let paths: Vec<String> = (0..10_000_u32)
            .map(|index| format!("d/f{index}.txt"))
            .collect();
        let files: Vec<FilePatch<'_>> = paths
            .iter()
            .map(|name| modify(name, "a\n", "b\n"))
            .collect();
        let got = render_patch(&files).expect("patch");
        assert_eq!(got.matches("@@ ").count(), 10_000_usize);
    }

    #[test]
    fn duplicate_is_found_among_many_paths() {
        let paths: Vec<String> = (0..1000_u32)
            .map(|index| format!("f{index}.txt"))
            .collect();
        let mut files: Vec<FilePatch<'_>> = paths
            .iter()
            .map(|name| modify(name, "a\n", "b\n"))
            .collect();
        files.push(modify("f500.txt", "a\n", "c\n"));
        assert_eq!(
            render_patch(&files).expect_err("must fail"),
            DiffError::DuplicatePath {
                path: "f500.txt".to_owned()
            }
        );
    }

    #[test]
    fn crlf_lines_keep_their_carriage_return() {
        let got = render_patch(&[modify("a.txt", "a\r\nb\r\n", "a\r\nB\r\n")]).expect("patch");
        assert_eq!(
            got,
            "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n a\r\n-b\r\n+B\r\n"
        );
    }

    #[test]
    fn line_ending_only_change_is_a_change() {
        let got = render_patch(&[modify("a.txt", "a\n", "a\r\n")]).expect("patch");
        assert_eq!(got, "--- a/a.txt\n+++ b/a.txt\n@@ -1,1 +1,1 @@\n-a\n+a\r\n");
    }

    #[test]
    fn display_is_human_readable() {
        let unrepresentable = DiffError::UnrepresentablePath {
            path: "a\tb".to_owned(),
        };
        assert_eq!(
            unrepresentable.to_string(),
            "unrepresentable path \"a\\tb\": paths with tab, carriage return, or line feed cannot be rendered"
        );
        assert!(
            !unrepresentable
                .to_string()
                .contains("UnrepresentablePath {")
        );
        assert_eq!(
            DiffError::DuplicatePath {
                path: "a".to_owned()
            }
            .to_string(),
            "duplicate path \"a\""
        );
        assert_eq!(
            DiffError::CreateWithOriginal {
                path: "n".to_owned()
            }
            .to_string(),
            "create \"n\" carries original bytes"
        );
        assert_eq!(
            DiffError::EmptyCreate {
                path: "e".to_owned()
            }
            .to_string(),
            "cannot create empty \"e\": a unified diff has no hunk for a file with no content"
        );
        assert_eq!(
            DiffError::NoopPatch {
                path: "a".to_owned()
            }
            .to_string(),
            "no change for \"a\": candidate is identical to original"
        );
    }
}
