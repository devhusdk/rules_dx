//! Launches a JavaScript quality tool through node.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use core::fmt;
use std::env;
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
    let argv: Vec<String> = env::args().collect();
    let exe = argv
        .first()
        .map(PathBuf::from)
        .ok_or_else(|| bad("no argv[0]"))?;
    let plan = dx_js_launcher::plan(&exe, argv.get(1..).unwrap_or_default())?;
    let mut command = Command::new(&plan.program);
    let _configured: &mut Command = command.args(&plan.node_args).arg("--").arg(&plan.entry);
    let _configured: &mut Command = command.args(&plan.args);
    for (name, value) in plan.env_set.iter().map(|pair| (&pair.0, &pair.1)) {
        let _configured: &mut Command = command.env(name, value);
    }
    for (name, value) in plan.env_default.iter().map(|pair| (&pair.0, &pair.1)) {
        if env::var_os(name).is_none() {
            let _configured: &mut Command = command.env(name, value);
        }
    }
    prepend_path(&mut command, &plan.path_prefix);
    let status = command.status()?;
    Ok(ExitCode::from(
        status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .unwrap_or(1),
    ))
}

fn prepend_path(command: &mut Command, prefix: &Path) {
    if prefix.as_os_str().is_empty() {
        return;
    }
    let mut path = prefix.as_os_str().to_owned();
    if let Some(current) = env::var_os("PATH") {
        path.push(path_separator());
        path.push(current);
    }
    let _configured: &mut Command = command.env("PATH", path);
}

const fn path_separator() -> &'static str {
    if cfg!(windows) { ";" } else { ":" }
}

fn bad(message: impl fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_string())
}
