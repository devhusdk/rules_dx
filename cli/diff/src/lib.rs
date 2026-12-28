use core::fmt::Write as _;
use core::ops::Range;

const CONTEXT: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchKind {
    Create,
    Modify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilePatch<'src> {
    pub candidate: &'src str,
    pub kind: PatchKind,
    pub original: &'src str,
    pub path: &'src str,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiffError {
    #[error("create {path:?} carries original bytes")]
    CreateWithOriginal { path: String },
    #[error("duplicate path {path:?}")]
    DuplicatePath { path: String },
    #[error("cannot create empty {path:?}: a unified diff has no hunk for a file with no content")]
    EmptyCreate { path: String },
    #[error("invalid path {path:?}: {reason}")]
    InvalidPath { path: String, reason: &'static str },
    #[error("no change for {path:?}: candidate is identical to original")]
    NoopPatch { path: String },
    #[error(
        "unrepresentable path {path:?}: paths with tab, carriage return, or line feed cannot be rendered"
    )]
    UnrepresentablePath { path: String },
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

fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn line_diff<'text>(
    old: &'text [&'text str],
    new: &'text [&'text str],
) -> similar::TextDiff<'text, 'text, str> {
    similar::TextDiff::configure()
        .algorithm(similar::Algorithm::Myers)
        .diff_slices(old, new)
}

#[must_use]
#[inline]
pub fn line_edits(original: &str, candidate: &str) -> Vec<(u64, u64, String)> {
    let old = lines(original);
    let new = lines(candidate);
    let diff = line_diff(&old, &new);
    let offset = |line: usize| {
        old.iter()
            .take(line)
            .map(|text| text.len() as u64)
            .sum::<u64>()
    };
    let text = |lines: Range<usize>| new.get(lines).unwrap_or(&[]).concat();
    let mut edits = Vec::new();
    for op in diff.ops() {
        let (before, after) = (op.old_range(), op.new_range());
        if op.tag() == similar::DiffTag::Equal {
            continue;
        }
        if before.len() == after.len() {
            edits.extend(before.zip(after).map(|(from, to)| {
                (
                    offset(from),
                    offset(from.saturating_add(1)),
                    text(to..to.saturating_add(1)),
                )
            }));
        } else {
            edits.push((offset(before.start), offset(before.end), text(after)));
        }
    }
    edits
}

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
    let old = lines(file.original);
    let new = lines(file.candidate);
    let diff = line_diff(&old, &new);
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
        let _header = writeln!(out, "@@ -{old_head},{old_len} +{new_head},{new_len} @@");
        for change in hunk.iter_changes() {
            let tag = match change.tag() {
                similar::ChangeTag::Equal => ' ',
                similar::ChangeTag::Delete => '-',
                similar::ChangeTag::Insert => '+',
            };
            out.push(tag);
            let line = change.to_string_lossy();
            out.push_str(&line);
            if !line.ends_with('\n') {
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
    fn line_edits_turn_the_original_into_the_candidate() {
        for (original, candidate, count) in [
            ("a\nb\nc\n", "A\nB\nc\n", 2usize),
            ("a\nb\nc\n", "a\nc\n", 1),
            ("a\nb", "a\nnew\nb", 1),
            ("a\r\nb\r\n", "a\r\nB\r\n", 1),
            ("a\rb\nc\nd\ne\n", "a\rb\nn\nc\nd\ne\n", 1),
            ("", "a\n", 1),
            ("a\n", "a\n", 0),
            (
                "l0\rx\nl1\nl2\nl3\n",
                "l0\rx\nn\nl1\nl2\nl3\n",
                1,
            ),
            ("a\rb\rc", "a\rB\rc", 1),
        ] {
            let edits = line_edits(original, candidate);
            assert_eq!(edits.len(), count, "{original:?} {candidate:?}");
            let mut text = original.to_owned();
            let at = |offset: u64| usize::try_from(offset).expect("a test offset fits");
            for (start, end, replacement) in edits.iter().rev() {
                text.replace_range(at(*start)..at(*end), replacement);
            }
            assert_eq!(text, candidate);
        }
    }

    #[test]
    fn empty_input_renders_no_bytes() {
        assert_eq!(render_patch(&[]).expect("empty"), "");
    }

    #[test]
    fn a_modified_file_renders_its_hunk() {
        for (name, original, candidate, hunk) in [
            ("a one-line file", "a\n", "b\n", "@@ -1,1 +1,1 @@\n-a\n+b\n"),
            (
                "one changed line",
                "one\ntwo\n",
                "one\nTWO\n",
                "@@ -1,2 +1,2 @@\n one\n-two\n+TWO\n",
            ),
            (
                "an insertion at the start",
                "b\n",
                "a\nb\n",
                "@@ -1,1 +1,2 @@\n+a\n b\n",
            ),
            (
                "a deleted line",
                "a\nb\nc\n",
                "a\nc\n",
                "@@ -1,3 +1,2 @@\n a\n-b\n c\n",
            ),
            (
                "every line deleted",
                "a\nb\n",
                "",
                "@@ -1,2 +0,0 @@\n-a\n-b\n",
            ),
            (
                "the final newline removed",
                "one\n",
                "one",
                "@@ -1,1 +1,1 @@\n-one\n+one\n\\ No newline at end of file\n",
            ),
            (
                "the final newline added",
                "one",
                "one\n",
                "@@ -1,1 +1,1 @@\n-one\n\\ No newline at end of file\n+one\n",
            ),
            (
                "no final newline on either side",
                "one\ntwo",
                "one\nTWO",
                "@@ -1,2 +1,2 @@\n one\n-two\n\\ No newline at end of file\n+TWO\n\\ No newline at end of file\n",
            ),
            (
                "no final newline on a context line",
                "a\nb\nc\nd",
                "a\nB\nc\nd",
                "@@ -1,4 +1,4 @@\n a\n-b\n+B\n c\n d\n\\ No newline at end of file\n",
            ),
            (
                "CRLF lines",
                "a\r\nb\r\n",
                "a\r\nB\r\n",
                "@@ -1,2 +1,2 @@\n a\r\n-b\r\n+B\r\n",
            ),
            (
                "a lone carriage return",
                "a\rb\nc\n",
                "a\rb\nC\n",
                "@@ -1,2 +1,2 @@\n a\rb\n-c\n+C\n",
            ),
            (
                "a final carriage return without a newline",
                "a\nb\r",
                "A\nb\r",
                "@@ -1,2 +1,2 @@\n-a\n+A\n b\r\n\\ No newline at end of file\n",
            ),
            (
                "a final lone carriage return",
                "a\r",
                "b\r",
                "@@ -1,1 +1,1 @@\n-a\r\n\\ No newline at end of file\n+b\r\n\\ No newline at end of file\n",
            ),
            (
                "only the line ending changed",
                "a\n",
                "a\r\n",
                "@@ -1,1 +1,1 @@\n-a\n+a\r\n",
            ),
        ] {
            let got = render_patch(&[modify("a.txt", original, candidate)]).expect(name);
            assert_eq!(got, format!("--- a/a.txt\n+++ b/a.txt\n{hunk}"), "{name}");
        }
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
    fn distant_changes_split_hunks() {
        let old: String = (0i32..20i32).fold(String::new(), |mut acc, index| {
            let _line = writeln!(acc, "line {index}");
            acc
        });
        let mut new = old.clone();
        new = new.replacen("line 1\n", "LINE 1\n", 1);
        new = new.replacen("line 18\n", "LINE 18\n", 1);
        let got = render_patch(&[modify("a.txt", &old, &new)]).expect("patch");
        assert_eq!(
            got,
            concat!(
                "--- a/a.txt\n+++ b/a.txt\n",
                "@@ -1,5 +1,5 @@\n line 0\n-line 1\n+LINE 1\n line 2\n line 3\n line 4\n",
                "@@ -16,5 +16,5 @@\n line 15\n line 16\n line 17\n-line 18\n+LINE 18\n line 19\n",
            )
        );
    }

    #[test]
    fn multibyte_lines_compare_by_bytes() {
        let got = render_patch(&[modify("a.txt", "h\u{e9}llo\n", "h\u{e9}llo!\n")]).expect("patch");
        assert!(got.contains("-h\u{e9}llo\n+h\u{e9}llo!\n"));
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
                matches!(&err, DiffError::InvalidPath { path, .. } if path == bad),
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
            Err(DiffError::InvalidPath { .. })
        ));
    }

    #[test]
    fn many_distinct_paths_render() {
        let paths: Vec<String> = (0..10_000u32)
            .map(|index| format!("d/f{index}.txt"))
            .collect();
        let files: Vec<FilePatch<'_>> = paths
            .iter()
            .map(|name| modify(name, "a\n", "b\n"))
            .collect();
        let got = render_patch(&files).expect("patch");
        let mut sorted: Vec<&String> = paths.iter().collect();
        sorted.sort();
        let mut want = String::new();
        for name in sorted {
            let _hunk = write!(
                want,
                "--- a/{name}\n+++ b/{name}\n@@ -1,1 +1,1 @@\n-a\n+b\n"
            );
        }
        assert!(
            got == want,
            "the patch is not one hunk per path, in path order"
        );
    }

    #[test]
    fn duplicate_is_found_among_many_paths() {
        let paths: Vec<String> = (0..1000u32).map(|index| format!("f{index}.txt")).collect();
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
