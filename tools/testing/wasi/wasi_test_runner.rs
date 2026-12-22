extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use std::env;
use std::io::{self, Write as _};
use std::process::ExitCode;

fn var(name: &str) -> Result<String, String> {
    env::var(name).map_err(|error| format!("{name} must hold the WASI test wiring: {error}"))
}

fn run() -> Result<i32, String> {
    let module = dx_testing::resolve_runfiles(&var("DX_WASI_MODULE")?);
    let runtime = dx_testing::resolve_runfiles(&var("DX_WASI_RUNTIME")?);
    let env: BTreeMap<String, String> = serde_json::from_str(&var("DX_WASI_ENV")?)
        .map_err(|error| format!("DX_WASI_ENV must be a JSON object: {error}"))?;
    let data: BTreeSet<String> = serde_json::from_str(&var("DX_WASI_DATA")?)
        .map_err(|error| format!("DX_WASI_DATA must be a JSON list: {error}"))?;
    let mut args: Vec<String> = env::args().skip(1).collect();
    if let Some(filter) = env::var("TESTBRIDGE_TEST_ONLY")
        .ok()
        .filter(|filter| !filter.is_empty())
    {
        args.push(filter);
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
