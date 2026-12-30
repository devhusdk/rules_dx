use core::fmt::Write as _;
use core::time::Duration;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

use crate::git::common_git_dir;
use crate::workspace_walk::{Bounds, Head, Walked, digest_lines, par_map, settings_head, walk};
use dx_path::state;
use dx_tree_digest::stamp_key::Host;

#[derive(Debug)]
pub struct WorkspaceStamp {
    content: OnceLock<Option<String>>,
    sources: Sources,
    stamped: Option<Stamped>,
    workspace: PathBuf,
}

#[derive(Debug)]
struct Stamped {
    bounds: Bounds,
    files: Vec<String>,
    inputs: String,
    key: String,
    racy: bool,
}

#[derive(Clone, Copy, Debug)]
enum Sources {
    Contents,
    Names,
}

impl Stamped {
    fn new(workspace: &Path, sources: Sources) -> Option<Self> {
        let (Some(Walked { files, inputs }), Some(bounds)) =
            (walk(workspace), Bounds::new(workspace))
        else {
            return None;
        };
        let mut digests = String::new();
        digest_lines(
            &mut digests,
            &state::input_stat_cache_path(workspace),
            workspace,
            &inputs,
        )?;
        let mut text = digests.clone();
        let mut racy = false;
        match sources {
            Sources::Contents => {
                let stamps = par_map(&files, |rel| bounds.stamp(&workspace.join(rel.as_str())));
                for (rel, (now, file_racy)) in files.iter().zip(stamps) {
                    racy |= file_racy;
                    writeln!(text, "- {rel} {now}").ok()?;
                }
            }
            Sources::Names => {
                let linked = par_map(&files, |rel| {
                    let path = workspace.join(rel.as_str());
                    path.is_dir().then(|| bounds.stamp(&path))
                });
                for (rel, below) in files.iter().zip(linked) {
                    let (below, below_racy) = below.unwrap_or_default();
                    racy |= below_racy;
                    writeln!(text, "- {rel} {below}").ok()?;
                }
            }
        }
        Some(Self {
            bounds,
            files: files.into_iter().filter(|rel| rel != ".git").collect(),
            inputs: digests,
            key: dx_digest::sha256_hex(text.as_bytes()),
            racy,
        })
    }
}

impl WorkspaceStamp {
    #[inline]
    #[must_use]
    pub fn new(workspace: &Path) -> Self {
        Self::of(workspace, Sources::Contents)
    }

    #[inline]
    #[must_use]
    pub fn of_packages(workspace: &Path) -> Self {
        Self::of(workspace, Sources::Names)
    }

    fn of(workspace: &Path, sources: Sources) -> Self {
        Self {
            content: OnceLock::new(),
            sources,
            stamped: Stamped::new(workspace, sources),
            workspace: workspace.to_path_buf(),
        }
    }

    fn content_key(&self) -> Option<&str> {
        let stamped = self.stamped.as_ref()?;
        self.content
            .get_or_init(|| {
                let mut text = stamped.inputs.clone();
                digest_lines(
                    &mut text,
                    &state::stamp_stat_cache_path(&self.workspace),
                    &self.workspace,
                    &stamped.files,
                )?;
                Some(dx_digest::sha256_hex(text.as_bytes()))
            })
            .as_deref()
    }

    fn keyed(&self, argv: &[String], settings: &Head) -> Option<Keyed<'_>> {
        let stamped = self.stamped.as_ref()?;
        let text = format!("{}\n{}", argv.join("\0"), settings.text);
        Some(Keyed {
            racy: settings.racy || stamped.racy,
            request: dx_digest::sha256_hex(text.as_bytes()),
            stamp: self,
            stamped,
        })
    }

    fn settings(
        &self,
        startup: &[String],
        options: &[String],
        vars: Vec<(OsString, OsString)>,
    ) -> Option<Head> {
        let stamped = self.stamped.as_ref()?;
        let host = Host::new(vars, env::current_exe().ok());
        settings_head(&self.workspace, &stamped.bounds, startup, options, &host)
    }

    fn workspace(&self) -> &Path {
        &self.workspace
    }
}

#[derive(Debug)]
struct Keyed<'stamp> {
    racy: bool,
    request: String,
    stamp: &'stamp WorkspaceStamp,
    stamped: &'stamp Stamped,
}

impl Keyed<'_> {
    fn still_holds(&self) -> bool {
        let now = WorkspaceStamp::of(&self.stamp.workspace, self.stamp.sources);
        match self.stamp.content.get() {
            Some(before) => now.content_key() == before.as_deref(),
            None => now
                .stamped
                .is_some_and(|stamped| stamped.key == self.stamped.key),
        }
    }

    fn publish(&self, name: &str, body: &[u8]) {
        if !self.still_holds() {
            return;
        }
        let Some(path) = self.shared_path(name) else {
            return;
        };
        let Some(dir) = path.parent() else {
            return;
        };
        let written =
            fs::create_dir_all(dir).and_then(|()| dx_atomic_fs::write_dx_file(&path, body));
        drop(written);
        prune(dir, &path);
    }

    fn read_shared(&self, name: &str) -> Option<Vec<u8>> {
        let path = self.shared_path(name)?;
        let body = fs::read(&path).ok()?;
        touch(&path);
        Some(body)
    }

    fn request(&self) -> &str {
        &self.request
    }

    fn shared_path(&self, name: &str) -> Option<PathBuf> {
        let content = self.stamp.content_key()?;
        let key = dx_digest::sha256_hex(format!("{}\n{content}", self.request).as_bytes());
        Some(
            common_git_dir(&self.stamp.workspace)?
                .join("dx")
                .join(name)
                .join(key),
        )
    }

    fn workspace_key(&self) -> &str {
        &self.stamped.key
    }

    const fn writable(&self) -> bool {
        !self.racy
    }
}

#[derive(Debug)]
pub struct SourceStamp<'stamp> {
    keyed: Option<Keyed<'stamp>>,
    name: String,
    path: PathBuf,
    stored: Option<Vec<u8>>,
}

impl<'stamp> SourceStamp<'stamp> {
    #[inline]
    #[must_use]
    pub fn new(
        stamp: &'stamp WorkspaceStamp,
        file: &str,
        argv: &[String],
        startup: &[String],
        options: &[String],
        vars: Vec<(OsString, OsString)>,
    ) -> Self {
        let path = state::local_dir(stamp.workspace()).join(file);
        let keyed = stamp
            .settings(startup, options, vars)
            .and_then(|settings| stamp.keyed(argv, &settings));
        let stored = keyed.as_ref().and_then(|keyed| {
            fs::read(&path)
                .ok()?
                .strip_prefix(local_key(keyed).as_bytes())?
                .strip_prefix(b"\n")
                .map(<[u8]>::to_vec)
        });
        Self {
            keyed,
            name: file.to_owned(),
            path,
            stored,
        }
    }

    #[inline]
    #[must_use]
    pub fn read(&self) -> Option<Vec<u8>> {
        self.stored.clone().or_else(|| {
            let body = self.keyed.as_ref()?.read_shared(&self.name)?;
            self.write_local(&body);
            Some(body)
        })
    }

    #[inline]
    #[must_use]
    pub fn read_local(&self) -> Option<&[u8]> {
        self.stored.as_deref()
    }

    #[inline]
    pub fn write(&self, body: &[u8]) {
        self.write_local(body);
        if let Some(keyed) = &self.keyed {
            keyed.publish(&self.name, body);
        }
    }

    #[inline]
    pub fn write_local(&self, body: &[u8]) {
        let Some(keyed) = self.keyed.as_ref().filter(|keyed| keyed.writable()) else {
            return;
        };
        let mut content = format!("{}\n", local_key(keyed)).into_bytes();
        content.extend_from_slice(body);
        let written = self
            .path
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| dx_atomic_fs::write_dx_file(&self.path, &content));
        drop(written);
    }
}

fn local_key(keyed: &Keyed<'_>) -> String {
    dx_digest::sha256_hex(format!("{}\n{}", keyed.request(), keyed.workspace_key()).as_bytes())
}

fn touch(path: &Path) {
    drop(
        fs::File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(SystemTime::now())),
    );
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::write_settled as write;
    use dx_testing::cli::strings;
    use std::time::UNIX_EPOCH;

    fn workspace() -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-resolve-source-stamp-");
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

    struct Probe {
        argv: Vec<String>,
        file: &'static str,
        stamp: WorkspaceStamp,
        vars: Vec<(OsString, OsString)>,
    }

    impl Probe {
        fn read(&self) -> Option<Vec<u8>> {
            self.source().read()
        }

        fn source(&self) -> SourceStamp<'_> {
            SourceStamp::new(
                &self.stamp,
                self.file,
                &self.argv,
                &[],
                &[],
                self.vars.clone(),
            )
        }

        fn write(&self, body: &[u8]) {
            self.source().write(body);
        }
    }

    fn probe(
        root: &Path,
        file: &'static str,
        argv: &[&str],
        vars: Vec<(OsString, OsString)>,
    ) -> Probe {
        Probe {
            argv: strings(argv),
            file,
            stamp: WorkspaceStamp::new(root),
            vars,
        }
    }

    fn stamp(root: &Path) -> Probe {
        probe(root, "stamp", &["generate"], Vec::new())
    }

    fn write_at(root: &Path, rel: &str, text: &str, at: SystemTime) {
        dx_test_scratch::write(root, rel, text).unwrap();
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
            ("pkg/lib.rs", "// c\nuse serde::Deserialize;\nfn f() {}\n"),
            ("pkg/new.rs", "fn g() {}\n"),
            ("pkg/new.py", "y = 1\n"),
        ] {
            write(root, rel, text).unwrap();
            assert_eq!(stamp(root).read(), None, "{rel} invalidates");
            settled(root);
        }
        let other = probe(root, "stamp", &["other"], Vec::new());
        assert_eq!(other.read(), None, "the request is part of the key");
    }

    #[test]
    fn a_package_stamp_holds_until_a_bazel_file_or_the_file_list_changes() {
        let scratch = workspace();
        let root = scratch.path();
        let packages = || Probe {
            stamp: WorkspaceStamp::of_packages(root),
            ..probe(root, "packages", &["rules"], Vec::new())
        };
        for (rel, text, holds) in [
            ("pkg/a.py", "x = 22\n", true),
            ("pkg/lib.rs", "fn g() {}\n", true),
            ("pkg/new.rs", "fn g() {}\n", false),
            ("pkg/BUILD.bazel", "# edit\n", false),
            ("pkg/defs.bzl", "# edit\n", false),
            ("MODULE.bazel.lock", "{}\n", false),
            (".bazelrc", "build --jobs=2\n", false),
        ] {
            packages().source().write_local(b"known\n");
            assert!(packages().source().read_local().is_some(), "{rel}");
            write(root, rel, text).unwrap();
            assert_eq!(packages().source().read_local().is_some(), holds, "{rel}");
        }
        packages().source().write_local(b"known\n");
        fs::remove_file(root.join("pkg/new.rs")).unwrap();
        assert_eq!(packages().source().read_local(), None);
    }

    #[test]
    fn a_stamp_follows_the_files_below_a_linked_directory() {
        use dx_os_sys_core::fs::link_dir;
        let scratch = workspace();
        let root = scratch.path();
        let target = dx_test_scratch::tempdir("dx-resolve-source-stamp-link-");
        write(target.path(), "BUILD.bazel", "").unwrap();
        link_dir(target.path(), &root.join("linked")).unwrap();
        let packages = || Probe {
            stamp: WorkspaceStamp::of_packages(root),
            ..probe(root, "packages", &["rules"], Vec::new())
        };
        for (rel, text) in [
            ("BUILD.bazel", "# edit\n"),
            ("new.rs", "fn g() {}\n"),
            ("sub/BUILD.bazel", ""),
        ] {
            packages().source().write_local(b"known\n");
            assert!(packages().source().read_local().is_some(), "{rel}");
            write(target.path(), rel, text).unwrap();
            assert_eq!(packages().source().read_local(), None, "{rel}");
        }
    }

    #[test]
    fn a_new_bazel_run_launch_still_hits_the_stamp() {
        let scratch = workspace();
        let root = scratch.path();
        let launched = |id: Option<&str>| {
            let mut vars = vec![(OsString::from("BUILD_WORKSPACE_DIRECTORY"), root.into())];
            for name in ["BUILD_ID", "BAZEL_RUN_LOCKS"] {
                vars.extend(id.map(|id| (OsString::from(name), OsString::from(id))));
            }
            probe(root, "stamp", &["generate"], vars)
        };
        launched(Some("8f0c-1")).write(b"clean\n");
        for id in [Some("a7d2-2"), None] {
            assert_eq!(
                launched(id).read().as_deref(),
                Some(&b"clean\n"[..]),
                "{id:?}"
            );
        }
    }

    #[test]
    fn an_rc_file_imported_from_outside_the_workspace_invalidates() {
        let scratch = workspace();
        let root = scratch.path();
        let outside = dx_test_scratch::tempdir("dx-resolve-source-stamp-rc-");
        let rc = outside.path().join("extra.rc");
        write(outside.path(), "extra.rc", "build --jobs=1\n").unwrap();
        write(
            root,
            ".bazelrc",
            &format!("import {}\n", rc.display().to_string().replace('\\', "/")),
        )
        .unwrap();
        settled(root);
        write(outside.path(), "extra.rc", "build --jobs=2\n").unwrap();
        assert_eq!(stamp(root).read(), None);
    }

    fn future() -> SystemTime {
        UNIX_EPOCH
            .checked_add(Duration::from_hours(1_000_000))
            .unwrap()
    }

    #[test]
    fn a_racy_file_keeps_the_stamp_unwritten() {
        let scratch = workspace();
        let root = scratch.path();
        write_at(root, "pkg/a.py", "x = 1\n", future());
        stamp(root).write(b"clean\n");
        assert_eq!(stamp(root).read(), None);
        write(root, "pkg/a.py", "x = 1\n").unwrap();
        settled(root);
    }

    #[test]
    fn a_deleted_file_invalidates() {
        let scratch = workspace();
        let root = scratch.path();
        settled(root);
        fs::remove_file(root.join("pkg/lib.rs")).unwrap();
        assert_eq!(stamp(root).read(), None);
    }

    #[test]
    fn a_tree_edited_during_the_run_publishes_nothing() {
        let source = workspace();
        let scratch = dx_test_scratch::tempdir("dx-resolve-shared-stamp-");
        for name in ["looked-up", "not-looked-up"] {
            let first = worktree(scratch.path(), name, source.path());
            let probe = stamp(&first);
            let running = probe.source();
            if name == "looked-up" {
                assert_eq!(running.read(), None);
            }
            write(&first, "pkg/a.py", "x = 22\n").unwrap();
            running.write(b"clean\n");
            let same = worktree(scratch.path(), "same", source.path());
            assert_eq!(stamp(&same).read(), None, "{name}");
            fs::remove_dir_all(&same).unwrap();
        }
    }

    #[test]
    fn a_nested_stamp_shares_under_its_own_name() {
        let source = workspace();
        let scratch = dx_test_scratch::tempdir("dx-resolve-shared-stamp-");
        let first = worktree(scratch.path(), "one", source.path());
        let nested = |root: &Path| probe(root, "group/one", &["lint"], Vec::new());
        nested(&first).write(b"clean\n");
        assert!(scratch.path().join(".git/dx/group/one").is_dir());
        let second = worktree(scratch.path(), "two", source.path());
        assert_eq!(nested(&second).read().as_deref(), Some(&b"clean\n"[..]));
        let other = probe(&second, "group/two", &["lint"], Vec::new());
        assert_eq!(other.read(), None);
    }

    #[test]
    fn dx_state_is_not_a_source() {
        let scratch = workspace();
        let root = scratch.path();
        settled(root);
        write(root, ".cache/dx/other", "x").unwrap();
        assert_eq!(stamp(root).read().as_deref(), Some(&b"clean\n"[..]));
    }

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
        write(&root, ".git", &format!("gitdir: {}\n", gitdir.display())).unwrap();
        root
    }

    #[test]
    fn a_fresh_worktree_with_the_same_content_reuses_the_clean_stamp() {
        let source = workspace();
        let scratch = dx_test_scratch::tempdir("dx-resolve-shared-stamp-");
        let first = worktree(scratch.path(), "one", source.path());
        settled(&first);
        let second = worktree(scratch.path(), "two", source.path());
        assert_eq!(stamp(&second).read().as_deref(), Some(&b"clean\n"[..]));
        assert!(
            second.join(".cache/dx/stamp").is_file(),
            "the local stamp is seeded"
        );
    }

    #[test]
    fn a_fresh_worktree_with_other_content_does_not_reuse_the_stamp() {
        let source = workspace();
        let scratch = dx_test_scratch::tempdir("dx-resolve-shared-stamp-");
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
        let other = probe(&third, "stamp", &["other"], Vec::new());
        assert_eq!(other.read(), None, "the request is part of the key");
    }

    #[test]
    fn the_shared_key_rereads_a_file_rewritten_with_its_size_and_mtime_kept() {
        let source = workspace();
        let scratch = dx_test_scratch::tempdir("dx-resolve-shared-stamp-");
        let root = worktree(scratch.path(), "one", source.path());
        settled(&root);
        assert!(root.join(".cache/dx/stamp_stat_cache").is_file());
        let path = root.join("pkg/a.py");
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        fs::write(&path, "x = 2\n").unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        fs::remove_file(root.join(".cache/dx/stamp")).unwrap();
        assert_eq!(stamp(&root).read(), None);
    }

    #[test]
    fn a_workspace_outside_git_keeps_its_stamp_to_itself() {
        let source = workspace();
        let scratch = dx_test_scratch::tempdir("dx-resolve-shared-stamp-");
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
        let scratch = dx_test_scratch::tempdir("dx-resolve-shared-stamp-");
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
        let scratch = dx_test_scratch::tempdir("dx-resolve-shared-stamp-");
        let first = worktree(scratch.path(), "one", source.path());
        settled(&first);
        let unwalked = WorkspaceStamp {
            content: OnceLock::new(),
            sources: Sources::Contents,
            stamped: None,
            workspace: first,
        };
        let unkeyed = SourceStamp::new(
            &unwalked,
            "stamp",
            &strings(&["generate"]),
            &[],
            &[],
            Vec::new(),
        );
        assert_eq!(unwalked.content_key(), None);
        assert_eq!(unkeyed.read(), None);
        let shared = scratch.path().join(".git/dx/stamp");
        let before = fs::read_dir(&shared).unwrap().count();
        unkeyed.write(b"clean\n");
        assert_eq!(fs::read_dir(&shared).unwrap().count(), before);
    }

    #[test]
    fn a_directory_symlink_is_never_shared() {
        use dx_os_sys_core::fs::link_dir;
        let source = workspace();
        let scratch = dx_test_scratch::tempdir("dx-resolve-shared-stamp-");
        let first = worktree(scratch.path(), "one", source.path());
        let target = scratch.path().join("target");
        fs::create_dir_all(&target).unwrap();
        let past = SystemTime::now().checked_sub(Duration::from_hours(1));
        dx_test_scratch::set_modified(&target, past.unwrap()).unwrap();
        link_dir(&target, &first.join("pkg/link")).unwrap();
        settled(&first);
        let second = worktree(scratch.path(), "two", source.path());
        link_dir(&scratch.path().join("target"), &second.join("pkg/link")).unwrap();
        assert_eq!(stamp(&second).read(), None);
    }

    #[test]
    fn a_shared_hit_refreshes_the_entry() {
        let source = workspace();
        let scratch = dx_test_scratch::tempdir("dx-resolve-shared-stamp-");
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
