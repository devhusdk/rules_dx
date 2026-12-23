use core::iter;
use core::time::Duration;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use dx_env::{RefreshOptions, identity_hex, parse_staged, refresh};
use dx_error::DxError;
use dx_path::host::Os;

const ABOUT: &str = "install the staged environment tree into .cache/dx/bin";
const METADATA_CANDIDATES: &[(&str, &str)] = &[
    ("rules_dx/core/env/default_tree.metadata.json", "_main"),
    ("_main/core/env/default_tree.metadata.json", "_main"),
];
const USAGE: &str =
    "usage: env [--workspace DIR] [--staged-bin DIR --metadata FILE] [--lock-timeout-ms N]";

#[derive(Parser)]
#[command(disable_help_flag = true)]
struct Cli {
    #[arg(long = "help", short = 'h', action = clap::ArgAction::SetTrue)]
    help: bool,
    #[arg(long, allow_hyphen_values = true, overrides_with = "lock_timeout_ms", value_parser = clap::value_parser!(OsString))]
    lock_timeout_ms: Option<OsString>,
    #[arg(long, allow_hyphen_values = true, overrides_with = "metadata", value_parser = clap::value_parser!(OsString))]
    metadata: Option<OsString>,
    #[arg(long, allow_hyphen_values = true, overrides_with = "staged_bin", value_parser = clap::value_parser!(OsString))]
    staged_bin: Option<OsString>,
    #[arg(long, allow_hyphen_values = true, overrides_with = "workspace", value_parser = clap::value_parser!(OsString))]
    workspace: Option<OsString>,
}

#[derive(Debug)]
enum Plan {
    Help,
    Install {
        lock_timeout: Duration,
        metadata: Option<OsString>,
        staged_bin: Option<OsString>,
        workspace: Option<OsString>,
    },
}

fn usage_error(message: &str) -> DxError {
    DxError::usage(format!("dx sync: {message}\n{USAGE}"))
}

fn parse_args(args: &[OsString]) -> Result<Cli, DxError> {
    Cli::try_parse_from(iter::once(OsString::from("env")).chain(args.iter().cloned())).map_err(
        |error| {
            let shown: Vec<String> = args
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            DxError::usage(dx_output::parse_error(&error, &shown))
        },
    )
}

fn plan(args: &[OsString]) -> Result<Plan, DxError> {
    let cli = parse_args(args)?;
    if cli.help {
        return Ok(Plan::Help);
    }
    if cli.staged_bin.is_none() != cli.metadata.is_none() {
        return Err(DxError::usage(
            "--staged-bin and --metadata must be passed together",
        ));
    }
    let lock_timeout = match cli.lock_timeout_ms {
        None => dx_env::LOCK_TIMEOUT,
        Some(raw) => match raw.to_str().and_then(|text| text.parse::<u64>().ok()) {
            Some(millis) => Duration::from_millis(millis),
            None => {
                return Err(DxError::usage(
                    "--lock-timeout-ms must be a non-negative integer",
                ));
            }
        },
    };
    Ok(Plan::Install {
        lock_timeout,
        metadata: cli.metadata,
        staged_bin: cli.staged_bin,
        workspace: cli.workspace,
    })
}

fn help(out: &mut impl Write) -> Result<(), DxError> {
    writeln!(out, "dx sync: {ABOUT}")
        .and_then(|()| writeln!(out, "{USAGE}"))
        .map_err(|error| DxError::failure(format!("dx sync: cannot write help: {error}")))
}

fn run(
    args: &[OsString],
    default_tree: impl FnOnce() -> Option<(PathBuf, PathBuf)>,
) -> Result<(), DxError> {
    let (workspace, bin_arg, metadata_arg, lock_timeout) = match plan(args) {
        Ok(Plan::Help) => return help(&mut io::stdout().lock()),
        Ok(Plan::Install {
            lock_timeout,
            metadata,
            staged_bin,
            workspace,
        }) => (workspace, staged_bin, metadata, lock_timeout),
        Err(error) => return Err(usage_error(error.message())),
    };
    let cwd = dx_process::current_directory().unwrap_or_else(|_| PathBuf::from("."));
    let start = workspace.map_or_else(
        || dx_process::workspace_start(&cwd),
        |dir| dx_process::resolve_override_display(Path::new(&dir), &cwd),
    );
    let (staged_bin, metadata) = if let (Some(bin), Some(meta)) = (bin_arg, metadata_arg) {
        (PathBuf::from(bin), PathBuf::from(meta))
    } else {
        default_tree().ok_or_else(|| {
            DxError::failure(
                "dx sync: default tree not found in runfiles; pass --staged-bin and --metadata explicitly",
            )
        })?
    };
    let options = RefreshOptions::new(
        lock_timeout,
        Os::host(),
        staged_bin,
        metadata.clone(),
        start,
    );
    let tools = match fs::read_to_string(&metadata) {
        Ok(text) => match parse_staged(&text, Os::host() == Os::Windows) {
            Ok(tools) => tools,
            Err(error) => return Err(DxError::failure(format!("dx sync: {error}"))),
        },
        Err(error) => {
            return Err(DxError::failure(format!(
                "dx sync: cannot read staged metadata {}: {error}",
                metadata.display()
            )));
        }
    };
    match refresh(&options) {
        Ok(outcome) => writeln!(
            io::stdout().lock(),
            "{}",
            outcome.message(tools.len(), &identity_hex(&tools))
        )
        .map_err(|error| DxError::failure(format!("dx sync: cannot write report: {error}"))),
        Err(error) => Err(DxError::failure(format!("dx sync: {error}"))),
    }
}

fn locate_default_tree(
    lookup: impl Fn(&str, &str) -> Option<PathBuf>,
) -> Option<(PathBuf, PathBuf)> {
    for candidate in METADATA_CANDIDATES {
        let (path, source_repo) = *candidate;
        if let Some(metadata) = lookup(path, source_repo)
            && metadata.is_file()
            && let Some(parent) = metadata.parent()
        {
            let staged_bin = parent.join(dx_env::BIN_DIR_NAME);
            if staged_bin.is_dir() {
                return Some((staged_bin, metadata));
            }
        }
    }
    None
}

fn main() -> ExitCode {
    dx_output::init_diagnostics(false);
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let default_tree = || {
        let resolver = dx_path_resolve::Resolver::for_process().ok()?;
        locate_default_tree(|path, source_repo| resolver.lookup_from(path, source_repo).ok())
    };
    match run(&args, default_tree) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error}");
            error.into()
        }
    }
}

#[cfg(test)]
mod main_tests;
