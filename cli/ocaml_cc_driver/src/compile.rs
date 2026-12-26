use crate::dune::{FIXED_LIBRARY_DEFAULT, encode_prefix};
use crate::msvc;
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

pub(crate) fn drivers_dir(argv0: &OsStr) -> &Path {
    Path::new(argv0).parent().unwrap_or_else(|| Path::new(""))
}

pub(crate) fn split_env(args: Vec<OsString>) -> (Vec<(String, String)>, Vec<OsString>) {
    let mut rest = args.into_iter().peekable();
    let mut vars = Vec::new();
    while let Some((name, value)) = rest
        .peek()
        .and_then(|arg| arg.to_str()?.strip_prefix("--env=")?.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
    {
        vars.push((name, value));
        let _parsed = rest.next();
    }
    (vars, rest.collect())
}

pub(crate) fn run(argv0: &OsStr, args: Vec<OsString>) -> Result<i32, String> {
    let compiler = env::var_os("DX_OCAML_COMPILER")
        .ok_or_else(|| format!("{NAME}: DX_OCAML_COMPILER is not set"))?;
    let cwd =
        env::current_dir().map_err(|error| format!("{NAME}: no working directory: {error}"))?;
    let map = prefix_map(env::var("BUILD_PATH_PREFIX_MAP").ok(), &cwd);
    let (vars, args) = split_env(args);
    let mut command = if cfg!(windows) {
        let program = cwd.join(&compiler);
        let dirs = [drivers_dir(argv0), drivers_dir(&compiler)];
        let mut command = Command::new(&program);
        let _with_shell = command
            .env("PATH", msvc::search_path(&cwd, &dirs))
            .env("COMSPEC", msvc::command_interpreter()?);
        command
    } else {
        let mut command = Command::new(&compiler);
        let _with_path = command.env("PATH", drivers_dir(argv0));
        command
    };
    let exit = run_command_streamed(
        command
            .args(FIXED_LIBRARY_DEFAULT)
            .args(args)
            .envs(vars)
            .env("BUILD_PATH_PREFIX_MAP", map),
    )
    .map_err(|error| format!("{NAME}: cannot run {}: {error}", compiler.to_string_lossy()))?;
    Ok(exit.code().unwrap_or(1))
}
