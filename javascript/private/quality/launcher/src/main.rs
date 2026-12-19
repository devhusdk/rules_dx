#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::fmt;
use core::iter;
use dx_process_core::lifecycle;
use std::env;
use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            let _ignored: io::Result<()> = writeln!(io::stderr(), "js_launcher: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<ExitCode> {
    let own: Vec<String> = env::args().collect();
    let exe = own
        .first()
        .map(PathBuf::from)
        .ok_or_else(|| bad("no argv[0]"))?;
    let plan = dx_js_launcher::plan(&exe, own.get(1..).unwrap_or_default())?;
    let planned = plan.argv();
    let (program, args) = planned.split_first().ok_or_else(|| bad("no program"))?;
    let mut command = Command::new(program);
    let _configured = command
        .args(args)
        .env("PATH", prefixed_path(&plan.path_prefix)?)
        .envs(plan.env_set.iter().cloned())
        .envs(
            plan.env_default
                .iter()
                .filter(|pair| env::var_os(&pair.0).is_none())
                .cloned(),
        );
    let code = lifecycle::run_command_streamed(&command)?.code();
    Ok(ExitCode::from(
        code.and_then(|value| u8::try_from(value).ok()).unwrap_or(1),
    ))
}

fn prefixed_path(prefix: &Path) -> io::Result<OsString> {
    let current: Vec<PathBuf> = env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect())
        .unwrap_or_default();
    env::join_paths(iter::once(prefix.to_path_buf()).chain(current)).map_err(bad)
}

fn bad(message: impl fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_string())
}
