use crate::WorktreeError;
use crate::git;
use crate::host::Host;
use crate::keep::unchanged_bazelrc;
use crate::written;
use std::fs::{self, File, Metadata};
use std::io::Read as _;
use std::io::{self, ErrorKind};
use std::path::Path;

use dx_path::state::USER_BAZELRC;

use super::{SLOT_BAZELRC_LIMIT, SLOT_RC_BEGIN, SLOT_RC_END, USER_BAZELRC_LIMIT, WORKTREE_INCLUDE};

pub(crate) fn copy_includes(
    host: &dyn Host,
    main: &Path,
    dest: &Path,
) -> Result<usize, WorktreeError> {
    let included = included_files(main)?;
    let mut copied = Vec::new();
    for relative in &included {
        let from = main.join(relative);
        if !from.is_file() {
            continue;
        }
        let to = dest.join(relative);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(WorktreeError::from)?;
        }
        if let Some(digest) = written::copy(&from, &to).map_err(WorktreeError::from)? {
            copied.push((relative.as_str(), digest));
        }
    }
    if let Some(text) = copy_user_bazelrc(host, main, dest)? {
        copied.push((USER_BAZELRC, dx_digest::sha256_hex(text.as_bytes())));
    }
    written::remember(dest, &copied).map_err(WorktreeError::from)?;
    Ok(copied.len())
}

fn included_files(main: &Path) -> Result<Vec<String>, WorktreeError> {
    if !main.join(WORKTREE_INCLUDE).is_file() {
        return Ok(Vec::new());
    }
    let matched = git::run(
        main,
        &[
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-from=.worktreeinclude",
        ],
    )?;
    if matched.is_empty() {
        return Ok(Vec::new());
    }
    let ignored =
        git::run_with_input(main, &["check-ignore", "-z", "--stdin"], matched.as_bytes())?;
    Ok(ignored
        .split('\0')
        .filter(|name| !name.is_empty() && *name != USER_BAZELRC)
        .map(str::to_owned)
        .collect())
}

fn copy_user_bazelrc(
    host: &dyn Host,
    main: &Path,
    dest: &Path,
) -> Result<Option<String>, WorktreeError> {
    if !ignores_user_bazelrc(dest) {
        return Ok(None);
    }
    let from = main.join(USER_BAZELRC);
    if from.is_file() {
        let (user, source) = user_bazelrc_and_metadata(&from).map_err(WorktreeError::from)?;
        return write_slot_bazelrc(host, dest, &user, &source);
    }
    let absent =
        fs::symlink_metadata(&from).is_err_and(|error| error.kind() == ErrorKind::NotFound);
    if absent {
        write_only_slot_settings(host, dest)
    } else {
        Ok(None)
    }
}

pub(super) fn refresh_slot_bazelrc(
    host: &dyn Host,
    main: &Path,
    dest: &Path,
) -> Result<(), WorktreeError> {
    if !ignores_user_bazelrc(dest) {
        return Ok(());
    }
    let to = dest.join(USER_BAZELRC);
    match fs::symlink_metadata(&to) {
        Ok(meta) if meta.is_file() => {
            let text = read_bounded(&to, SLOT_BAZELRC_LIMIT).map_err(WorktreeError::from)?;
            let user = without_slot_block(&to, &text).map_err(WorktreeError::from)?;
            let copies = written::copies(dest)?;
            let recorded = copies.get(USER_BAZELRC).map(String::as_str);
            let ours = unchanged_bazelrc(host, &main.join(USER_BAZELRC), dest, &text, recorded);
            let next = with_slot_block(&host.slot_rc(dest), &user);
            let source = fs::metadata(main.join(USER_BAZELRC)).ok();
            let wrote = match source.filter(Metadata::is_file) {
                Some(source) => written::replace_private(&to, &text, &next, &source),
                None => written::replace(&to, &text, &next),
            };
            if wrote.map_err(WorktreeError::from)? && ours {
                remember_bazelrc(dest, &next)?;
            }
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            if let Some(text) = write_only_slot_settings(host, dest)? {
                remember_bazelrc(dest, &text)?;
            }
            Ok(())
        }
        Ok(_) => Ok(()),
        Err(error) => Err(WorktreeError::from(error)),
    }
}

fn remember_bazelrc(dest: &Path, text: &str) -> Result<(), WorktreeError> {
    let digest = dx_digest::sha256_hex(text.as_bytes());
    written::remember(dest, &[(USER_BAZELRC, digest)]).map_err(WorktreeError::from)
}

pub(crate) fn write_only_slot_settings(
    host: &dyn Host,
    dest: &Path,
) -> Result<Option<String>, WorktreeError> {
    let to = dest.join(USER_BAZELRC);
    if !written::create(&to, "").map_err(WorktreeError::from)? {
        return Ok(None);
    }
    let text = add_slot_settings(host, dest, "")?.filter(|wrote| !wrote.is_empty());
    if text.is_none() && dx_atomic_fs::holds(&to, b"") {
        fs::remove_file(&to).map_err(WorktreeError::from)?;
    }
    Ok(text)
}

fn write_slot_bazelrc(
    host: &dyn Host,
    dest: &Path,
    user: &str,
    source: &Metadata,
) -> Result<Option<String>, WorktreeError> {
    let to = dest.join(USER_BAZELRC);
    if !written::create_like(&to, user, source).map_err(WorktreeError::from)? {
        return Ok(None);
    }
    add_slot_settings(host, dest, user)
}

fn add_slot_settings(
    host: &dyn Host,
    dest: &Path,
    user: &str,
) -> Result<Option<String>, WorktreeError> {
    let to = dest.join(USER_BAZELRC);
    let text = with_slot_block(&host.slot_rc(dest), user);
    let wrote = written::replace(&to, user, &text).map_err(WorktreeError::from)?;
    Ok(wrote.then_some(text))
}

fn ignores_user_bazelrc(dest: &Path) -> bool {
    git::run(dest, &["check-ignore", "--quiet", USER_BAZELRC]).is_ok()
}

pub(super) fn with_slot_block(block: &[String], user: &str) -> String {
    if block.is_empty() {
        return user.to_owned();
    }
    let mut text = format!("{SLOT_RC_BEGIN}\n");
    for line in block {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(SLOT_RC_END);
    text.push('\n');
    text.push_str(user);
    text
}

pub(crate) fn without_slot_block(path: &Path, text: &str) -> io::Result<String> {
    split_slot_block(path, text).map(|(_, user)| user)
}

pub(crate) fn split_slot_block(path: &Path, text: &str) -> io::Result<(Vec<String>, String)> {
    let mut inside = false;
    let mut block = Vec::new();
    let mut kept = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        match line.trim_end() {
            SLOT_RC_BEGIN => inside = true,
            SLOT_RC_END if inside => inside = false,
            _ if !inside => kept.push_str(line),
            _ => block.push(line.trim_end_matches('\n').to_owned()),
        }
    }
    if inside {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!(
                "{} has a {SLOT_RC_BEGIN:?} line without a {SLOT_RC_END:?} line; delete the begin line or add the end line after dx's settings",
                path.display()
            ),
        ));
    }
    Ok((block, kept))
}

pub(crate) fn open_regular(path: &Path) -> io::Result<(File, u64)> {
    let not_regular = || {
        io::Error::new(
            ErrorKind::InvalidInput,
            format!("{} is not a regular file", path.display()),
        )
    };
    if !fs::metadata(path)?.is_file() {
        return Err(not_regular());
    }
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(not_regular());
    }
    Ok((file, meta.len()))
}

pub(crate) fn user_bazelrc(from: &Path) -> io::Result<String> {
    user_bazelrc_and_metadata(from).map(|(user, _)| user)
}

fn user_bazelrc_and_metadata(from: &Path) -> io::Result<(String, Metadata)> {
    let (file, len) = open_regular(from)?;
    let source = file.metadata()?;
    let text = read_open(from, file, len, USER_BAZELRC_LIMIT)?;
    let user = without_output_base(&without_slot_block(from, &text)?);
    Ok((user, source))
}

pub(crate) fn read_bounded(path: &Path, limit: u64) -> io::Result<String> {
    let (file, len) = open_regular(path)?;
    read_open(path, file, len, limit)
}

fn read_open(path: &Path, file: File, len: u64, limit: u64) -> io::Result<String> {
    let too_large = || {
        io::Error::new(
            ErrorKind::InvalidData,
            format!("{} is larger than {limit} bytes", path.display()),
        )
    };
    if len > limit {
        return Err(too_large());
    }
    let mut text = String::new();
    let _read = file
        .take(limit.saturating_add(1))
        .read_to_string(&mut text)?;
    if u64::try_from(text.len()).map_or(true, |read| read > limit) {
        return Err(too_large());
    }
    Ok(text)
}

pub(super) fn without_output_base(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|line| {
            let mut words = line.split_whitespace();
            let startup = words
                .next()
                .is_some_and(|command| command == "startup" || command.starts_with("startup:"));
            !(startup
                && words.any(|word| word == "--output_base" || word.starts_with("--output_base=")))
        })
        .collect()
}
