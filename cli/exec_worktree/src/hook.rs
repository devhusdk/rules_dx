use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::Path;

use dx_error::code::ErrorCode;
use dx_exec_core::failure::report_next;
use dx_process::rc;
use dx_worktree::bazel;
use dx_worktree::hook::Kind;
use dx_worktree::host::{Host, SYSTEM};
use dx_worktree::ops::{Added, Released, Warning};
use dx_worktree::pool::{Pool, Who, lease_for_dir};
use dx_worktree::{WorktreeError, hook};

use crate::event::write_line;
use crate::{env_var, open_pool};

pub(crate) fn read_stdin() -> String {
    io::read_to_string(io::stdin()).unwrap_or_default()
}

#[must_use]
#[inline]
pub fn hook_kind<S>(args: &[S]) -> Option<(Kind, Vec<String>)>
where
    S: AsRef<OsStr>,
{
    let (Some(command), Some(sub), Some(word)) = (args.first(), args.get(1), args.get(2)) else {
        return None;
    };
    let rest = args.get(3..).unwrap_or_default();
    if command.as_ref() != "worktree" || sub.as_ref() != "hook" {
        return None;
    }
    let kind = word.as_ref().to_str().and_then(Kind::from_word)?;
    match rest.split_first() {
        None => Some((kind, Vec::new())),
        Some((dashes, tail)) if kind == Kind::Bazel && dashes.as_ref() == "--" => {
            let owned = tail
                .iter()
                .map(|arg| arg.as_ref().to_string_lossy().into_owned())
                .collect();
            Some((kind, owned))
        }
        Some(_) => None,
    }
}

#[inline]
pub fn run_worktree_hook(
    kind: Kind,
    bazel_args: &[String],
    workspace: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if kind == Kind::Bazel {
        return bazel_hook(workspace, bazel_args, err);
    }
    let stdin = read_stdin();
    if kind == Kind::Guard {
        return guard_hook(&stdin, &Who::from_env(&env_var), out, err);
    }
    rc::configure_real(workspace);
    let who = Who::from_env(&env_var);
    run_hook(kind, &stdin, workspace, &SYSTEM, &who, out, err)
}

pub(crate) fn bazel_hook(dir: &Path, bazel_args: &[String], err: &mut dyn Write) -> i32 {
    if let Some(reason) = bazel::refusal(dir, bazel_args) {
        dx_output::write_stderr(err, format_args!("dx: refused: {reason}\n"));
        return bazel::REFUSED_EXIT;
    }
    0
}

pub(crate) fn warn_lines(err: &mut dyn Write, warnings: &[Warning]) {
    for warning in warnings {
        dx_output::write_stderr(err, format_args!("dx worktree: {}\n", warning.message));
    }
}

pub(crate) fn create_output(out: &mut dyn Write, err: &mut dyn Write, added: &Added) -> i32 {
    warn_lines(err, &added.warnings);
    match write_line(out, &added.path.to_string_lossy()) {
        Ok(()) => 0,
        Err(exit) => exit,
    }
}

pub(crate) fn remove_output(err: &mut dyn Write, released: Option<&Released>) -> i32 {
    if let Some(slot) = released {
        warn_lines(err, &slot.warnings);
    }
    0
}

pub(crate) fn run_hook(
    kind: Kind,
    stdin: &str,
    workspace: &Path,
    host: &dyn Host,
    who: &Who,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if kind == Kind::Guard {
        guard_hook(stdin, who, out, err)
    } else if kind == Kind::Create {
        pool_hook(kind, stdin, workspace, err, |pool, input, sink| {
            hook::create(pool, host, who, input).map(|added| create_output(out, sink, &added))
        })
    } else if kind == Kind::Stop {
        pool_hook(kind, stdin, workspace, err, |pool, input, _| {
            hook::stop(pool, host, who, input).map(|_| 0i32)
        })
    } else if kind == Kind::Remove {
        pool_hook(kind, stdin, workspace, err, |pool, input, sink| {
            hook::remove(pool, host, who, input)
                .map(|released| remove_output(sink, released.as_ref()))
        })
    } else {
        bazel_hook(workspace, &[], err)
    }
}

pub(crate) fn guard_hook(stdin: &str, who: &Who, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let input = match hook::parse(stdin) {
        Ok(input) => input,
        Err(error) => {
            dx_output::write_stderr(
                err,
                format_args!("dx worktree: hook guard: {error}; command not checked\n"),
            );
            return 0;
        }
    };
    let verdict = hook::guard(&input, who, &lease_for_dir);
    if let hook::Guard::Block(line) = verdict {
        dx_output::write_stderr(err, format_args!("{line}\n"));
        dx_process::pre_exec_code()
    } else if let hook::Guard::Rewrite(output) = verdict {
        write_line(out, &output.to_string()).map_or_else(|exit| exit, |()| 0i32)
    } else {
        0
    }
}

pub(crate) fn pool_hook(
    kind: Kind,
    stdin: &str,
    workspace: &Path,
    err: &mut dyn Write,
    op: impl FnOnce(&Pool, &serde_json::Value, &mut dyn Write) -> Result<i32, WorktreeError>,
) -> i32 {
    let input = match hook::parse(stdin) {
        Ok(input) => input,
        Err(error) => return hook_error(err, &error),
    };
    if hook::ignored(kind, &input) {
        return 0;
    }
    let dir = hook::cwd(&input).unwrap_or_else(|| workspace.to_path_buf());
    match open_pool(&dir).and_then(|pool| op(&pool, &input, &mut *err)) {
        Ok(code) => code,
        Err(error) if kind != Kind::Create && hook::bypass(&input) => {
            dx_output::write_stderr(
                err,
                format_args!(
                    "dx worktree: warning: {error}
"
                ),
            );
            0
        }
        Err(error) => hook_error(err, &error),
    }
}

pub(crate) fn hook_error(err: &mut dyn Write, error: &WorktreeError) -> i32 {
    dx_output::write_stderr(err, format_args!("dx: {}: {error}\n", error.code));
    if let Some(code) = ErrorCode::parse(error.code) {
        report_next(err, code);
    }
    dx_process::operational_code()
}
