//! Runs the hermetic cargo with the hermetic rustc and an empty `CARGO_HOME`.

use dx_process_core::lifecycle::{self, CleanupBudget, EnvPolicy, StreamOutcome, StreamSpec};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::iter;
use std::path::PathBuf;
use std::process::{self, ExitCode};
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

fn open_runfiles() -> io::Result<dx_path::Resolver> {
    let resolved = dx_path::Resolver::for_environment();
    if env::var_os("RUNFILES_MANIFEST_FILE").is_some_and(|value| !value.is_empty()) {
        return resolved;
    }
    resolved.or_else(|error| {
        env::current_exe()
            .and_then(|exe| dx_path::Resolver::for_executable(&exe))
            .map_err(|_unlocated| error)
    })
}

fn run() -> Result<ExitCode, String> {
    let resolver = open_runfiles().map_err(|error| format!("cannot open runfiles: {error}"))?;
    let tool = |key: &str| {
        resolver
            .lookup(key)
            .ok()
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
    let mut vars: Vec<(OsString, OsString)> = env::vars_os()
        .filter(|(key, _)| !leaks_into_resolution(key))
        .collect();
    vars.extend([
        (OsString::from("CARGO_HOME"), home.clone().into_os_string()),
        (OsString::from("RUSTC"), rustc.into_os_string()),
        (
            OsString::from("CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS"),
            OsString::from("fallback"),
        ),
    ]);
    let argv = iter::once(cargo.clone().into_os_string())
        .chain(env::args_os().skip(1))
        .collect();
    let spec = StreamSpec::new(
        argv,
        dir,
        EnvPolicy::Controlled { vars },
        lifecycle::stream_group(),
    );
    let outcome = lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None);
    let cleaned = fs::remove_dir_all(&home);
    let outcome = outcome.map_err(|error| format!("cannot run {}: {error}", cargo.display()))?;
    cleaned.map_err(|error| format!("cannot remove {}: {error}", home.display()))?;
    let code = if let StreamOutcome::Exited(exit) = outcome {
        exit.code()
    } else {
        None
    };
    Ok(code
        .and_then(|code| u8::try_from(code).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from))
}

/// An empty `CARGO_HOME`, so no host cargo config reaches the lock.
fn fresh_home() -> Result<PathBuf, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let home = env::temp_dir().join(format!("dx-cargo-home-{}-{nanos}", process::id()));
    fs::create_dir_all(&home)
        .map_err(|error| format!("cannot create {}: {error}", home.display()))?;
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
