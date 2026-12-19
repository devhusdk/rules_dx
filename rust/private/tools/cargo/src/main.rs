use dx_process_core::lifecycle;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::PathBuf;
use std::process::{self, Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

const CARGO: &str = env!("DX_CARGO");
const RUSTC: &str = env!("DX_RUSTC");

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
    let resolver = dx_path_resolve::Resolver::for_process()
        .map_err(|error| format!("cannot open runfiles: {error}"))?;
    let tool = |key: &str| {
        resolver
            .lookup(key)
            .ok()
            .filter(|path| path.exists())
            .ok_or_else(|| format!("{key} is not in the runfiles"))
    };
    let cargo = tool(CARGO)?;
    let rustc = tool(RUSTC)?;
    let home = fresh_home()?;
    let mut command = Command::new(&cargo);
    let _args = command.args(env::args_os().skip(1));
    if let Some(dir) = env::var_os("BUILD_WORKING_DIRECTORY") {
        let _dir = command.current_dir(dir);
    }
    for (key, _) in env::vars_os().filter(|(key, _)| leaks_into_resolution(key)) {
        let _removed = command.env_remove(key);
    }
    let _configured = command
        .env("CARGO_HOME", &home)
        .env("RUSTC", rustc)
        .env("CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS", "fallback");
    let exit = lifecycle::run_command_streamed(&command);
    let cleaned = fs::remove_dir_all(&home);
    let exit = exit.map_err(|error| format!("cannot run {}: {error}", cargo.display()))?;
    cleaned.map_err(|error| format!("cannot remove {}: {error}", home.display()))?;
    Ok(exit
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from))
}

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
    key.to_str().is_some_and(|key| {
        let cargo_config = key.starts_with("CARGO_")
            && !TRANSPORT_PREFIXES
                .iter()
                .any(|prefix| key.starts_with(prefix));
        cargo_config || matches!(key, "RUSTC_WRAPPER" | "RUSTC_WORKSPACE_WRAPPER")
    })
}
