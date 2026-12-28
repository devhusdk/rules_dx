use crate::configs::detected;
use crate::dependency_sets::{self, DependencySetsError, Registry};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use core::fmt;
use dx_atomic_fs::path_io::{PathIoError, if_exists, read_file_if_exists};
use dx_generate::{ShippedConfigs, SyncError, SyncReport};
use dx_module_bazel::IgnoredDirs;
use dx_path::state;
use dx_process_core::capture::{self, RunError, outside_repository};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard, PoisonError};

type GeneratedFiles = BTreeMap<String, Vec<u8>>;

type Configure = dyn Fn(&mut Command) + Send + Sync;

const MODULE_FILE: &str = "MODULE.bazel";

type Sets = Result<Option<Arc<Registry>>, DependencySetsError>;

pub struct SourceTree {
    configure: Box<Configure>,
    held: Mutex<Held>,
    keeps: bool,
    root: PathBuf,
}

#[derive(Default)]
struct Held {
    builds: Option<Arc<[BuildFile]>>,
    generated: Option<Arc<GeneratedFiles>>,
    listing: Option<Arc<Listing>>,
    sets: Option<Sets>,
}

#[derive(Debug)]
pub(crate) struct Listing {
    pub files: Vec<String>,
    pub git: Option<GitListing>,
}

#[derive(Clone, Debug)]
pub(crate) struct GitListing {
    pub tracked: Vec<u8>,
    pub untracked: Vec<u8>,
}

#[derive(Debug)]
pub(crate) struct BuildFile {
    pub rel: String,
    pub text: Result<String, String>,
}

impl Listing {
    pub(crate) fn has(&self, rel: &str) -> bool {
        self.files
            .binary_search_by(|file| file.as_str().cmp(rel))
            .is_ok()
    }

    pub(crate) fn in_nested_module(&self, rel: &str) -> bool {
        let mut dir = rel;
        while let Some((parent, _)) = dir.rsplit_once('/') {
            if self.has(&format!("{parent}/{MODULE_FILE}")) {
                return true;
            }
            dir = parent;
        }
        false
    }
}

impl fmt::Debug for SourceTree {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SourceTree")
            .field("keeps", &self.keeps)
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

impl SourceTree {
    #[must_use]
    #[inline]
    pub fn settled(root: &Path) -> Self {
        Self::new(root, true, Box::new(|_| {}))
    }

    #[must_use]
    #[inline]
    pub fn changing(root: &Path) -> Self {
        Self::new(root, false, Box::new(|_| {}))
    }

    #[cfg(test)]
    pub(crate) fn with_git(root: &Path, configure: Box<Configure>) -> Self {
        Self::new(root, true, configure)
    }

    fn new(root: &Path, keeps: bool, configure: Box<Configure>) -> Self {
        Self {
            configure,
            held: Mutex::default(),
            keeps,
            root: root.to_path_buf(),
        }
    }

    #[must_use]
    #[inline]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[inline]
    pub fn forget(&self) {
        *self.held() = Held::default();
    }

    #[inline]
    pub fn dependency_sets(&self) -> Sets {
        let mut held = self.held();
        if let Some(sets) = held.sets.as_ref() {
            return sets.clone();
        }
        let sets = dependency_sets::load(&self.root).map(|found| found.map(Arc::new));
        if self.keeps {
            held.sets = Some(sets.clone());
        }
        sets
    }

    #[inline]
    pub fn sync_generated(
        &self,
        configs: ShippedConfigs<'_>,
    ) -> (SyncReport, Result<(), SyncError>) {
        let mut report = SyncReport::default();
        let preset = self.root.join(state::PRESET);
        let read_preset = || read_file_if_exists(&preset);
        let before = read_preset();
        let outcome =
            dx_generate::sync_files(&self.root, configs, &mut || detected(self), &mut report);
        if let (Ok(before), Ok(after)) = (before, read_preset()) {
            dx_process_core::state_loss::expect_rc_change(
                &String::from_utf8_lossy(&before.unwrap_or_default()),
                &String::from_utf8_lossy(&after.unwrap_or_default()),
            );
        }
        let changed = !report.written.is_empty() || !report.deleted.is_empty();
        if changed {
            self.forget();
        }
        let synced = outcome.map(|files| {
            if self.keeps && !changed {
                self.held().generated = Some(Arc::new(files));
            }
        });
        (report, synced)
    }

    #[inline]
    pub fn generated(&self, configs: ShippedConfigs<'_>) -> Result<Arc<GeneratedFiles>, SyncError> {
        if let Some(files) = self.held().generated.as_ref() {
            return Ok(Arc::clone(files));
        }
        let files = Arc::new(dx_generate::plan(&self.root, configs, &mut || {
            detected(self)
        })?);
        if self.keeps {
            self.held().generated = Some(Arc::clone(&files));
        }
        Ok(files)
    }

    pub(crate) fn git(&self) -> Command {
        let mut git = capture::git(&self.root);
        (self.configure)(&mut git);
        git
    }

    pub(crate) fn build_files(&self) -> Result<Arc<[BuildFile]>, PathIoError> {
        if let Some(builds) = self.held().builds.as_ref() {
            return Ok(Arc::clone(builds));
        }
        let builds: Arc<[BuildFile]> = self
            .listing()?
            .files
            .iter()
            .filter(|rel| matches!(rel.rsplit('/').next(), Some("BUILD" | "BUILD.bazel")))
            .filter_map(|rel| {
                let text = read_file_if_exists(&self.root.join(rel))
                    .transpose()?
                    .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                    .map_err(|error| error.to_string());
                Some(BuildFile {
                    rel: rel.clone(),
                    text,
                })
            })
            .collect();
        if self.keeps {
            self.held().builds = Some(Arc::clone(&builds));
        }
        Ok(builds)
    }

    pub(crate) fn listing(&self) -> Result<Arc<Listing>, PathIoError> {
        let mut held = self.held();
        if let Some(listing) = held.listing.as_ref() {
            return Ok(Arc::clone(listing));
        }
        let listing = Arc::new(self.list()?);
        if self.keeps {
            held.listing = Some(Arc::clone(&listing));
        }
        Ok(listing)
    }

    pub(crate) fn tracked(&self) -> Option<BTreeSet<String>> {
        self.run_ls_files(capture::git_isolated(&self.root), &["--cached"])
            .ok()
            .map(|listed| paths(&listed).collect())
            .or_else(|| outside_repository(&self.root).then(BTreeSet::new))
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn list(&self) -> Result<Listing, PathIoError> {
        let made = dx_generate::made_by_dx(&self.root)?;
        let written = |path: &String| !made.contains(path.as_str());
        let git = self.git_listing()?;
        let mut files: Vec<String> = if let Some(listed) = git.as_ref() {
            paths(&listed.tracked)
                .chain(paths(&listed.untracked).filter(written))
                .collect()
        } else {
            let mut files = dx_tree_digest::walk(&self.root, false, &[])?;
            files.retain(written);
            files
        };
        files.sort();
        let ignored = IgnoredDirs::read(&self.root)?;
        files.retain(|path| !state::in_dx_dirs(Path::new(path)) && !ignored.ignores_file(path));
        Ok(Listing { files, git })
    }

    fn git_listing(&self) -> Result<Option<GitListing>, PathIoError> {
        let failed = |source| PathIoError::List {
            path: self.root.clone(),
            source,
        };
        if !holds_git_entry(&self.root).map_err(failed)? {
            return Ok(None);
        }
        let mut git = capture::git_isolated(&self.root);
        if let Some(parent) = self
            .root
            .canonicalize()
            .ok()
            .and_then(|dir| dir.parent().map(Path::to_path_buf))
        {
            let _ceiling = git.env("GIT_CEILING_DIRECTORIES", parent);
        }
        let listed = self
            .run_ls_files(git, &["-t", "--cached", "--others", "--exclude-standard"])
            .map_err(|error| failed(io::Error::other(error)))?;
        Ok(Some(split_tagged(&listed)))
    }

    fn run_ls_files(&self, mut git: Command, which: &[&str]) -> Result<Vec<u8>, RunError> {
        (self.configure)(&mut git);
        let out = capture::run_checked(
            git.args(["ls-files", "-z"]).args(which),
            capture::DEFAULT_TIMEOUT,
        )?;
        Ok(out.stdout)
    }
}

fn holds_git_entry(root: &Path) -> io::Result<bool> {
    let entry = root.join(".git");
    let Some(found) = if_exists(fs::symlink_metadata(&entry))? else {
        return Ok(false);
    };
    Ok(!found.is_dir() || if_exists(fs::symlink_metadata(entry.join("HEAD")))?.is_some())
}

fn split_tagged(listed: &[u8]) -> GitListing {
    let (mut tracked, mut untracked) = (Vec::new(), Vec::new());
    for entry in listed.split_inclusive(|byte| *byte == 0) {
        if let Some(path) = entry.strip_prefix(b"? ") {
            untracked.extend_from_slice(path);
        } else {
            tracked.extend_from_slice(entry.get(2..).unwrap_or_default());
        }
    }
    GitListing { tracked, untracked }
}

fn paths(listed: &[u8]) -> impl Iterator<Item = String> {
    listed
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
}

#[cfg(test)]
pub(crate) fn empty_configs() -> Vec<(&'static str, &'static str)> {
    dx_generate::tools_gen::TOOL_CONFIGS
        .iter()
        .flat_map(|config| config.shipped)
        .map(|entry| (entry.1, ""))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::{tempdir, write};
    use std::thread;

    #[test]
    fn a_settled_tree_lists_the_files_once_until_it_forgets() {
        let root = tempdir("dx-source-tree-settled-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let tree = SourceTree::settled(root.path());
        assert_eq!(tree.listing().unwrap().files, ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        assert_eq!(tree.listing().unwrap().files, ["a.py"]);
        tree.forget();
        assert_eq!(tree.listing().unwrap().files, ["a.py", "b.py"]);
    }

    #[test]
    fn a_changing_tree_lists_the_files_on_every_read() {
        let root = tempdir("dx-source-tree-changing-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let tree = SourceTree::changing(root.path());
        assert_eq!(tree.listing().unwrap().files, ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        assert_eq!(tree.listing().unwrap().files, ["a.py", "b.py"]);
    }

    #[test]
    fn threads_share_one_listing() {
        let root = tempdir("dx-source-tree-threads-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let tree = SourceTree::settled(root.path());
        assert_eq!(tree.listing().unwrap().files, ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        let seen = thread::scope(|scope| {
            scope
                .spawn(|| tree.listing().unwrap().files.clone())
                .join()
                .unwrap()
        });
        assert_eq!(seen, ["a.py"]);
    }

    #[test]
    fn a_settled_tree_reads_the_build_files_and_dependency_sets_once_until_it_forgets() {
        let root = tempdir("dx-source-tree-facts-");
        write(root.path(), "app/BUILD.bazel", "# one\n").unwrap();
        write(
            root.path(),
            MODULE_FILE,
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//:Cargo.lock\", cargo_toml = \"//:Cargo.toml\")\n",
        )
        .unwrap();
        let tree = SourceTree::settled(root.path());
        let texts = |held: &SourceTree| -> Vec<(String, String)> {
            held.build_files()
                .unwrap()
                .iter()
                .map(|build| (build.rel.clone(), build.text.clone().unwrap()))
                .collect()
        };
        let names = |held: &SourceTree| -> Vec<String> {
            held.dependency_sets()
                .unwrap()
                .map(|registry| registry.sets.iter().map(|set| set.name.clone()).collect())
                .unwrap_or_default()
        };
        assert_eq!(
            texts(&tree),
            [("app/BUILD.bazel".to_owned(), "# one\n".to_owned())]
        );
        assert_eq!(names(&tree), ["crates"]);
        write(root.path(), "app/BUILD.bazel", "# two\n").unwrap();
        write(root.path(), MODULE_FILE, "module(name = \"app\")\n").unwrap();
        assert_eq!(
            texts(&tree),
            [("app/BUILD.bazel".to_owned(), "# one\n".to_owned())]
        );
        assert_eq!(names(&tree), ["crates"]);
        tree.forget();
        assert_eq!(
            texts(&tree),
            [("app/BUILD.bazel".to_owned(), "# two\n".to_owned())]
        );
        assert_eq!(names(&tree), Vec::<String>::new());
    }

    #[test]
    fn a_settled_tree_plans_the_generated_files_once_until_it_forgets() {
        let root = tempdir("dx-source-tree-generated-");
        write(root.path(), "MODULE.bazel", "").unwrap();
        write(root.path(), "pkg/notes.txt", "").unwrap();
        let configs = empty_configs();
        let tree = SourceTree::settled(root.path());
        let (first, synced) = tree.sync_generated(&configs);
        synced.unwrap();
        assert_ne!(first.written, Vec::<String>::new());
        let (second, synced_again) = tree.sync_generated(&configs);
        synced_again.unwrap();
        assert_eq!(second, SyncReport::default());
        let planned = tree.generated(&configs).unwrap();
        for (rel, bytes) in planned.iter() {
            assert_eq!(fs::read(root.path().join(rel)).unwrap(), *bytes, "{rel}");
        }
        write(root.path(), "pkg/a.py", "").unwrap();
        assert_eq!(tree.generated(&configs).unwrap(), planned);
        tree.forget();
        assert_ne!(tree.generated(&configs).unwrap(), planned);
    }

    #[test]
    fn a_failed_sync_reports_what_it_removed_and_forgets() {
        let root = tempdir("dx-source-tree-failed-sync-");
        write(root.path(), "MODULE.bazel", "").unwrap();
        let configs = empty_configs();
        let tree = SourceTree::settled(root.path());
        tree.sync_generated(&configs).1.unwrap();
        let planned = tree.generated(&configs).unwrap();
        write(root.path(), "pkg/a.py", "").unwrap();
        assert_eq!(tree.generated(&configs).unwrap(), planned);
        write(root.path(), ".dx/stray", "").unwrap();
        let bases = root.path().join(dx_generate::bases_dir());
        fs::remove_dir_all(&bases).unwrap();
        dx_testing::write(&bases, "in the way");
        let (report, synced) = tree.sync_generated(&configs);
        drop(synced.unwrap_err());
        assert_eq!(report.deleted, [".dx/stray"]);
        assert_ne!(tree.generated(&configs).unwrap(), planned);
    }

    #[test]
    fn a_repository_lists_tracked_and_untracked_files_apart() {
        let dir = tempdir("dx-source-tree-tracked-");
        let root = dir.path();
        dx_test_git::init_main(root, root);
        for rel in [".gitignore", "a.py", "gone.py", "sub/b c.py"] {
            write(root, rel, "*.log\n").unwrap();
        }
        let _added = dx_test_git::git_ok(root, root, &["add", "."]);
        fs::remove_file(root.join("gone.py")).unwrap();
        for rel in ["new.py", "sub/n\u{e9}w.py", "noise.log"] {
            write(root, rel, "").unwrap();
        }
        let listing = SourceTree::settled(root).listing().unwrap();
        assert_eq!(
            listing.files,
            [
                ".gitignore",
                "a.py",
                "gone.py",
                "new.py",
                "sub/b c.py",
                "sub/n\u{e9}w.py"
            ]
        );
        let git = listing.git.as_ref().unwrap();
        assert_eq!(
            paths(&git.tracked).collect::<Vec<_>>(),
            [".gitignore", "a.py", "gone.py", "sub/b c.py"]
        );
        assert_eq!(
            paths(&git.untracked).collect::<Vec<_>>(),
            ["new.py", "sub/n\u{e9}w.py"]
        );
    }

    #[test]
    fn a_folder_or_a_deleted_file_named_build_is_no_build_file() {
        let dir = tempdir("dx-source-tree-build-folder-");
        let root = dir.path();
        dx_test_git::init_main(root, root);
        for rel in ["app/BUILD.bazel", "folder/BUILD", "gone/BUILD"] {
            write(root, rel, "").unwrap();
        }
        let _added = dx_test_git::git_ok(root, root, &["add", "."]);
        for rel in ["folder/BUILD", "gone/BUILD"] {
            fs::remove_file(root.join(rel)).unwrap();
        }
        fs::create_dir_all(root.join("folder/BUILD")).unwrap();
        let tree = SourceTree::changing(root);
        assert_eq!(
            tree.listing().unwrap().files,
            ["app/BUILD.bazel", "folder/BUILD", "gone/BUILD"]
        );
        let builds = tree.build_files().unwrap();
        let read: Vec<(&str, Result<&str, &str>)> = builds
            .iter()
            .map(|build| {
                let text = build.text.as_deref().map_err(String::as_str);
                (build.rel.as_str(), text)
            })
            .collect();
        assert_eq!(read, [("app/BUILD.bazel", Ok(""))]);
    }

    #[test]
    fn a_repository_git_cannot_read_is_an_error_not_a_walk() {
        let dir = tempdir("dx-source-tree-refused-");
        let root = dir.path();
        dx_test_git::init_main(root, root);
        write(root, ".git/config", "[").unwrap();
        let error = SourceTree::settled(root).listing().unwrap_err().to_string();
        assert!(error.contains("bad config"), "{error}");
    }

    #[test]
    fn a_walked_tree_has_no_git_listing() {
        let root = tempdir("dx-source-tree-walked-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let listing = SourceTree::settled(root.path()).listing().unwrap();
        assert!(listing.git.is_none());
    }

    #[test]
    fn a_listing_leaves_out_what_bazel_ignores_and_reports_a_file_it_cannot_read() {
        let dir = tempdir("dx-source-tree-ignored-");
        let root = dir.path();
        for rel in ["a.py", "app/dist/a.py", "app/dist.py", "vendor/a.py"] {
            write(root, rel, "").unwrap();
        }
        write(root, "REPO.bazel", "ignore_directories([\"**/dist*\"])\n").unwrap();
        write(root, ".bazelignore", "vendor\n").unwrap();
        let tree = SourceTree::changing(root);
        assert_eq!(
            tree.listing().unwrap().files,
            [".bazelignore", "REPO.bazel", "a.py", "app/dist.py"]
        );
        write(root, "REPO.bazel", "ignore_directories(DIRS)\n").unwrap();
        assert_eq!(
            tree.listing().unwrap_err().path(),
            root.join("REPO.bazel").as_path()
        );
    }
}
