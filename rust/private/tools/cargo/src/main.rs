//! Runs the hermetic cargo with the hermetic rustc and an empty `CARGO_HOME`.

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::PathBuf;
use std::process::{self, Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

const CARGO: &str = env!("DX_CARGO");
const RUSTC: &str = env!("DX_RUSTC");

/// Host variables that only shape how cargo reaches a registry, not what it resolves.
const TRANSPORT_PREFIXES: [&str; 2] = ["CARGO_HTTP_", "CARGO_NET_"];

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("cargo wrapper: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, String> {
    let runfiles =
        runfiles::Runfiles::create().map_err(|error| format!("cannot open runfiles: {error}"))?;
    let tool = |key: &str| {
        runfiles
            .rlocation(key)
            .filter(|path| path.exists())
            .ok_or_else(|| format!("{key} is not in the runfiles"))
    };
    let cargo = tool(CARGO)?;
    let rustc = tool(RUSTC)?;
    let dir = match env::var_os("BUILD_WORKING_DIRECTORY") {
        Some(dir) => PathBuf::from(dir),
        None => env::current_dir().map_err(|error| format!("no working directory: {error}"))?,
    };
    let home = fresh_home()?;
    let mut command = Command::new(&cargo);
    for (key, _) in env::vars_os() {
        if leaks_into_resolution(&key) {
            let _removed = command.env_remove(key);
        }
    }
    let status = command
        .current_dir(dir)
        .args(env::args_os().skip(1))
        .env("CARGO_HOME", &home)
        .env("RUSTC", rustc)
        .env("CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS", "fallback")
        .status();
    let cleaned = fs::remove_dir_all(&home);
    let status = status.map_err(|error| format!("cannot run {}: {error}", cargo.display()))?;
    cleaned.map_err(|error| format!("cannot remove {}: {error}", home.display()))?;
    Ok(status
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from))
}

/// An empty `CARGO_HOME`, so no host cargo config reaches the lock.
fn fresh_home() -> Result<PathBuf, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let home = env::temp_dir().join(format!("dx-cargo-home-{}-{nanos}", process::id()));
    fs::create_dir(&home).map_err(|error| format!("cannot create {}: {error}", home.display()))?;
    Ok(home)
}

fn leaks_into_resolution(key: &OsStr) -> bool {
    let Some(key) = key.to_str() else {
        return false;
    };
    let cargo_config = key.starts_with("CARGO_")
        && !TRANSPORT_PREFIXES
            .iter()
            .any(|prefix| key.starts_with(prefix));
    cargo_config || matches!(key, "RUSTC_WRAPPER" | "RUSTC_WORKSPACE_WRAPPER")
}
