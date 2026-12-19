use alloc::sync::Arc;
use core::fmt;
use dx_path::state;
use dx_process_core::capture;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;

type Configure = dyn Fn(&mut Command) + Send + Sync;

pub struct SourceTree {
    configure: Box<Configure>,
    keeps: bool,
    listing: Mutex<Option<Arc<Listing>>>,
    root: PathBuf,
}

#[derive(Debug)]
pub(crate) struct Listing {
    pub files: Vec<String>,
    pub untracked: Option<Vec<u8>>,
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
            keeps,
            listing: Mutex::new(None),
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
        *self.held() = None;
    }

    pub(crate) fn git(&self) -> Command {
        let mut git = capture::git(&self.root);
        (self.configure)(&mut git);
        git
    }

    pub(crate) fn listing(&self) -> Arc<Listing> {
        let mut held = self.held();
        if let Some(listing) = held.as_ref() {
            return Arc::clone(listing);
        }
        let listing = Arc::new(self.list());
        if self.keeps {
            *held = Some(Arc::clone(&listing));
        }
        listing
    }

    fn held(&self) -> MutexGuard<'_, Option<Arc<Listing>>> {
        self.listing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn list(&self) -> Listing {
        let (mut files, untracked) = match self.git_listing() {
            Some((tracked, untracked)) => {
                let mut files: Vec<String> = paths(&tracked).collect();
                files.extend(paths(&untracked));
                (files, Some(untracked))
            }
            None => (dx_tree_digest::walk(&self.root, false, &[]), None),
        };
        files.sort();
        let ignored = bazelignore(&self.root);
        files.retain(|path| {
            path != state::DX_DIR
                && !path.starts_with(".dx/")
                && !ignored.iter().any(|dir| {
                    path.strip_prefix(dir.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
                })
        });
        Listing { files, untracked }
    }

    fn git_listing(&self) -> Option<(Vec<u8>, Vec<u8>)> {
        if !self.root.join(".git").exists() {
            return None;
        }
        let (tracked, untracked) = thread::scope(|scope| {
            let tracked = scope.spawn(|| self.ls_files(&["--cached"]));
            let untracked = self.ls_files(&["--others", "--exclude-standard"]);
            (tracked.join().ok().flatten(), untracked)
        });
        Some((tracked?, untracked?))
    }

    fn ls_files(&self, which: &[&str]) -> Option<Vec<u8>> {
        let mut git = capture::git_isolated(&self.root);
        if let Some(parent) = self
            .root
            .canonicalize()
            .ok()
            .and_then(|dir| dir.parent().map(Path::to_path_buf))
        {
            let _ceiling = git.env("GIT_CEILING_DIRECTORIES", parent);
        }
        (self.configure)(&mut git);
        let out = capture::run_checked(
            git.args(["ls-files", "-z"]).args(which),
            capture::DEFAULT_TIMEOUT,
        )
        .ok()?;
        Some(out.stdout)
    }
}

fn paths(listed: &[u8]) -> impl Iterator<Item = String> {
    listed
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
}

fn bazelignore(root: &Path) -> Vec<String> {
    let text = fs::read_to_string(root.join(".bazelignore")).unwrap_or_default();
    text.lines()
        .map(|line| line.trim().trim_end_matches('/'))
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.trim_start_matches("./").to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::{tempdir, write};

    #[test]
    fn a_settled_tree_lists_the_files_once_until_it_forgets() {
        let root = tempdir("dx-source-tree-settled-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let tree = SourceTree::settled(root.path());
        assert_eq!(tree.listing().files, ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        assert_eq!(tree.listing().files, ["a.py"]);
        tree.forget();
        assert_eq!(tree.listing().files, ["a.py", "b.py"]);
    }

    #[test]
    fn a_changing_tree_lists_the_files_on_every_read() {
        let root = tempdir("dx-source-tree-changing-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let tree = SourceTree::changing(root.path());
        assert_eq!(tree.listing().files, ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        assert_eq!(tree.listing().files, ["a.py", "b.py"]);
    }

    #[test]
    fn threads_share_one_listing() {
        let root = tempdir("dx-source-tree-threads-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let tree = SourceTree::settled(root.path());
        assert_eq!(tree.listing().files, ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        let seen =
            thread::scope(|scope| scope.spawn(|| tree.listing().files.clone()).join().unwrap());
        assert_eq!(seen, ["a.py"]);
    }

    #[test]
    fn a_walked_tree_has_no_untracked_list() {
        let root = tempdir("dx-source-tree-walked-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        assert_eq!(SourceTree::settled(root.path()).listing().untracked, None);
    }
}
