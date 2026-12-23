use crate::dune::{FIXED_LIBRARY_DEFAULT, encode_prefix};
use dx_process_core::lifecycle::run_command_streamed;
use std::env;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Command;

pub(crate) const NAME: &str = "dx-ocaml-compile";

pub(crate) fn is_compile(argv0: &OsStr) -> bool {
    Path::new(argv0).file_stem() == Some(OsStr::new(NAME))
}

pub(crate) fn prefix_map(existing: Option<String>, cwd: &Path) -> String {
    let entry = format!("/dx/root={}", encode_prefix(cwd));
    match existing.filter(|map| !map.is_empty()) {
        Some(map) => format!("{map}:{entry}"),
        None => entry,
    }
}

pub(crate) fn run(args: Vec<OsString>) -> Result<i32, String> {
    let compiler = env::var_os("DX_OCAML_COMPILER")
        .ok_or_else(|| format!("{NAME}: DX_OCAML_COMPILER is not set"))?;
    let cwd =
        env::current_dir().map_err(|error| format!("{NAME}: no working directory: {error}"))?;
    let map = prefix_map(env::var("BUILD_PATH_PREFIX_MAP").ok(), &cwd);
    let exit = run_command_streamed(
        Command::new(&compiler)
            .args(FIXED_LIBRARY_DEFAULT)
            .args(args)
            .env("BUILD_PATH_PREFIX_MAP", map),
    )
    .map_err(|error| format!("{NAME}: cannot run {}: {error}", compiler.to_string_lossy()))?;
    Ok(exit.code().unwrap_or(1))
}
