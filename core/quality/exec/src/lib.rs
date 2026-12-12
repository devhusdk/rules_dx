#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

mod engine;
mod semanticdb;
#[cfg(test)]
mod tests;

pub use engine::ExecError;
use engine::{TIMEOUT, execute};
use quality_exec_schema::{Os, spawn};
pub use quality_exec_schema::{
    Root, crash_line, detokenized, env_key, expanded, file_url, launcher, oci, quoted_parent_dirs,
    replaced, schema, scratch, scrubbed, tokenized, wrapper,
};
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

const USAGE: &str = "usage: quality_exec --plan PLAN.json --capture CAPTURE.json";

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
