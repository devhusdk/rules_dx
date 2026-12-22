use dx_process_core::lifecycle;
use dx_process_core::owned_dir::OwnedDir;
use std::env;
use std::ffi::OsStr;
use std::process::{Command, ExitCode};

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
    let base = env::temp_dir();
    let home = OwnedDir::create(&base, "dx-cargo-home")
        .map_err(|error| format!("cannot create a cargo home in {}: {error}", base.display()))?;
    let mut command = Command::new(&cargo);
    let _args = command.args(env::args_os().skip(1));
    if let Some(dir) = env::var_os("BUILD_WORKING_DIRECTORY") {
        let _dir = command.current_dir(dir);
    }
    for (key, _) in env::vars_os().filter(|(key, _)| leaks_into_resolution(key)) {
        let _removed = command.env_remove(key);
    }
    let _configured = command
        .env("CARGO_HOME", home.path())
        .env("RUSTC", rustc)
        .env("CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS", "fallback");
    let exit = lifecycle::run_command_streamed(&command);
    let cleaned = home.close();
    let exit = exit.map_err(|error| format!("cannot run {}: {error}", cargo.display()))?;
    cleaned.map_err(|error| {
        format!(
            "cannot remove the cargo home in {}: {error}",
            base.display()
        )
    })?;
    Ok(exit
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from))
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
