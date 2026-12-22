use crate::WorktreeError;
use crate::git;
use crate::host::Host;
use crate::keep::unchanged_copy;
use crate::written;
use std::fs;
use std::fs::File;
use std::io::Read as _;
use std::io::{self, ErrorKind};
use std::path::Path;

use super::{
    SLOT_BAZELRC_LIMIT, SLOT_RC_BEGIN, SLOT_RC_END, USER_BAZELRC, USER_BAZELRC_LIMIT,
    WORKTREE_INCLUDE,
};

pub(crate) fn copy_includes(
    host: &dyn Host,
    main: &Path,
    dest: &Path,
) -> Result<usize, WorktreeError> {
    let patterns = main.join(WORKTREE_INCLUDE);
    if !patterns.is_file() {
        return Ok(0);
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
    let ignored = if matched.is_empty() {
        String::new()
    } else {
        git::run_with_input(main, &["check-ignore", "-z", "--stdin"], matched.as_bytes())?
    };
    let mut copied = Vec::new();
    for relative in ignored.split('\0').filter(|name| !name.is_empty()) {
        let from = main.join(relative);
        if !from.is_file() {
            continue;
        }
        let to = dest.join(relative);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(WorktreeError::from)?;
        }
        if relative == USER_BAZELRC {
            let user = user_bazelrc(&from).map_err(WorktreeError::from)?;
            let _written = write_slot_bazelrc(host, dest, &user)?;
        } else {
            let _unused9 = fs::copy(&from, &to).map_err(WorktreeError::from)?;
        }
        copied.push(relative);
    }
    let main_rc_absent = fs::symlink_metadata(main.join(USER_BAZELRC))
        .is_err_and(|error| error.kind() == ErrorKind::NotFound);
    if main_rc_absent && write_only_slot_settings(host, dest, &patterns)? {
        copied.push(USER_BAZELRC);
    }
    written::remember(dest, &copied).map_err(WorktreeError::from)?;
    Ok(copied.len())
}

pub(super) fn refresh_slot_bazelrc(
    host: &dyn Host,
    main: &Path,
    dest: &Path,
) -> Result<(), WorktreeError> {
    let patterns = main.join(WORKTREE_INCLUDE);
    if !patterns.is_file() {
        return Ok(());
    }
    let to = dest.join(USER_BAZELRC);
    match fs::symlink_metadata(&to) {
        Ok(meta) if meta.is_file() => {
            let text = read_bounded(&to, SLOT_BAZELRC_LIMIT).map_err(WorktreeError::from)?;
            let user = without_slot_block(&to, &text).map_err(WorktreeError::from)?;
            if slot_takes_user_bazelrc(dest, &patterns) {
                let ours = unchanged_copy(host, main, dest, USER_BAZELRC, &written::copies(dest));
                let _written = write_slot_bazelrc(host, dest, &user)?;
                if ours {
                    written::remember(dest, &[USER_BAZELRC]).map_err(WorktreeError::from)?;
                }
            }
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            if write_only_slot_settings(host, dest, &patterns)? {
                written::remember(dest, &[USER_BAZELRC]).map_err(WorktreeError::from)?;
            }
            Ok(())
        }
        Ok(_) => Ok(()),
        Err(error) => Err(WorktreeError::from(error)),
    }
}

pub(super) fn write_only_slot_settings(
    host: &dyn Host,
    dest: &Path,
    patterns: &Path,
) -> Result<bool, WorktreeError> {
    let to = dest.join(USER_BAZELRC);
    dx_atomic_fs::write_scratch(&to, b"").map_err(WorktreeError::from)?;
    if slot_takes_user_bazelrc(dest, patterns) && write_slot_bazelrc(host, dest, "")? {
        return Ok(true);
    }
    fs::remove_file(&to).map_err(WorktreeError::from)?;
    Ok(false)
}

pub(super) fn write_slot_bazelrc(
    host: &dyn Host,
    dest: &Path,
    user: &str,
) -> Result<bool, WorktreeError> {
    let to = dest.join(USER_BAZELRC);
    dx_atomic_fs::write_scratch(&to, user.as_bytes()).map_err(WorktreeError::from)?;
    let block = host.slot_rc(dest);
    if block.is_empty() {
        return Ok(false);
    }
    dx_atomic_fs::write_scratch(&to, with_slot_block(&block, user).as_bytes())
        .map_err(WorktreeError::from)?;
    Ok(true)
}

pub(super) fn slot_takes_user_bazelrc(dest: &Path, patterns: &Path) -> bool {
    git::included(dest, patterns).is_ok_and(|names| names.iter().any(|name| name == USER_BAZELRC))
        && git::run(dest, &["check-ignore", "--quiet", USER_BAZELRC]).is_ok()
}

pub(super) fn with_slot_block(block: &[String], user: &str) -> String {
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
    let text = read_bounded(from, USER_BAZELRC_LIMIT)?;
    Ok(without_output_base(&without_slot_block(from, &text)?))
}

pub(crate) fn read_bounded(path: &Path, limit: u64) -> io::Result<String> {
    let too_large = || {
        io::Error::new(
            ErrorKind::InvalidData,
            format!("{} is larger than {limit} bytes", path.display()),
        )
    };
    let (file, len) = open_regular(path)?;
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
