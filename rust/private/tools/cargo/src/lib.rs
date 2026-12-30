use dx_process_core::lifecycle;
use dx_process_core::owned_dir::OwnedDir;
use std::env;
use std::ffi::{OsStr, OsString};
use std::process::Command;

const TRANSPORT_PREFIXES: [&str; 2] = ["CARGO_HTTP_", "CARGO_NET_"];

const USAGE: &str = "usage: cargo_run --cargo=PATH --rustc=PATH [CARGO_ARG]...";

const TOOL_ERROR: i32 = 1;

#[must_use]
#[inline]
pub fn run_process(args: &[OsString]) -> i32 {
    match run(args) {
        Ok(code) => code.into(),
        Err(error) => {
            eprintln!("cargo wrapper: {error}");
            TOOL_ERROR
        }
    }
}

fn tool_path<'args>(
    args: &'args [OsString],
    flag: &str,
) -> Option<(&'args str, &'args [OsString])> {
    let (first, rest) = args.split_first()?;
    Some((first.to_str()?.strip_prefix(flag)?, rest))
}

fn run(args: &[OsString]) -> Result<u8, String> {
    let (cargo, after_cargo) = tool_path(args, "--cargo=").ok_or(USAGE)?;
    let (rustc, cargo_args) = tool_path(after_cargo, "--rustc=").ok_or(USAGE)?;
    let base = env::temp_dir();
    let home = OwnedDir::create(&base, "dx-cargo-home")
        .map_err(|error| format!("cannot create a cargo home in {}: {error}", base.display()))?;
    let mut command = Command::new(cargo);
    let _args = command.args(cargo_args);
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
    let exit = exit.map_err(|error| format!("cannot run {cargo}: {error}"))?;
    cleaned.map_err(|error| {
        format!(
            "cannot remove the cargo home in {}: {error}",
            base.display()
        )
    })?;
    Ok(exit.byte())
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
