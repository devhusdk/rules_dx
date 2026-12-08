use core::fmt::Write as _;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::graph_cache::{Walked, head_text, par_map, source_stamp, walk};
use super::rust_facts::comment_free_digest;
use dx_path::state;

/// What the stamp recorded about one Rust file: its size and mtime, and its comment-free digest.
struct Entry {
    facts: Option<String>,
    stamp: String,
}

/// A Rust file as it is now.
#[derive(Debug)]
struct Tracked {
    rel: String,
    stamp: String,
}

/// Records that a run found nothing to change, keyed on every file the run reads.
///
/// Rust files are keyed on their comment-free text, so a comment edit leaves the stamp valid.
/// Every other file is keyed on its name, size and mtime.
#[derive(Debug)]
pub struct SourceStamp {
    key: Option<String>,
    path: PathBuf,
    rust: Vec<Tracked>,
    workspace: PathBuf,
}

impl SourceStamp {
    fn facts_of(&self, rel: &str) -> Option<String> {
        comment_free_digest(&fs::read(self.workspace.join(rel)).ok()?)
    }

    /// New.
    #[inline]
    #[must_use]
    pub fn new(workspace: &Path, file: &str, argv: &[String]) -> Self {
        let path = state::local_dir(workspace).join(file);
        let mut stamp = Self {
            key: None,
            path,
            rust: Vec::new(),
            workspace: workspace.to_path_buf(),
        };
        let Some(Walked { files, inputs }) = walk(workspace) else {
            return stamp;
        };
        let Some(mut text) = head_text(argv, workspace, &inputs) else {
            return stamp;
        };
        let (rust, other): (Vec<&String>, Vec<&String>) =
            files.iter().partition(|rel| is_rust(rel));
        let other_stamps = par_map(&other, |rel| source_stamp(&workspace.join(rel.as_str())));
        for (rel, other_stamp) in other.iter().zip(other_stamps) {
            if writeln!(text, "- {rel} {other_stamp}").is_err() {
                return stamp;
            }
        }
        let rust_stamps = par_map(&rust, |rel| source_stamp(&workspace.join(rel.as_str())));
        for (rel, rust_stamp) in rust.iter().zip(rust_stamps) {
            if writeln!(text, "- {rel}").is_err() {
                return stamp;
            }
            stamp.rust.push(Tracked {
                rel: (*rel).clone(),
                stamp: rust_stamp,
            });
        }
        stamp.key = Some(dx_digest::sha256_hex(text.as_bytes()));
        stamp
    }

    /// Read. A Rust file whose size or mtime moved still counts when its comment-free text did
    /// not; the stamp then records the new mtime so the next run takes the quick path.
    #[inline]
    #[must_use]
    pub fn read(&self) -> Option<Vec<u8>> {
        let key = self.key.as_deref()?;
        let (stored, body, current) = self.stored(key)?;
        if !current {
            return None;
        }
        let mut moved = false;
        let mut entries = Vec::with_capacity(self.rust.len());
        for file in &self.rust {
            let known = stored.get(&file.rel)?;
            let facts = if known.stamp == file.stamp {
                known.facts.clone()
            } else {
                let now = self.facts_of(&file.rel)?;
                if known.facts.as_deref() != Some(now.as_str()) {
                    return None;
                }
                moved = true;
                Some(now)
            };
            entries.push((file.rel.as_str(), file.stamp.as_str(), facts));
        }
        if moved {
            self.store(key, &entries, &body);
        }
        Some(body.into_bytes())
    }

    fn store(&self, key: &str, entries: &[(&str, &str, Option<String>)], body: &str) {
        let mut content = format!("{key}\n");
        for entry in entries {
            let facts = entry.2.as_deref().unwrap_or_default();
            if writeln!(content, "{}\t{}\t{facts}", entry.0, entry.1).is_err() {
                return;
            }
        }
        content.push('\n');
        content.push_str(body);
        let written = self
            .path
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| dx_atomic_fs::write_atomic(&self.path, content.as_bytes()));
        drop(written);
    }

    fn stored(&self, key: &str) -> Option<(HashMap<String, Entry>, String, bool)> {
        parse(&fs::read_to_string(&self.path).ok()?, key)
    }

    /// Write. Digests recorded for files that have not moved since are kept, even from a stamp
    /// written under another key, so only the files that changed are read again.
    #[inline]
    pub fn write(&self, body: &[u8]) {
        let Some(key) = self.key.as_deref() else {
            return;
        };
        let stored = self.stored(key).map(|(entries, _, _)| entries);
        let facts = par_map(&self.rust, |file| {
            let known = stored
                .as_ref()
                .and_then(|map| map.get(&file.rel))
                .filter(|entry| entry.stamp == file.stamp)
                .and_then(|entry| entry.facts.clone());
            known.or_else(|| {
                let facts = self.facts_of(&file.rel)?;
                // A file that moved while it was read is left out so the next run rereads it.
                (source_stamp(&self.workspace.join(&file.rel)) == file.stamp).then_some(facts)
            })
        });
        let entries: Vec<_> = self
            .rust
            .iter()
            .zip(facts)
            .map(|(file, facts)| (file.rel.as_str(), file.stamp.as_str(), facts))
            .collect();
        self.store(key, &entries, &String::from_utf8_lossy(body));
    }
}

fn is_rust(rel: &str) -> bool {
    Path::new(rel)
        .extension()
        .is_some_and(|extension| extension == "rs")
        && !rel.contains(['\t', '\n'])
}

/// The recorded entries and body, and whether the file was written under `key`.
fn parse(text: &str, key: &str) -> Option<(HashMap<String, Entry>, String, bool)> {
    let (head, rest) = text.split_once('\n')?;
    let (manifest, body) = match rest.strip_prefix('\n') {
        Some(body) => ("", body),
        None => rest.split_once("\n\n")?,
    };
    let mut entries = HashMap::new();
    for line in manifest.lines().filter(|line| !line.is_empty()) {
        let mut parts = line.split('\t');
        let (rel, stamp, facts) = (parts.next()?, parts.next()?, parts.next()?);
        let entry = Entry {
            facts: (!facts.is_empty()).then(|| facts.to_owned()),
            stamp: stamp.to_owned(),
        };
        let _unused = entries.insert(rel.to_owned(), entry);
    }
    Some((entries, body.to_owned(), head == key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::write;
    use dx_testing::cli::strings;

    fn workspace() -> tempfile::TempDir {
        let scratch = dx_test_scratch::scratch("dx-resolve-source-stamp-").unwrap();
        write(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write(scratch.path(), "pkg/BUILD.bazel", "").unwrap();
        write(scratch.path(), "pkg/defs.bzl", "").unwrap();
        write(scratch.path(), "pkg/a.py", "x = 1\n").unwrap();
        write(
            scratch.path(),
            "pkg/lib.rs",
            "use serde::Serialize;\nfn f() {}\n",
        )
        .unwrap();
        scratch
    }

    fn stamp(root: &Path) -> SourceStamp {
        SourceStamp::new(root, "stamp", &strings(&["generate"]))
    }

    fn settled(root: &Path) {
        stamp(root).write(b"clean\n");
        assert_eq!(stamp(root).read().as_deref(), Some(&b"clean\n"[..]));
    }

    #[test]
    fn every_input_edit_invalidates() {
        let scratch = workspace();
        let root = scratch.path();
        settled(root);
        for (rel, text) in [
            ("pkg/a.py", "x = 22\n"),
            ("pkg/BUILD.bazel", "# edit\n"),
            ("pkg/defs.bzl", "# edit\n"),
            ("MODULE.bazel", "module(name = \"w\", version = \"1\")\n"),
            ("MODULE.bazel.lock", "{}\n"),
            (".bazelrc", "build --jobs=2\n"),
            ("user.bazelrc", "build --jobs=3\n"),
            (".bazelversion", "9.4.0\n"),
            ("pkg/lib.rs", "use serde::Deserialize;\nfn f() {}\n"),
            ("pkg/new.rs", "fn g() {}\n"),
            ("pkg/new.py", "y = 1\n"),
        ] {
            write(root, rel, text).unwrap();
            assert_eq!(stamp(root).read(), None, "{rel} invalidates");
            settled(root);
        }
        let other = SourceStamp::new(root, "stamp", &strings(&["other"]));
        assert_eq!(other.read(), None, "the request is part of the key");
    }

    #[test]
    fn a_deleted_rust_file_invalidates() {
        let scratch = workspace();
        let root = scratch.path();
        settled(root);
        fs::remove_file(root.join("pkg/lib.rs")).unwrap();
        assert_eq!(stamp(root).read(), None);
    }

    #[test]
    fn a_comment_edit_keeps_the_stamp_and_settles() {
        let scratch = workspace();
        let root = scratch.path();
        settled(root);
        for text in [
            "use serde::Serialize;\nfn f() {} // one\n",
            "// head\nuse serde::Serialize;\n/* two */\nfn f() {}\n",
            "use serde::Serialize;\nfn f() {}\n",
        ] {
            write(root, "pkg/lib.rs", text).unwrap();
            assert_eq!(
                stamp(root).read().as_deref(),
                Some(&b"clean\n"[..]),
                "{text}"
            );
        }
        write(root, "pkg/lib.rs", "use serde::Deserialize;\nfn f() {}\n").unwrap();
        assert_eq!(stamp(root).read(), None, "a code edit after comment edits");
    }

    #[test]
    fn a_comment_edit_is_remembered_across_reads() {
        let scratch = workspace();
        let root = scratch.path();
        settled(root);
        write(
            root,
            "pkg/lib.rs",
            "// c\nuse serde::Serialize;\nfn f() {}\n",
        )
        .unwrap();
        let first = stamp(root).read();
        assert!(first.is_some());
        let recorded = fs::read_to_string(root.join(".dx/local/stamp")).unwrap();
        assert!(
            recorded.contains(&source_stamp(&root.join("pkg/lib.rs"))),
            "{recorded}"
        );
        assert_eq!(stamp(root).read(), first);
    }

    #[test]
    fn digests_survive_a_change_of_key() {
        let scratch = workspace();
        let root = scratch.path();
        settled(root);
        write(root, "pkg/new.py", "y = 1\n").unwrap();
        assert_eq!(stamp(root).read(), None);
        stamp(root).write(b"clean\n");
        write(
            root,
            "pkg/lib.rs",
            "// c\nuse serde::Serialize;\nfn f() {}\n",
        )
        .unwrap();
        assert!(stamp(root).read().is_some());
    }

    #[test]
    fn a_file_without_recorded_facts_is_not_trusted() {
        let scratch = workspace();
        let root = scratch.path();
        write(root, "pkg/lib.rs", "/* open").unwrap();
        settled(root);
        write(root, "pkg/lib.rs", "/* open\n").unwrap();
        assert_eq!(stamp(root).read(), None);
    }

    #[test]
    fn dx_state_is_not_a_source() {
        let scratch = workspace();
        let root = scratch.path();
        settled(root);
        write(root, ".dx/local/other", "x").unwrap();
        assert_eq!(stamp(root).read().as_deref(), Some(&b"clean\n"[..]));
    }
}
