//! Runs a quality plan: stages files in scratch directories, spawns each tool and captures what it printed.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

mod engine;
pub mod launcher;
pub mod oci;
pub mod schema;
/// The scratch directories a spawn runs in.
pub mod scratch;
mod spawn;
#[cfg(test)]
mod tests;
pub mod wrapper;

pub use engine::{ExecError, crash_line};
use engine::{TIMEOUT, execute};
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

const USAGE: &str = "usage: quality_exec --plan PLAN.json --capture CAPTURE.json";

/// The sorted, deduplicated parent directories of `files` as a comma-separated TOML string list, or `None` when no file has a parent.
///
/// Literal strings keep a Windows scratch root byte-identical inside the list, so captured argv still tokenizes to `${scratch}`.
#[inline]
#[must_use]
pub fn quoted_parent_dirs<'path, I>(files: I) -> Option<String>
where
    I: IntoIterator<Item = &'path Path>,
{
    let mut dirs: Vec<String> = files
        .into_iter()
        .filter_map(Path::parent)
        .map(|dir| dir.to_string_lossy().into_owned())
        .filter(|dir| !dir.is_empty())
        .collect();
    dirs.sort();
    dirs.dedup();
    if dirs.is_empty() {
        return None;
    }
    let quoted: Vec<String> = dirs
        .iter()
        .map(|dir| {
            if dir.contains('\'') {
                format!("\"{}\"", dir.replace('\\', "\\\\").replace('"', "\\\""))
            } else {
                format!("'{dir}'")
            }
        })
        .collect();
    Some(quoted.join(", "))
}

/// Returns `template` with `${scratch}`, `${scratch_json}`, `${scratch_parent}` and `${execroot}` replaced by the scratch root, the scratch root escaped for a JSON string, its parent directory and the exec root.
#[inline]
#[must_use]
pub fn expanded(template: &str, scratch: &str, exec_root: &str) -> String {
    let parent = Path::new(scratch)
        .parent()
        .map_or("", |dir| dir.to_str().unwrap_or(""));
    template
        .replace(schema::SCRATCH_PARENT, parent)
        .replace(schema::SCRATCH_JSON, &json_escaped(scratch))
        .replace(schema::SCRATCH, scratch)
        .replace(schema::EXECROOT, exec_root)
}

fn slash_escaped(text: &str) -> String {
    json_escaped(text).replace('/', "\\/")
}

fn json_escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Returns captured tool output with the scratch `root` replaced by `${scratch}`, and by `${scratch_json}` or `${scratch_json_slashes}` where a JSON string holds it escaped.
///
/// A Windows root is also replaced in its forward-slash form, which some tools (flatc's `-M` output) print; it detokenizes to the root's own separators, which Windows reads as the same path.
#[inline]
#[must_use]
pub fn tokenized(bytes: &[u8], root: &str) -> Vec<u8> {
    let escaped = json_escaped(root);
    let slashed = slash_escaped(root);
    let with_slashes = if slashed == escaped {
        bytes.to_vec()
    } else {
        replaced(bytes, &slashed, schema::SCRATCH_JSON_SLASHES)
    };
    let once = if escaped == root {
        with_slashes
    } else {
        replaced(&with_slashes, &escaped, schema::SCRATCH_JSON)
    };
    let twice = replaced(&once, root, schema::SCRATCH);
    let forward = root.replace('\\', "/");
    if forward == root {
        twice
    } else {
        replaced(&twice, &forward, schema::SCRATCH)
    }
}

/// Returns captured tool output with the tokens of [`tokenized`] replaced by the scratch `root` of this run.
#[inline]
#[must_use]
pub fn detokenized(bytes: &[u8], root: &str) -> Vec<u8> {
    let with_slashes = replaced(bytes, schema::SCRATCH_JSON_SLASHES, &slash_escaped(root));
    let once = replaced(&with_slashes, schema::SCRATCH_JSON, &json_escaped(root));
    replaced(&once, schema::SCRATCH, root)
}

/// Returns `bytes` with every occurrence of `from` replaced by `to`.
#[inline]
#[must_use]
pub fn replaced(bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
    let needle = from.as_bytes();
    if needle.is_empty() {
        return bytes.to_vec();
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((first, tail)) = rest.split_first() {
        if let Some(after) = rest.strip_prefix(needle) {
            out.extend_from_slice(to.as_bytes());
            rest = after;
        } else {
            out.push(*first);
            rest = tail;
        }
    }
    out
}

fn parse(args: &[String]) -> Result<(String, String), String> {
    let mut plan = None;
    let mut capture = None;
    let mut remaining = args.iter();
    while let Some(arg) = remaining.next() {
        let slot = match arg.as_str() {
            "--plan" => &mut plan,
            "--capture" => &mut capture,
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        };
        *slot = Some(
            remaining
                .next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value\n{USAGE}"))?,
        );
    }
    match (plan, capture) {
        (Some(plan_path), Some(capture_path)) => Ok((plan_path, capture_path)),
        _ => Err(USAGE.to_owned()),
    }
}

/// Runs the plan in `plan_path` from `exec_root`, keeps its scratch directories under `scratch_parent`, and writes the capture to `capture_path`.
///
/// # Errors
///
/// Returns exec's own message when the plan or its files cannot be read, a spawn fails or times out, or the capture cannot be written.
#[inline]
pub fn run_files(
    plan_path: &Path,
    capture_path: &Path,
    exec_root: &Path,
    scratch_parent: &Path,
) -> Result<(), ExecError> {
    let bytes = fs::read(plan_path)
        .map_err(|err| ExecError(format!("cannot read {}: {err}", plan_path.display())))?;
    let plan = schema::Plan::from_json(&bytes).map_err(|err| ExecError(err.to_string()))?;
    let capture = execute(&plan, exec_root, scratch_parent, TIMEOUT)?;
    fs::write(capture_path, capture.to_json())
        .map_err(|err| ExecError(format!("cannot write {}: {err}", capture_path.display())))
}

fn run(args: &[String]) -> Result<(), String> {
    let (plan_path, capture_path) = parse(args)?;
    let exec_root = env::current_dir().map_err(|err| format!("current dir: {err}"))?;
    run_files(
        Path::new(&plan_path),
        Path::new(&capture_path),
        &exec_root,
        &env::temp_dir(),
    )
    .map_err(|err| err.to_string())
}

/// Runs the command line and returns the process exit code.
#[inline]
#[must_use]
pub fn run_cli(args: &[String]) -> i32 {
    match run(args) {
        Ok(()) => 0,
        Err(message) => {
            drop(writeln!(io::stderr(), "quality_exec: {message}"));
            1
        }
    }
}
