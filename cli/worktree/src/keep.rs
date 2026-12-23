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
    SLOT_BAZELRC_LIMIT, WORKTREE_INCLUDE, open_regular, read_bounded, split_slot_block,
    user_bazelrc,
};
use super::written::{self, Copies};

const NAMED_FILES: usize = 10;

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
    pub(crate) const fn code(self) -> ErrorCode {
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
    if let Some(found) = kept_files(host, main, checkout, &stop) {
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

fn kept_files(
    host: &dyn Host,
    main: &Path,
    checkout: &Path,
    stop: &dyn Fn() -> Option<i32>,
) -> Option<Keep> {
    match git::files(checkout, stop) {
        Ok(Files::Clean) => {}
        Ok(Files::Ignored(entries)) => {
            if !left_by_person(host, main, checkout, &entries).is_empty() {
                return Some(Keep::Ignored);
            }
        }
        Ok(Files::Dirty) | Err(_) => return Some(Keep::Dirty),
    }
    let Ok(hidden) = git::hidden_from_status(checkout, stop) else {
        return Some(Keep::Dirty);
    };
    // Why: a sparse checkout marks the files it leaves out as skip-worktree, and those are not on disk.
    if hidden
        .files
        .iter()
        .any(|name| fs::symlink_metadata(checkout.join(name)).is_ok())
    {
        return Some(Keep::Dirty);
    }
    // Why: `git status` hides a submodule's ignored and stray files; `git clean` deletes them once a commit lacks it.
    hidden.submodules.iter().find_map(|name| {
        let path = checkout.join(name);
        if path.join(".git").is_file() {
            return kept_files(host, &main.join(name), &path, stop);
        }
        (!is_empty_or_gone(&path)).then_some(Keep::Ignored)
    })
}

pub(crate) fn is_empty_or_gone(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(mut children) => children.next().is_none(),
        Err(error) => error.kind() == ErrorKind::NotFound,
    }
}

pub(crate) fn refusal(host: &dyn Host, main: &Path, checkout: &Path, kept: Keep) -> String {
    let step = kept.next_step();
    if kept != Keep::Ignored {
        return step.to_owned();
    }
    let files = blocking_files(host, main, checkout);
    let (named, more) = files.split_at(files.len().min(NAMED_FILES));
    match (named, more.len()) {
        ([], _) => step.to_owned(),
        (_, 0) => format!("{step}: {}", named.join(", ")),
        (_, count) => format!("{step}: {} and {count} more", named.join(", ")),
    }
}

fn blocking_files(host: &dyn Host, main: &Path, checkout: &Path) -> Vec<String> {
    let stop = || host.interrupted();
    let mut found = match git::files(checkout, &stop) {
        Ok(Files::Ignored(entries)) => left_by_person(host, main, checkout, &entries),
        Ok(Files::Clean | Files::Dirty) | Err(_) => Vec::new(),
    };
    let submodules = git::hidden_from_status(checkout, &stop)
        .map(|hidden| hidden.submodules)
        .unwrap_or_default();
    for name in submodules {
        let path = checkout.join(&name);
        if path.join(".git").is_file() {
            let inside = blocking_files(host, &main.join(&name), &path);
            found.extend(
                inside
                    .iter()
                    .map(|file| format!("{}/{file}", name.display())),
            );
        } else if !is_empty_or_gone(&path) {
            found.push(format!("{}/", name.display()));
        }
    }
    found
}

fn left_by_person(
    host: &dyn Host,
    main: &Path,
    checkout: &Path,
    entries: &[String],
) -> Vec<String> {
    let mut left = Vec::new();
    for entry in entries {
        let path = Path::new(entry.trim_end_matches('/'));
        if path == Path::new(state::PRESET) {
            continue;
        }
        if path == Path::new(state::DX_DIR) || path.starts_with(state::KEPT_DIR) {
            left.extend(files_under(checkout, entry).into_iter().filter(|file| {
                !Path::new(file).starts_with(state::PRESET) && !written::old_state(checkout, file)
            }));
        } else if let Ok(inside) = path.strip_prefix(state::LOCAL_DIR) {
            left.extend(user_local(checkout, inside));
        } else if Path::new(state::LOCAL_DIR).starts_with(path) {
            left.extend(beside_local(checkout));
            left.extend(user_local(checkout, Path::new("")));
        } else {
            left.push(entry.clone());
        }
    }
    if left.is_empty() {
        return left;
    }
    let patterns = main.join(WORKTREE_INCLUDE);
    let included = if patterns.is_file() {
        git::included(checkout, &patterns).unwrap_or_default()
    } else {
        Vec::new()
    };
    let copies = written::copies(checkout).unwrap_or_default();
    left.iter()
        .flat_map(|entry| {
            // Why: git names a wholly ignored directory only once, so the copies in it are looked up one by one.
            if entry.ends_with('/') && included.iter().any(|name| name.starts_with(entry)) {
                files_under(checkout, entry)
            } else {
                vec![entry.clone()]
            }
        })
        .filter(|file| {
            !(included.contains(file) && unchanged_copy(host, main, checkout, file, &copies))
        })
        .collect()
}

fn files_under(checkout: &Path, entry: &str) -> Vec<String> {
    let name = entry.trim_end_matches('/');
    let is_dir =
        fs::symlink_metadata(checkout.join(name)).is_ok_and(|meta| meta.file_type().is_dir());
    if !is_dir {
        return vec![name.to_owned()];
    }
    children(checkout, name).map_or_else(
        || vec![format!("{name}/")],
        |found| {
            found
                .iter()
                .flat_map(|child| files_under(checkout, &format!("{name}/{child}")))
                .collect()
        },
    )
}

fn children(checkout: &Path, dir: &str) -> Option<Vec<String>> {
    let mut names = fs::read_dir(checkout.join(dir))
        .ok()?
        .map(|child| child.map(|found| found.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    names.sort_unstable();
    Some(names)
}

fn beside_local(checkout: &Path) -> Vec<String> {
    let whole = || vec![format!("{}/", state::CACHE_DIR)];
    children(checkout, state::CACHE_DIR).map_or_else(whole, |found| {
        found
            .iter()
            .map(|child| format!("{}/{child}", state::CACHE_DIR))
            .filter(|path| path != state::LOCAL_DIR)
            .map(|path| {
                if checkout.join(&path).is_dir() {
                    format!("{path}/")
                } else {
                    path
                }
            })
            .collect()
    })
}

fn user_local(checkout: &Path, inside: &Path) -> Vec<String> {
    let local = state::local_dir(checkout);
    let names = match inside.components().next() {
        None if fs::symlink_metadata(&local).is_err() => Vec::new(),
        None => match children(checkout, state::LOCAL_DIR) {
            Some(names) => names,
            None => return vec![format!("{}/", state::LOCAL_DIR)],
        },
        Some(Component::Normal(name)) => vec![name.to_string_lossy().into_owned()],
        Some(_) => return vec![format!("{}/", state::LOCAL_DIR)],
    };
    names
        .iter()
        .filter(|name| !rebuilt_local_name(&local, name))
        .flat_map(|name| files_under(checkout, &format!("{}/{name}", state::LOCAL_DIR)))
        .collect()
}

pub(crate) fn rebuilt_local_name(local: &Path, name: &str) -> bool {
    !state::USER_ENTRIES.iter().any(|entry| {
        *entry == name || dx_atomic_fs::is_staging_sibling(&local.join(entry), &local.join(name))
    })
}

fn unchanged_copy(
    host: &dyn Host,
    main: &Path,
    checkout: &Path,
    relative: &str,
    copies: &Copies,
) -> bool {
    let original = main.join(relative);
    let copy = checkout.join(relative);
    let Ok(to) = fs::symlink_metadata(&copy) else {
        return false;
    };
    if !to.is_file() {
        return false;
    }
    let recorded = copies.get(relative).map(String::as_str);
    if relative == state::USER_BAZELRC {
        return read_bounded(&copy, SLOT_BAZELRC_LIMIT)
            .is_ok_and(|text| unchanged_bazelrc(host, &original, checkout, &text, recorded));
    }
    open_regular(&original)
        .and_then(|(source, len)| {
            if recorded.is_some() && recorded == Some(&dx_digest::sha256_file_hex(&copy)?) {
                return Ok(true);
            }
            Ok(len == to.len() && same_content(source, File::open(&copy)?, len)?)
        })
        .unwrap_or(false)
}

pub(crate) fn unchanged_bazelrc(
    host: &dyn Host,
    original: &Path,
    checkout: &Path,
    text: &str,
    recorded: Option<&str>,
) -> bool {
    let expected = match user_bazelrc(original) {
        Ok(found) => Some(found),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(_) => return false,
    };
    let Ok((block, user)) = split_slot_block(&checkout.join(state::USER_BAZELRC), text) else {
        return false;
    };
    if recorded == Some(&dx_digest::sha256_hex(text.as_bytes())) {
        return expected.is_some() || user.is_empty();
    }
    if user != expected.unwrap_or_default() {
        return false;
    }
    if block.is_empty() {
        return true;
    }
    let settings = host.slot_rc(checkout);
    if recorded.is_some() {
        return block == settings;
    }
    // Why: without a record, a setting that the checkout's rc made when dx wrote the file may be missing here.
    let mut rest = settings.iter();
    block.iter().all(|line| rest.any(|setting| setting == line))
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
