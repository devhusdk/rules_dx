use std::fs;
use std::fs::File;
use std::io::{self, BufRead as _, BufReader, ErrorKind, Read as _};
use std::path::{Component, Path};
use std::time;

use dx_error::code::ErrorCode;
use dx_path::state;

use super::WorktreeError;
use super::git::{self, Files};
use super::host::Host;
use super::ops::{
    SLOT_BAZELRC_LIMIT, USER_BAZELRC, WORKTREE_INCLUDE, open_regular, read_bounded, user_bazelrc,
    without_slot_block,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keep {
    Dirty,
    Ignored,
    Missing,
    NoCheckout,
    Operation,
    Unpushed,
}

impl Keep {
    pub(crate) const fn code(self) -> &'static str {
        self.error_code().name()
    }

    pub(crate) const fn error_code(self) -> ErrorCode {
        match self {
            Self::Missing | Self::NoCheckout => ErrorCode::NotACheckout,
            Self::Operation => ErrorCode::OperationInProgress,
            Self::Dirty => ErrorCode::DirtySlot,
            Self::Ignored => ErrorCode::IgnoredFiles,
            Self::Unpushed => ErrorCode::UnpushedCommits,
        }
    }

    pub(crate) const fn holder_gone(self) -> &'static str {
        match self {
            Self::Missing => "holder gone, its directory is missing",
            Self::NoCheckout => "holder gone, the checkout has no .git",
            Self::Operation => "holder gone, a rebase, merge or cherry-pick is in progress",
            Self::Dirty => "holder gone, tree has uncommitted changes",
            Self::Ignored => "holder gone, tree has ignored files",
            Self::Unpushed => "holder gone, commits are not pushed",
        }
    }

    pub(crate) const fn next_step(self) -> &'static str {
        match self {
            Self::Missing => {
                "is missing; move its directory back, or pass --force to give up the staged changes and commits that git still has of it"
            }
            Self::NoCheckout => {
                "has no .git, so dx cannot tell what it holds; move what you need out of it or pass --force"
            }
            Self::Operation => {
                "has a rebase, merge, cherry-pick, revert or bisect in progress; finish or abort it, or pass --force"
            }
            Self::Dirty => {
                "has uncommitted changes, here or in a submodule, or files marked --assume-unchanged or --skip-worktree, whose changes git hides; commit them or pass --force"
            }
            Self::Ignored => {
                "has ignored files, here or in a submodule, that would be deleted; move them out or pass --force"
            }
            Self::Unpushed => {
                "has commits on no remote, or a submodule with a stash or with commits on no remote branch; push or drop them, or pass --force"
            }
        }
    }

    pub(crate) const fn reason(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::NoCheckout => "no checkout",
            Self::Operation => "operation in progress",
            Self::Dirty => "dirty",
            Self::Ignored => "ignored files",
            Self::Unpushed => "unpushed",
        }
    }
}

type Unpushed = fn(&Path, &dyn Fn() -> Option<i32>) -> Result<u64, WorktreeError>;

pub(crate) fn keep(host: &dyn Host, main: &Path, checkout: &Path) -> Option<Keep> {
    kept(host, main, checkout, git::unpushed)
}

pub(crate) fn keep_on_reuse(host: &dyn Host, main: &Path, checkout: &Path) -> Option<Keep> {
    kept(host, main, checkout, git::unbranched)
}

fn kept(host: &dyn Host, main: &Path, checkout: &Path, unpushed: Unpushed) -> Option<Keep> {
    let stop = || host.interrupted();
    match fs::symlink_metadata(checkout) {
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return kept_by_git(main, checkout, &stop);
        }
        Err(_) => return Some(Keep::NoCheckout),
    }
    if fs::symlink_metadata(checkout.join(".git")).is_err() {
        return Some(Keep::NoCheckout);
    }
    if !matches!(git::operation_in_progress(checkout, &stop), Ok(false)) {
        return Some(Keep::Operation);
    }
    if let Some(found) = kept_files(main, checkout, &stop) {
        return Some(found);
    }
    let submodules_pushed = || {
        git::admin_dir(checkout)
            .is_some_and(|dir| matches!(git::submodules_pushed(&dir, &stop), Ok(true)))
    };
    if !matches!(unpushed(checkout, &stop), Ok(0)) || !submodules_pushed() {
        return Some(Keep::Unpushed);
    }
    None
}

fn kept_by_git(main: &Path, checkout: &Path, stop: &dyn Fn() -> Option<i32>) -> Option<Keep> {
    let nothing_left = match git::registered(main, checkout) {
        Ok(None) => true,
        Ok(Some(admin)) => matches!(git::holds_work(&admin, stop), Ok(false)),
        Err(_) => false,
    };
    (!nothing_left).then_some(Keep::Missing)
}

fn kept_files(main: &Path, checkout: &Path, stop: &dyn Fn() -> Option<i32>) -> Option<Keep> {
    match git::files(checkout, stop) {
        Ok(Files::Clean) => {}
        Ok(Files::Ignored(entries)) => {
            if !all_disposable(main, checkout, &entries) {
                return Some(Keep::Ignored);
            }
        }
        Ok(Files::Dirty) | Err(_) => return Some(Keep::Dirty),
    }
    let Ok(unwatched) = git::unwatched(checkout, stop) else {
        return Some(Keep::Dirty);
    };
    // Why: a sparse checkout marks the files it leaves out as skip-worktree, and those are not on disk.
    if unwatched
        .files
        .iter()
        .any(|name| fs::symlink_metadata(checkout.join(name)).is_ok())
    {
        return Some(Keep::Dirty);
    }
    // Why: `git status` shows neither a submodule's ignored files nor any file in a submodule directory that is not
    // checked out. Once a commit without the submodule is checked out, `git clean` deletes all of them.
    unwatched.submodules.iter().find_map(|name| {
        let path = checkout.join(name);
        if path.join(".git").is_file() {
            return kept_files(&main.join(name), &path, stop);
        }
        // A `.git` directory here is a whole repository, whose branches would be deleted too.
        (!is_empty_or_gone(&path)).then_some(Keep::Ignored)
    })
}

fn is_empty_or_gone(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(mut children) => children.next().is_none(),
        Err(error) => error.kind() == ErrorKind::NotFound,
    }
}

fn all_disposable(main: &Path, checkout: &Path, entries: &[String]) -> bool {
    let local = state::local_dir(Path::new(""));
    let mut left = Vec::new();
    for entry in entries {
        let path = Path::new(entry.trim_end_matches('/'));
        if path == Path::new(state::PRESET) {
            continue;
        }
        if path == Path::new(state::DX_DIR) && holds_dx_state_only(&checkout.join(path), &local) {
            continue;
        }
        if let Ok(inside) = path.strip_prefix(&local) {
            if !rebuilt_local(&checkout.join(&local), inside) {
                return false;
            }
        } else if let Ok(toward) = local.strip_prefix(path) {
            if !holds_only(&checkout.join(path), toward)
                || !rebuilt_local(&checkout.join(&local), Path::new(""))
            {
                return false;
            }
        } else {
            left.push(entry);
        }
    }
    if left.is_empty() {
        return true;
    }
    let patterns = main.join(WORKTREE_INCLUDE);
    if !patterns.is_file() {
        return false;
    }
    let Ok(copied) = git::included(checkout, &patterns) else {
        return false;
    };
    left.iter()
        .all(|entry| copied.contains(entry) && unchanged_copy(main, checkout, entry.as_str()))
}

fn holds_dx_state_only(dx: &Path, local: &Path) -> bool {
    let Ok(children) = fs::read_dir(dx) else {
        return false;
    };
    let preset = Path::new(state::PRESET).file_name();
    children.into_iter().all(|child| {
        child.is_ok_and(|found| {
            let name = found.file_name();
            Some(name.as_os_str()) == preset
                || (local.file_name() == Some(name.as_os_str())
                    && rebuilt_local(&found.path(), Path::new("")))
        })
    })
}

fn rebuilt_local(local: &Path, inside: &Path) -> bool {
    match inside.components().next() {
        None => fs::read_dir(local).is_ok_and(|mut children| {
            children.all(|child| {
                child.is_ok_and(|found| {
                    found
                        .file_name()
                        .to_str()
                        .is_some_and(|name| rebuilt_local_name(local, name))
                })
            })
        }),
        Some(Component::Normal(name)) => name
            .to_str()
            .is_some_and(|name| rebuilt_local_name(local, name)),
        Some(_) => false,
    }
}

fn rebuilt_local_name(local: &Path, name: &str) -> bool {
    !state::USER_ENTRIES.iter().any(|entry| {
        *entry == name || dx_atomic_fs::is_staging_sibling(&local.join(entry), &local.join(name))
    })
}

fn holds_only(dir: &Path, toward: &Path) -> bool {
    let mut current = dir.to_path_buf();
    for step in toward.components() {
        let Ok(children) = fs::read_dir(&current) else {
            return false;
        };
        let names: Result<Vec<_>, _> = children
            .map(|child| child.map(|found| found.file_name()))
            .collect();
        if !names.is_ok_and(|found| matches!(found.as_slice(), [only] if only == step.as_os_str()))
        {
            return false;
        }
        current.push(step);
    }
    true
}

fn unchanged_copy(main: &Path, checkout: &Path, relative: &str) -> bool {
    let original = main.join(relative);
    let copy = checkout.join(relative);
    let Ok(to) = fs::symlink_metadata(&copy) else {
        return false;
    };
    if !to.is_file() {
        return false;
    }
    if relative == USER_BAZELRC {
        let expected = match user_bazelrc(&original) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
            Err(_) => return false,
        };
        return read_bounded(&copy, SLOT_BAZELRC_LIMIT)
            .and_then(|found| without_slot_block(&copy, &found))
            .is_ok_and(|user| user == expected);
    }
    open_regular(&original)
        .and_then(|(source, len)| {
            Ok(len == to.len() && same_content(source, File::open(&copy)?, len)?)
        })
        .unwrap_or(false)
}

fn same_content(source: File, copy: File, len: u64) -> io::Result<bool> {
    let mut left = BufReader::new(source.take(len));
    let mut right = BufReader::new(copy.take(len));
    loop {
        let (ours, theirs) = (left.fill_buf()?, right.fill_buf()?);
        let step = ours.len().min(theirs.len());
        if step == 0 {
            return Ok(ours.is_empty() && theirs.is_empty());
        }
        if ours.get(..step) != theirs.get(..step) {
            return Ok(false);
        }
        left.consume(step);
        right.consume(step);
    }
}

pub(crate) fn touched_within(host: &dyn Host, checkout: &Path, secs: u64) -> bool {
    last_touched(host, checkout).is_none_or(|used| host.now().saturating_sub(used) < secs)
}

fn last_touched(host: &dyn Host, checkout: &Path) -> Option<u64> {
    let admin = git::admin_dir(checkout)?;
    let tracked = git::tracked(checkout, &|| host.interrupted()).ok()?;
    let committed = git::head_committed(checkout)?;
    ["HEAD", "index", "logs/HEAD"]
        .iter()
        .map(|name| admin.join(name))
        .chain(tracked)
        .filter_map(|path| modified(&path))
        .chain([committed])
        .max()
}

fn modified(path: &Path) -> Option<u64> {
    fs::symlink_metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(time::UNIX_EPOCH)
        .ok()
        .map(|elapsed| elapsed.as_secs())
}
