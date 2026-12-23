use alloc::collections::BTreeMap;
use core::str;
use dx_diff::{FilePatch, PatchKind, render_patch};
use dx_exec_core::common::{FileChange, SourceRead, apply_to_bytes};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum PatchError {
    #[error("cannot render patch without verified source for {path}")]
    MissingSource { path: String },
    #[error("candidate for {path} is not UTF-8 text")]
    NonUtf8Candidate { path: String },
    #[error("source for {path} is not UTF-8 text")]
    NonUtf8Source { path: String },
    #[error("failed to render patch: {detail}")]
    Render { detail: String },
    #[error("cannot apply recorded edits for {path}")]
    Unappliable { path: String },
}

pub(crate) fn render_diff_patch(
    sources: &BTreeMap<String, SourceRead>,
    changes: &[FileChange],
) -> Result<String, PatchError> {
    let mut owned: Vec<(String, String, String)> = Vec::with_capacity(changes.len());
    for change in changes {
        let Some(SourceRead::Bytes(original)) = sources.get(&change.path) else {
            return Err(PatchError::MissingSource {
                path: change.path.clone(),
            });
        };
        let Ok(original_text) = str::from_utf8(original) else {
            return Err(PatchError::NonUtf8Source {
                path: change.path.clone(),
            });
        };
        let Some(candidate) = apply_to_bytes(original, &change.edits) else {
            return Err(PatchError::Unappliable {
                path: change.path.clone(),
            });
        };
        let Ok(candidate_text) = String::from_utf8(candidate) else {
            return Err(PatchError::NonUtf8Candidate {
                path: change.path.clone(),
            });
        };
        owned.push((
            change.path.clone(),
            original_text.to_owned(),
            candidate_text,
        ));
    }
    let patches: Vec<FilePatch<'_>> = owned
        .iter()
        .map(|(path, original, candidate)| FilePatch {
            path,
            kind: PatchKind::Modify,
            original,
            candidate,
        })
        .collect();
    render_patch(&patches).map_err(|error| PatchError::Render {
        detail: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::render_diff_patch;
    use alloc::collections::BTreeMap;
    use dx_exec_core::common::{FileChange, SourceRead};

    #[test]
    fn diff_patch_is_deterministic_and_untruncated() {
        let original = b"line one\nline two\n";
        let long_body = format!("{}\n", "x".repeat(10_000));
        let mut sources = BTreeMap::new();
        let _unused1 = sources.insert("src/a.py".to_owned(), SourceRead::Bytes(original.to_vec()));
        let _unused2 = sources.insert(
            "src/long.py".to_owned(),
            SourceRead::Bytes(b"old\n".to_vec()),
        );
        let changes = vec![
            FileChange {
                path: "src/a.py".to_owned(),
                original_digest: dx_digest::blake3(original),
                edits: vec![(0, original.len() as u64, "line one\nline TWO\n".to_owned())],
            },
            FileChange {
                path: "src/long.py".to_owned(),
                original_digest: dx_digest::blake3(b"old\n"),
                edits: vec![(0, 4, long_body)],
            },
        ];
        let first = render_diff_patch(&sources, &changes).expect("render patch");
        let second = render_diff_patch(&sources, &changes).expect("render patch");
        assert_eq!(first, second);
        assert!(first.contains("--- a/src/a.py"));
        assert!(first.contains("+++ b/src/a.py"));
        assert!(first.contains("line TWO"));
        assert!(first.contains(&"x".repeat(10_000)));
    }

    #[test]
    fn a_patch_that_cannot_be_rendered_names_the_file_and_the_cause() {
        let path = "src/a b.py";
        let bytes = |text: &[u8]| Some(SourceRead::Bytes(text.to_vec()));
        let split = "\u{e9}".as_bytes();
        for (name, source, edits, want) in [
            (
                "no source",
                None,
                vec![],
                "cannot render patch without verified source for src/a b.py",
            ),
            (
                "stale source",
                Some(SourceRead::Stale),
                vec![],
                "cannot render patch without verified source for src/a b.py",
            ),
            (
                "binary source",
                bytes(b"\xff\n"),
                vec![],
                "source for src/a b.py is not UTF-8 text",
            ),
            (
                "edit past the end",
                bytes(b"x\n"),
                vec![(1, 9, String::new())],
                "cannot apply recorded edits for src/a b.py",
            ),
            (
                "edit inside a character",
                bytes(split),
                vec![(1, 2, String::new())],
                "cannot apply recorded edits for src/a b.py",
            ),
        ] {
            let sources: BTreeMap<String, SourceRead> = source
                .into_iter()
                .map(|read| (path.to_owned(), read))
                .collect();
            let changes = [FileChange {
                path: path.to_owned(),
                original_digest: dx_digest::blake3(b""),
                edits,
            }];
            let error = render_diff_patch(&sources, &changes).expect_err(name);
            assert_eq!(error.to_string(), want, "{name}");
        }
    }
}
