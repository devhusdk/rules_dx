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
    replaced, schema, scratch, scrubbed, sorted_json, tokenized, wrapper,
};
use std::env;
use std::fs;
use std::path::Path;

const USAGE: &str = "usage: quality_exec --plan PLAN.json --capture CAPTURE.json [--plan PLAN.json --capture CAPTURE.json]...";

fn parse(args: &[String]) -> Result<Vec<(String, String)>, String> {
    let mut plans = Vec::new();
    let mut captures = Vec::new();
    let mut remaining = args.iter();
    while let Some(arg) = remaining.next() {
        let paths = match arg.as_str() {
            "--plan" => &mut plans,
            "--capture" => &mut captures,
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        };
        paths.push(
            remaining
                .next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value\n{USAGE}"))?,
        );
    }
    if plans.is_empty() || plans.len() != captures.len() {
        return Err(USAGE.to_owned());
    }
    Ok(plans.into_iter().zip(captures).collect())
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
    let pairs = parse(args)?;
    let exec_root = env::current_dir().map_err(|err| format!("current dir: {err}"))?;
    let scratch_parent = env::temp_dir();
    pairs.iter().try_for_each(|pair| {
        run_files(
            Path::new(&pair.0),
            Path::new(&pair.1),
            &exec_root,
            &scratch_parent,
        )
        .map_err(|err| err.to_string())
    })
}

#[inline]
#[must_use]
pub fn run_cli(args: &[String]) -> i32 {
    quality_worker::main_with("quality_exec", run, args)
}
