use core::fmt::Write as _;
use core::time::Duration;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

use super::changed::common_git_dir;
use super::graph_cache::{Walked, head_text, keyed_stamp, par_map, source_stamp, stamp_of, walk};
use super::rust_facts::comment_free_digest;
use dx_path::state;

/// The stamp recorded for a racy Rust file, which no stamp matches, so the next read checks it.
const RACY: &str = "racy";

/// A Rust file as recorded.
struct Entry {
    facts: Option<String>,
    stamp: String,
}

/// A Rust file as it is now.
#[derive(Debug)]
struct Tracked {
    racy: bool,
    rel: String,
    stamp: String,
}

impl Tracked {
    fn recorded(&self) -> &str {
        if self.racy { RACY } else { &self.stamp }
    }
}

/// Records that a run found nothing to change, keyed on every file the run reads.
///
/// Rust files are keyed on their comment-free text, so a comment edit leaves the stamp valid.
/// Every other file is keyed on its name, size and mtime, and also its content while the mtime
/// is too recent to vouch for it.
///
/// A checkout's stamp that goes stale is also looked up by content in a store shared by every
/// worktree of the repository, so a fresh worktree of a state that was already checked skips the run.
#[derive(Debug)]
pub struct SourceStamp {
    content: OnceLock<Option<String>>,
    files: Vec<String>,
    head: String,
    key: Option<String>,
    path: PathBuf,
    rust: Vec<Tracked>,
    workspace: PathBuf,
}

impl SourceStamp {
    /// The digest of every input's content, which no worktree's mtimes can change.
    ///
    /// None when the key is unknown or any input cannot be read.
    fn content_key(&self) -> Option<&str> {
        let _key = self.key.as_deref()?;
        self.content
            .get_or_init(|| {
                let digests = par_map(&self.files, |rel| {
                    fs::read(self.workspace.join(rel))
                        .ok()
                        .map(|bytes| dx_digest::sha256_hex(&bytes))
                });
                let mut text = self.head.clone();
                for (rel, digest) in self.files.iter().zip(digests) {
                    writeln!(text, "{} {rel}", digest?).ok()?;
                }
                Some(dx_digest::sha256_hex(text.as_bytes()))
            })
            .as_deref()
    }

    fn facts_of(&self, rel: &str) -> Option<String> {
        comment_free_digest(&fs::read(self.workspace.join(rel)).ok()?)
    }

    /// New, for a run with these Bazel `startup` options.
    #[inline]
    #[must_use]
    pub fn new(workspace: &Path, file: &str, argv: &[String], startup: &[String]) -> Self {
        let path = state::local_dir(workspace).join(file);
        let mut stamp = Self {
            content: OnceLock::new(),
            files: Vec::new(),
            head: String::new(),
            key: None,
            path,
            rust: Vec::new(),
            workspace: workspace.to_path_buf(),
        };
        let Some(Walked { files, inputs }) = walk(workspace) else {
            return stamp;
        };
        let Some(mut text) = head_text(argv, workspace, startup, &inputs) else {
            return stamp;
        };
        stamp.head.clone_from(&text);
        // A linked worktree's `.git` file names that worktree's own git directory.
        stamp.files = files.iter().filter(|rel| *rel != ".git").cloned().collect();
        let (rust, other): (Vec<&String>, Vec<&String>) =
            files.iter().partition(|rel| is_rust(rel));
        let other_stamps = par_map(&other, |rel| keyed_stamp(&workspace.join(rel.as_str())));
        for (rel, other_stamp) in other.iter().zip(other_stamps) {
            if writeln!(text, "- {rel} {other_stamp}").is_err() {
                return stamp;
            }
        }
        let rust_stamps = par_map(&rust, |rel| stamp_of(&workspace.join(rel.as_str())));
        for (rel, (rust_stamp, racy)) in rust.iter().zip(rust_stamps) {
            if writeln!(text, "- {rel}").is_err() {
                return stamp;
            }
            stamp.rust.push(Tracked {
                racy,
                rel: (*rel).clone(),
                stamp: rust_stamp,
            });
        }
        stamp.key = Some(dx_digest::sha256_hex(text.as_bytes()));
        stamp
    }

    fn publish(&self, body: &[u8]) {
        let (Some(dir), Some(path)) = (self.shared_dir(), self.shared_path()) else {
            return;
        };
        let written =
            fs::create_dir_all(&dir).and_then(|()| dx_atomic_fs::write_atomic(&path, body));
        drop(written);
        prune(&dir, &path);
    }

    /// Read. A Rust file whose size or mtime moved still counts when its comment-free text did
    /// not; the stamp then records the new mtime so the next run takes the quick path.
    #[inline]
    #[must_use]
    pub fn read(&self) -> Option<Vec<u8>> {
        self.read_local().or_else(|| self.read_shared())
    }

    fn read_local(&self) -> Option<Vec<u8>> {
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
            entries.push((file.rel.as_str(), file.recorded(), facts));
        }
        if moved {
            self.store(key, &entries, &body);
        }
        Some(body.into_bytes())
    }

    fn read_shared(&self) -> Option<Vec<u8>> {
        let path = self.shared_path()?;
        let body = fs::read(&path).ok()?;
        drop(
            fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|file| file.set_modified(SystemTime::now())),
        );
        self.write_local(&body);
        Some(body)
    }

    fn shared_dir(&self) -> Option<PathBuf> {
        let name = self.path.file_name()?;
        Some(common_git_dir(&self.workspace)?.join("dx").join(name))
    }

    fn shared_path(&self) -> Option<PathBuf> {
        Some(self.shared_dir()?.join(self.content_key()?))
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
        self.write_local(body);
        self.publish(body);
    }

    fn write_local(&self, body: &[u8]) {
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
                (source_stamp(&self.workspace.join(&file.rel)) == file.stamp).then_some(facts)
            })
        });
        let entries: Vec<_> = self
            .rust
            .iter()
            .zip(facts)
            .map(|(file, known)| (file.rel.as_str(), file.recorded(), known))
            .collect();
        self.store(key, &entries, &String::from_utf8_lossy(body));
    }
}

/// Drops shared entries other than `keep` that nobody has stored in a fortnight.
fn prune(dir: &Path, keep: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let Some(cutoff) = SystemTime::now().checked_sub(Duration::from_hours(14 * 24)) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| modified < cutoff);
        if old && entry.path() != keep {
            drop(fs::remove_file(entry.path()));
        }
    }
}

fn is_rust(rel: &str) -> bool {
    Path::new(rel)
        .extension()
        .is_some_and(|extension| extension == "rs")
        && !rel.contains(['\t', '\n'])
}

/// The entries and body, and whether `key` wrote them.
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
    use std::time::UNIX_EPOCH;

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
        SourceStamp::new(root, "stamp", &strings(&["generate"]), &[])
    }

    /// Writes `text` with an mtime of `at`.
    fn write_at(root: &Path, rel: &str, text: &str, at: SystemTime) {
        write(root, rel, text).unwrap();
        fs::File::options()
            .write(true)
            .open(root.join(rel))
            .unwrap()
            .set_modified(at)
            .unwrap();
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
        let other = SourceStamp::new(root, "stamp", &strings(&["other"]), &[]);
        assert_eq!(other.read(), None, "the request is part of the key");
    }

    #[test]
    fn an_rc_file_imported_from_outside_the_workspace_invalidates() {
        let scratch = workspace();
        let root = scratch.path();
        let outside = dx_test_scratch::scratch("dx-resolve-source-stamp-rc-").unwrap();
        let rc = outside.path().join("extra.rc");
        write(outside.path(), "extra.rc", "build --jobs=1\n").unwrap();
        write(root, ".bazelrc", &format!("import {}\n", rc.display())).unwrap();
        settled(root);
        write(outside.path(), "extra.rc", "build --jobs=2\n").unwrap();
        assert_eq!(stamp(root).read(), None);
    }

    #[test]
    fn a_racy_file_is_checked_by_content() {
        let scratch = workspace();
        let root = scratch.path();
        let future = UNIX_EPOCH
            .checked_add(Duration::from_hours(1_000_000))
            .unwrap();
        write_at(root, "pkg/a.py", "x = 1\n", future);
        write_at(
            root,
            "pkg/lib.rs",
            "use serde::Serialize;\nfn f() {}\n",
            future,
        );
        settled(root);
        for (rel, text) in [
            ("pkg/a.py", "x = 2\n"),
            ("pkg/lib.rs", "use serde::Serialize;\nfn g() {}\n"),
        ] {
            write_at(root, rel, text, future);
            assert_eq!(stamp(root).read(), None, "{rel}");
            settled(root);
        }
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
        let settled_at = SystemTime::now()
            .checked_sub(Duration::from_hours(1))
            .unwrap();
        write_at(
            root,
            "pkg/lib.rs",
            "// c\nuse serde::Serialize;\nfn f() {}\n",
            settled_at,
        );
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
        let settled_at = SystemTime::now()
            .checked_sub(Duration::from_hours(1))
            .unwrap();
        write_at(root, "pkg/lib.rs", "/* open", settled_at);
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

    /// A repository with a worktree `name` whose files are copied from `from`.
    fn worktree(repo: &Path, name: &str, from: &Path) -> PathBuf {
        let root = repo.join(name);
        let gitdir = repo.join(".git/worktrees").join(name);
        fs::create_dir_all(&gitdir).unwrap();
        fs::write(gitdir.join("commondir"), "../..\n").unwrap();
        for rel in [
            "MODULE.bazel",
            "pkg/BUILD.bazel",
            "pkg/defs.bzl",
            "pkg/a.py",
            "pkg/lib.rs",
        ] {
            write(&root, rel, &fs::read_to_string(from.join(rel)).unwrap()).unwrap();
        }
        fs::write(root.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();
        root
    }

    #[test]
    fn a_fresh_worktree_with_the_same_content_reuses_the_clean_stamp() {
        let source = workspace();
        let scratch = dx_test_scratch::scratch("dx-resolve-shared-stamp-").unwrap();
        let first = worktree(scratch.path(), "one", source.path());
        settled(&first);
        let second = worktree(scratch.path(), "two", source.path());
        assert_eq!(stamp(&second).read().as_deref(), Some(&b"clean\n"[..]));
        assert!(
            second.join(".dx/local/stamp").is_file(),
            "the local stamp is seeded"
        );
    }

    #[test]
    fn a_fresh_worktree_with_other_content_does_not_reuse_the_stamp() {
        let source = workspace();
        let scratch = dx_test_scratch::scratch("dx-resolve-shared-stamp-").unwrap();
        let first = worktree(scratch.path(), "one", source.path());
        settled(&first);
        for (rel, text) in [
            ("pkg/a.py", "x = 2\n"),
            ("pkg/BUILD.bazel", "# edit\n"),
            ("pkg/lib.rs", "// c\nuse serde::Serialize;\nfn f() {}\n"),
        ] {
            let second = worktree(scratch.path(), "two", source.path());
            write(&second, rel, text).unwrap();
            assert_eq!(stamp(&second).read(), None, "{rel}");
            fs::remove_dir_all(&second).unwrap();
        }
        let third = worktree(scratch.path(), "three", source.path());
        let other = SourceStamp::new(&third, "stamp", &strings(&["other"]), &[]);
        assert_eq!(other.read(), None, "the request is part of the key");
    }

    #[test]
    fn a_workspace_outside_git_keeps_its_stamp_to_itself() {
        let source = workspace();
        let scratch = dx_test_scratch::scratch("dx-resolve-shared-stamp-").unwrap();
        let first = worktree(scratch.path(), "one", source.path());
        settled(&first);
        let loose = scratch.path().join("loose");
        for rel in [
            "MODULE.bazel",
            "pkg/BUILD.bazel",
            "pkg/defs.bzl",
            "pkg/a.py",
            "pkg/lib.rs",
        ] {
            write(
                &loose,
                rel,
                &fs::read_to_string(source.path().join(rel)).unwrap(),
            )
            .unwrap();
        }
        assert_eq!(stamp(&loose).read(), None);
    }

    #[test]
    fn old_shared_entries_are_dropped_when_a_new_one_is_stored() {
        let source = workspace();
        let scratch = dx_test_scratch::scratch("dx-resolve-shared-stamp-").unwrap();
        let first = worktree(scratch.path(), "one", source.path());
        let shared = scratch.path().join(".git/dx/stamp");
        fs::create_dir_all(&shared).unwrap();
        let old = shared.join("old");
        let fresh = shared.join("fresh");
        fs::write(&old, "x").unwrap();
        fs::write(&fresh, "x").unwrap();
        let aged = SystemTime::now()
            .checked_sub(Duration::from_hours(15 * 24))
            .unwrap();
        fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(aged)
            .unwrap();
        settled(&first);
        assert!(!old.exists());
        assert!(fresh.exists());
    }

    #[test]
    fn an_unreadable_walk_shares_nothing() {
        let source = workspace();
        let scratch = dx_test_scratch::scratch("dx-resolve-shared-stamp-").unwrap();
        let first = worktree(scratch.path(), "one", source.path());
        settled(&first);
        let broken = SourceStamp::new(&first, "stamp", &strings(&["generate"]), &[]);
        let unkeyed = SourceStamp {
            key: None,
            content: OnceLock::new(),
            ..broken
        };
        assert_eq!(unkeyed.content_key(), None);
        assert_eq!(unkeyed.shared_path(), None);
        assert_eq!(unkeyed.read_shared(), None);
        let shared = scratch.path().join(".git/dx/stamp");
        let before = fs::read_dir(&shared).unwrap().count();
        unkeyed.publish(b"clean\n");
        assert_eq!(fs::read_dir(&shared).unwrap().count(), before);
    }

    #[cfg(unix)]
    #[test]
    fn a_directory_symlink_is_never_shared() {
        use std::os::unix::fs::symlink;
        let source = workspace();
        let scratch = dx_test_scratch::scratch("dx-resolve-shared-stamp-").unwrap();
        let first = worktree(scratch.path(), "one", source.path());
        fs::create_dir_all(scratch.path().join("target")).unwrap();
        symlink(scratch.path().join("target"), first.join("pkg/link")).unwrap();
        settled(&first);
        let second = worktree(scratch.path(), "two", source.path());
        symlink(scratch.path().join("target"), second.join("pkg/link")).unwrap();
        assert_eq!(stamp(&second).read(), None);
    }

    #[test]
    fn a_shared_hit_refreshes_the_entry() {
        let source = workspace();
        let scratch = dx_test_scratch::scratch("dx-resolve-shared-stamp-").unwrap();
        let first = worktree(scratch.path(), "one", source.path());
        settled(&first);
        let shared = scratch.path().join(".git/dx/stamp");
        let entry = fs::read_dir(&shared)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let aged = SystemTime::now()
            .checked_sub(Duration::from_hours(10 * 24))
            .unwrap();
        fs::File::options()
            .write(true)
            .open(&entry)
            .unwrap()
            .set_modified(aged)
            .unwrap();
        let second = worktree(scratch.path(), "two", source.path());
        assert!(stamp(&second).read().is_some());
        let modified = fs::metadata(&entry).unwrap().modified().unwrap();
        assert!(modified > aged + Duration::from_hours(24));
    }
}
