#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::fmt;
use core::iter;
use dx_process_core::lifecycle::{self, CleanupBudget, EnvPolicy, StreamOutcome, StreamSpec};
use std::env;
use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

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
    let child: Vec<OsString> = iter::once(plan.program.clone().into())
        .chain(plan.node_args.iter().map(OsString::from))
        .chain([OsString::from("--"), plan.entry.clone().into()])
        .chain(plan.args.iter().map(OsString::from))
        .collect();
    let mut extra: Vec<(OsString, OsString)> = plan
        .env_set
        .iter()
        .map(|pair| (OsString::from(&pair.0), OsString::from(&pair.1)))
        .collect();
    extra.extend(
        plan.env_default
            .iter()
            .filter(|pair| env::var_os(&pair.0).is_none())
            .map(|pair| (OsString::from(&pair.0), OsString::from(&pair.1))),
    );
    if let Some(path) = prefixed_path(&plan.path_prefix)? {
        extra.push((OsString::from("PATH"), path));
    }
    let spec = StreamSpec::new(
        child,
        env::current_dir()?,
        EnvPolicy::Inherited { extra },
        lifecycle::stream_group(),
    );
    let code = match lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None)? {
        StreamOutcome::Exited(exit) => exit.code(),
        _ => None,
    };
    Ok(ExitCode::from(
        code.and_then(|value| u8::try_from(value).ok()).unwrap_or(1),
    ))
}

fn prefixed_path(prefix: &Path) -> io::Result<Option<OsString>> {
    if prefix.as_os_str().is_empty() {
        return Ok(None);
    }
    let current: Vec<PathBuf> = env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect())
        .unwrap_or_default();
    let path = env::join_paths(iter::once(prefix.to_path_buf()).chain(current)).map_err(bad)?;
    Ok(Some(path))
}

fn bad(message: impl fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_string())
}
