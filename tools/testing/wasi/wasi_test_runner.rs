extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use std::env::{self, VarError};
use std::io::{self, Write as _};
use std::process::ExitCode;

fn var(name: &str) -> Result<String, String> {
    env::var(name).map_err(|error| format!("{name} must hold the WASI test wiring: {error}"))
}

fn names(name: &str) -> Result<BTreeSet<String>, String> {
    serde_json::from_str(&var(name)?)
        .map_err(|error| format!("{name} must be a JSON list: {error}"))
}

fn guest_env() -> Result<BTreeMap<String, String>, String> {
    names("DX_WASI_ENV")?
        .into_iter()
        .filter_map(|name| match env::var(&name) {
            Ok(value) => Some(Ok((name, value))),
            Err(VarError::NotPresent) => None,
            Err(error) => Some(Err(format!("cannot pass {name} to the test: {error}"))),
        })
        .collect()
}

fn run() -> Result<i32, String> {
    let module = dx_testing::rlocation(&var("DX_TEST_BINARY")?)
        .map_err(|error| format!("cannot find the test module: {error}"))?;
    let runtime = dx_testing::resolve_runfiles(&var("DX_WASI_RUNTIME")?);
    let env = guest_env()?;
    let data = names("DX_WASI_DATA")?;
    let mut args: Vec<String> = env::args().skip(1).collect();
    let filter = var("DX_WASI_FILTER_ARGUMENT")?;
    if !filter.is_empty() {
        args.extend(env::var(filter).ok().filter(|value| !value.is_empty()));
    }
    wasi_run::run_and_print(&runtime, &module, &args, &env, &data)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(error) => {
            drop(writeln!(io::stderr(), "{error}"));
            ExitCode::FAILURE
        }
    }
}
