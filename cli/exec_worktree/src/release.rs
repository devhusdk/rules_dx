use std::io::Write;
use std::path::{Path, PathBuf};

use dx_exec_core::common::emit_event;
use dx_output::OutputMode;
use dx_plan::args::Invocation;
use dx_worktree::WorktreeError;
use dx_worktree::host::Host;
use dx_worktree::ops::{self, Released};
use dx_worktree::pool::{Pool, Who};

use crate::event::{simple_event, start, warning_events, write_line};
use crate::invocation::quiet_text;
use crate::{Failed, open_pool};

pub(crate) fn release_target(path: Option<&str>, workspace: &Path, run_dir: &Path) -> PathBuf {
    path.map_or_else(
        || workspace.to_path_buf(),
        |given| {
            let candidate = PathBuf::from(given);
            if candidate.is_absolute() {
                candidate
            } else {
                run_dir.join(candidate)
            }
        },
    )
}

pub(crate) fn release_pool(workspace: &Path, target: &Path) -> Result<Pool, WorktreeError> {
    if !workspace.exists()
        && let Some(pool) = Pool::open_slot(target)
    {
        return Ok(pool);
    }
    open_pool(workspace)
}

pub(crate) fn slot_number(path: &str, target: &Path) -> Option<u32> {
    if path.is_empty() || !path.bytes().all(|byte| byte.is_ascii_digit()) || target.exists() {
        return None;
    }
    path.parse().ok()
}

pub(crate) fn slot_target(
    path: Option<&str>,
    target: PathBuf,
    slot_path: impl Fn(u32) -> PathBuf,
) -> PathBuf {
    path.and_then(|text| slot_number(text, &target))
        .map_or(target, slot_path)
}

pub(crate) fn release(
    invocation: &Invocation,
    workspace: &Path,
    host: &dyn Host,
    who: &Who,
    path: Option<&str>,
    out: &mut dyn Write,
) -> Result<i32, Failed> {
    let cwd = dx_process::current_directory().unwrap_or_else(|_| workspace.to_path_buf());
    let mut target = release_target(path, workspace, &cwd);
    let gone = !workspace.exists();
    let pool = release_pool(workspace, &target)?;
    target = slot_target(path, target, |slot| pool.slot_path(slot));
    if !gone {
        let _claim = ops::claim(&pool, host, who, workspace)?;
    }
    let released = ops::release(&pool, host, who, &target, invocation.force)?;
    release_output(out, invocation, &released)?;
    Ok(0)
}

pub(crate) fn release_output(
    out: &mut dyn Write,
    invocation: &Invocation,
    released: &Released,
) -> Result<(), i32> {
    start(out, invocation, "default")?;
    if invocation.output == OutputMode::Json {
        warning_events(out, invocation, &released.warnings)?;
        emit_event(
            out,
            &simple_event(
                "release",
                released.slot,
                &released.path,
                released.branch.clone(),
                if released.removed { "removed" } else { "free" },
            ),
        )?;
        return Ok(());
    }
    if quiet_text(invocation) {
        return Ok(());
    }
    for warning in &released.warnings {
        write_line(out, &format!("dx worktree: {}", warning.message))?;
    }
    match (released.removed, released.slot) {
        (true, _) => write_line(
            out,
            &format!("dx worktree: removed {}", released.path.display()),
        )?,
        (false, Some(slot)) if released.already_free => {
            write_line(out, &format!("dx worktree: slot {slot} is already free"))?;
        }
        (false, Some(slot)) => write_line(
            out,
            &format!(
                "dx worktree: released slot {slot} at {}",
                released.path.display()
            ),
        )?,
        (false, None) => {}
    }
    Ok(())
}
