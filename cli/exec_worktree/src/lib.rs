extern crate alloc;

use std::env;
use std::io::Write;
use std::path::Path;

use dx_error::code::ErrorCode;
use dx_exec_core::common::Env;
use dx_plan::args::Invocation;
use dx_worktree::WorktreeError;
use dx_worktree::hook::Kind;
use dx_worktree::host::SYSTEM;
use dx_worktree::pool::{Pool, Who, cache_base};

mod add;
mod event;
mod hook;
mod invocation;
mod list;
mod prune;
mod release;
#[cfg(test)]
mod tests;

pub use hook::{hook_kind, run_worktree_hook};

use add::add;
use event::{fail, finish};
use hook::{bazel_hook, read_stdin, run_hook};
use invocation::{misplaced_flag, path_only_output};
use list::{list, path};
use prune::prune;
use release::release;

enum Failed {
    Error(WorktreeError),
    Exit(i32),
}

impl From<WorktreeError> for Failed {
    fn from(error: WorktreeError) -> Self {
        Self::Error(error)
    }
}

impl From<i32> for Failed {
    fn from(code: i32) -> Self {
        Self::Exit(code)
    }
}

fn env_var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

fn open_pool(dir: &Path) -> Result<Pool, WorktreeError> {
    let base = cache_base(&env_var)?;
    Pool::open(dir, &base)
}

#[inline]
#[must_use]
pub fn execute_clean_disk(invocation: &Invocation, env: Env<'_>) -> i32 {
    let Env {
        workspace,
        out,
        err,
        ..
    } = env;
    let result = prune(invocation, workspace, &SYSTEM, out);
    conclude(invocation, out, err, result)
}

fn conclude(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    result: Result<i32, Failed>,
) -> i32 {
    match result {
        Ok(code) => finish(out, invocation, code),
        Err(Failed::Exit(code)) => code,
        Err(Failed::Error(error)) => fail(invocation, out, err, &error),
    }
}

#[inline]
pub fn execute_worktree(requested: &Invocation, env: Env<'_>) -> i32 {
    let workspace = env.workspace;
    let out = env.out;
    let err = env.err;
    let host = SYSTEM;
    let who = Who::from_env(&env_var);
    let mut words: Vec<&str> = requested.targets.iter().map(String::as_str).collect();
    if words.is_empty() {
        words.push("list");
    }
    let verb = words.first().copied().unwrap_or("list");
    if let Some(flag) = misplaced_flag(requested, verb) {
        let error = WorktreeError::usage(
            ErrorCode::InvalidArguments,
            &format!("option {flag:?} is not supported by dx worktree {verb}"),
        );
        return fail(requested, out, err, &error);
    }
    let invocation = &*path_only_output(requested);
    if let ["hook", word] = *words.as_slice()
        && let Some(kind) = Kind::from_word(word)
    {
        if kind == Kind::Bazel {
            return bazel_hook(workspace, &[], err);
        }
        let stdin = read_stdin();
        return run_hook(kind, &stdin, workspace, &host, &who, out, err);
    }
    let result = match *words.as_slice() {
        ["add", branch] => add(invocation, workspace, &host, &who, branch, out, err),
        ["release"] => release(invocation, workspace, &host, &who, None, out),
        ["release", path] => release(invocation, workspace, &host, &who, Some(path), out),
        ["list"] => list(invocation, workspace, &host, out),
        ["path", branch] => path(invocation, workspace, branch, out),
        _ => Err(Failed::Error(WorktreeError::usage(
            ErrorCode::InvalidArguments,
            "want one of: add, release, list, path, hook",
        ))),
    };
    conclude(invocation, out, err, result)
}
