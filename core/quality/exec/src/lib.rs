extern crate alloc;

mod engine;
mod host;
mod jacoco;
mod semanticdb;
mod server;
#[cfg(test)]
mod tests;

pub use engine::ExecError;
use engine::{TIMEOUT, execute};
use host::{Backends, Host, Piped};
use quality_exec_schema::{Os, spawn};
pub use quality_exec_schema::{
    Root, crash_line, detokenized, env_key, expanded, file_url, launcher, oci, quoted_parent_dirs,
    replaced, schema, scratch, scrubbed, sorted_json, tokenized, wrapper,
};
use server::Servers;
use std::env;
use std::fs;
use std::io;
use std::path::Path;

const USAGE: &str = "usage: quality_exec [--tools=TOOLS] [--hosted] --plan PLAN.json --capture CAPTURE.json [--plan PLAN.json --capture CAPTURE.json]...";

struct Args {
    hosted: bool,
    pairs: Vec<(String, String)>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut hosted = false;
    let mut plans = Vec::new();
    let mut captures = Vec::new();
    let mut remaining = args.iter();
    while let Some(arg) = remaining.next() {
        let paths = match arg.as_str() {
            "--hosted" => {
                hosted = true;
                continue;
            }
            "--plan" => &mut plans,
            "--capture" => &mut captures,
            tools if tools.starts_with("--tools=") => continue,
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
    Ok(Args {
        hosted,
        pairs: plans.into_iter().zip(captures).collect(),
    })
}

#[inline]
pub fn run_files(
    plan_path: &Path,
    capture_path: &Path,
    exec_root: &Path,
    scratch_parent: &Path,
) -> Result<(), ExecError> {
    run_hosted(plan_path, capture_path, exec_root, scratch_parent, None)
}

fn run_hosted(
    plan_path: &Path,
    capture_path: &Path,
    exec_root: &Path,
    scratch_parent: &Path,
    host: Option<&dyn Host>,
) -> Result<(), ExecError> {
    let bytes = fs::read(plan_path)
        .map_err(|err| ExecError(format!("cannot read {}: {err}", plan_path.display())))?;
    let plan = schema::Plan::from_json(&bytes).map_err(|err| ExecError(err.to_string()))?;
    let capture = execute(&plan, exec_root, scratch_parent, TIMEOUT, host)?;
    fs::write(capture_path, capture.to_json())
        .map_err(|err| ExecError(format!("cannot write {}: {err}", capture_path.display())))
}

fn run(args: &[String], inputs: Option<&quality_worker::Inputs>) -> Result<(), String> {
    let parsed = parse(args)?;
    let exec_root = env::current_dir().map_err(|err| format!("current dir: {err}"))?;
    let scratch_parent = env::temp_dir();
    let piped = parsed
        .hosted
        .then(|| Piped::new(io::BufReader::new(io::stdin()), io::stdout().lock()));
    let backends = Backends {
        hosted: piped.as_ref().map(|pipes| -> &dyn Host { pipes }),
        servers: inputs.map(|inputs| Servers::new(&exec_root, inputs)),
    };
    parsed.pairs.iter().try_for_each(|pair| {
        run_hosted(
            Path::new(&pair.0),
            Path::new(&pair.1),
            &exec_root,
            &scratch_parent,
            Some(&backends),
        )
        .map_err(|err| err.to_string())
    })
}

#[inline]
#[must_use]
pub fn run_cli(args: &[String]) -> i32 {
    quality_worker::main_with("quality_exec", run, args)
}
