//! Crate root.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::time::Duration;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use clap::Parser;
use dx_env::{RefreshOptions, RefreshOutcome, identity_hex, parse_staged, probe_symlink, refresh};
use dx_error::DxError;
use std::env;
use std::env::consts::OS;
use std::fs;
use std::io;
use std::io::Write;
use std::iter;
use std::process::ExitCode;

const METADATA_CANDIDATES: &[(&str, &str)] = &[
    ("rules_dx/core/env/default_tree.metadata.json", "_main"),
    ("_main/core/env/default_tree.metadata.json", "_main"),
];

const USAGE: &str =
    "usage: env [--workspace DIR] [--staged-bin DIR --metadata FILE] [--lock-timeout-ms N]";
const ABOUT: &str = "install the staged environment tree into .dx/local/bin";

fn usage_error(message: &str) -> DxError {
    DxError::usage(format!("dx sync: {message}\n{USAGE}"))
}

#[derive(Parser)]
#[command(disable_help_flag = true)]
struct Cli {
    #[arg(long, allow_hyphen_values = true, overrides_with = "workspace", value_parser = clap::value_parser!(OsString))]
    workspace: Option<OsString>,
    #[arg(long, allow_hyphen_values = true, overrides_with = "staged_bin", value_parser = clap::value_parser!(OsString))]
    staged_bin: Option<OsString>,
    #[arg(long, allow_hyphen_values = true, overrides_with = "metadata", value_parser = clap::value_parser!(OsString))]
    metadata: Option<OsString>,
    #[arg(long, allow_hyphen_values = true, overrides_with = "lock_timeout_ms", value_parser = clap::value_parser!(OsString))]
    lock_timeout_ms: Option<OsString>,
    #[arg(long = "help", short = 'h', action = clap::ArgAction::SetTrue)]
    help: bool,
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

#[derive(Debug)]
enum Plan {
    Help,
    Install {
        workspace: Option<OsString>,
        staged_bin: Option<OsString>,
        metadata: Option<OsString>,
        lock_timeout: Duration,
    },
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
        Some(millis) => match millis.to_str().and_then(|text| text.parse::<u64>().ok()) {
            Some(millis) => Duration::from_millis(millis),
            None => {
                return Err(DxError::usage(
                    "--lock-timeout-ms must be a non-negative integer",
                ));
            }
        },
    };
    Ok(Plan::Install {
        workspace: cli.workspace,
        staged_bin: cli.staged_bin,
        metadata: cli.metadata,
        lock_timeout,
    })
}

fn installed_message(outcome: &RefreshOutcome, count: usize, identity: &str) -> String {
    match outcome {
        RefreshOutcome::AlreadyCurrent => {
            format!("dx sync: already current (.dx/local/bin {identity})")
        }
        RefreshOutcome::InstalledFresh => {
            format!("dx sync: installed {count} tool(s) (.dx/local/bin {identity})")
        }
        RefreshOutcome::InstalledReplacement => {
            format!(
                "dx sync: replaced managed tree with {count} tool(s) (.dx/local/bin {identity})"
            )
        }
    }
}

fn help(out: &mut impl Write) -> Result<(), DxError> {
    writeln!(out, "dx sync: {ABOUT}")
        .and_then(|()| writeln!(out, "{USAGE}"))
        .map_err(|error| DxError::failure(format!("dx sync: cannot write help: {error}")))
}

// LCOV_EXCL_START - reason: thin shim, issue: 1055
fn run() -> Result<(), DxError> {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let (workspace, staged_bin, metadata, lock_timeout) = match plan(&args) {
        Ok(Plan::Help) => return help(&mut io::stdout().lock()),
        Ok(Plan::Install {
            workspace,
            staged_bin,
            metadata,
            lock_timeout,
        }) => (workspace, staged_bin, metadata, lock_timeout),
        Err(error) => return Err(usage_error(error.message())),
    };
    let cwd = dx_process::current_directory().unwrap_or_else(|_| PathBuf::from("."));
    let start = workspace.map_or_else(
        || dx_process::workspace_start(&cwd),
        |dir| dx_process::resolve_override_display(Path::new(&dir), &cwd),
    );
    let (staged_bin, metadata) = match (staged_bin, metadata) {
        (Some(bin), Some(meta)) => (PathBuf::from(bin), PathBuf::from(meta)),
        _ => match locate_default_tree() {
            Some(paths) => paths,
            None => {
                return Err(DxError::failure(
                    "dx sync: default tree not found in runfiles; pass --staged-bin and --metadata explicitly",
                ));
            }
        },
    };
    let options = RefreshOptions {
        workspace_root: start,
        staged_bin,
        staged_metadata: metadata.clone(),
        os: OS,
        lock_timeout,
    };
    let tools = match fs::read_to_string(&metadata) {
        Ok(text) => match parse_staged(&text, options.os == "windows") {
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
    match refresh(&options, &probe_symlink) {
        Ok(outcome) => {
            println!(
                "{}",
                installed_message(&outcome, tools.len(), &identity_hex(&tools))
            );
            Ok(())
        }
        Err(error) => Err(DxError::failure(format!("dx sync: {error}"))),
    }
}

fn locate_default_tree() -> Option<(PathBuf, PathBuf)> {
    let runfiles = runfiles::Runfiles::create().ok()?;
    for (path, source_repo) in METADATA_CANDIDATES {
        if let Some(metadata) = runfiles.rlocation_from(Path::new(path), source_repo)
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
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error}");
            error.into()
        }
    }
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 1055

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use std::io::Error;
    use std::io::Write;

    struct Installed {
        workspace: Option<OsString>,
        staged_bin: Option<OsString>,
        metadata: Option<OsString>,
        lock_timeout: Duration,
    }

    fn plan_of(args: &[&str]) -> Result<Plan, DxError> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        plan(&args)
    }

    fn installed(args: &[&str]) -> Installed {
        match plan_of(args).expect("plan must accept these arguments") {
            Plan::Help => panic!("expected an install plan"), // LCOV_EXCL_LINE - reason: test failure arm, issue: 8104
            Plan::Install {
                workspace,
                staged_bin,
                metadata,
                lock_timeout,
            } => Installed {
                workspace,
                staged_bin,
                metadata,
                lock_timeout,
            },
        }
    }

    fn rejected(args: &[&str]) -> String {
        plan_of(args)
            .expect_err("plan must reject these arguments")
            .message()
            .to_owned()
    }

    #[test]
    fn a_rejected_plan_is_a_usage_error() {
        let error = plan_of(&["--staged-bin", "x"]).expect_err("plan must reject");
        assert_eq!(error.kind(), dx_error::ErrorKind::Usage);
    }

    #[test]
    fn no_arguments_default_every_option() {
        let got = installed(&[]);
        assert_eq!(got.workspace, None);
        assert_eq!(got.staged_bin, None);
        assert_eq!(got.metadata, None);
        assert_eq!(got.lock_timeout, dx_env::LOCK_TIMEOUT);
    }

    #[test]
    fn workspace_is_carried_through() {
        assert_eq!(
            installed(&["--workspace", "/tmp/work space"])
                .workspace
                .as_deref(),
            Some(OsStr::new("/tmp/work space"))
        );
    }

    #[test]
    fn help_beats_every_other_option() {
        for args in [
            &["--help"][..],
            &["-h"][..],
            &["--staged-bin", "bin", "--help"][..],
            &["--metadata", "meta", "--help"][..],
            &["--lock-timeout-ms", "nope", "--help"][..],
        ] {
            assert!(
                matches!(plan_of(args), Ok(Plan::Help)),
                "help did not win for {args:?}"
            );
        }
    }

    #[test]
    fn staged_bin_and_metadata_must_come_together() {
        for args in [
            &["--staged-bin", "bin"][..],
            &["--metadata", "meta"][..],
            &["--workspace", "w", "--staged-bin", "bin"][..],
        ] {
            assert_eq!(
                rejected(args),
                "--staged-bin and --metadata must be passed together",
                "accepted a lone flag in {args:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_paths_are_carried_through_unchanged() {
        use std::os::unix::ffi::OsStringExt as _;
        let raw = OsString::from_vec(b"/work/caf\xe9".to_vec());
        let args = [OsString::from("--workspace"), raw.clone()];
        match plan(&args).expect("plan accepts non-UTF-8") {
            Plan::Install {
                workspace,
                staged_bin: _,
                metadata: _,
                lock_timeout: _,
            } => assert_eq!(workspace, Some(raw)),
            Plan::Help => panic!("expected an install plan"), // LCOV_EXCL_LINE - reason: test failure arm, issue: 8104
        }
    }

    #[test]
    fn staged_bin_and_metadata_are_carried_through() {
        let got = installed(&["--staged-bin", "bin", "--metadata", "meta"]);
        assert_eq!(got.staged_bin.as_deref(), Some(OsStr::new("bin")));
        assert_eq!(got.metadata.as_deref(), Some(OsStr::new("meta")));
    }

    #[test]
    fn lock_timeout_takes_a_whole_number_of_milliseconds() {
        assert_eq!(
            installed(&["--lock-timeout-ms", "0"]).lock_timeout,
            Duration::ZERO
        );
        assert_eq!(
            installed(&["--lock-timeout-ms", "250"]).lock_timeout,
            Duration::from_millis(250)
        );
    }

    #[test]
    fn lock_timeout_rejects_anything_else() {
        for bad in ["nope", "-1", "1.5", "", "12ms"] {
            assert_eq!(
                rejected(&["--lock-timeout-ms", bad]),
                "--lock-timeout-ms must be a non-negative integer",
                "accepted a bad timeout: {bad:?}"
            );
        }
    }

    #[test]
    fn unknown_flags_are_named() {
        assert_eq!(rejected(&["--nope"]), "unknown flag \"--nope\"");
        assert_eq!(rejected(&["--nope", "value"]), "unknown flag \"--nope\"");
        assert_eq!(rejected(&["-z"]), "unknown flag \"-z\"");
        assert_eq!(rejected(&["--nope=value"]), "unknown flag \"--nope=value\"");
    }

    #[test]
    fn unknown_flags_echo_every_equals_sign() {
        assert_eq!(
            rejected(&["--workspace", "w", "--nope=other=value"]),
            "unknown flag \"--nope=other=value\""
        );
    }

    #[test]
    fn missing_values_name_the_flag() {
        assert_eq!(rejected(&["--workspace"]), "missing value for --workspace");
        assert_eq!(
            rejected(&["--metadata", "meta", "--staged-bin"]),
            "missing value for --staged-bin"
        );
    }

    #[test]
    fn hyphen_values_are_kept_verbatim() {
        assert_eq!(
            installed(&["--workspace", "-weird"]).workspace.as_deref(),
            Some(OsStr::new("-weird"))
        );
    }

    #[test]
    fn repeated_flags_keep_the_last_value() {
        assert_eq!(
            installed(&["--workspace", "first", "--workspace", "second"])
                .workspace
                .as_deref(),
            Some(OsStr::new("second"))
        );
    }

    #[test]
    fn usage_errors_report_two() {
        let error = usage_error("bad flag");
        assert_eq!(error.exit_code(), 2_i32);
        assert!(error.message().contains(USAGE));
    }

    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(Error::other("closed"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn help_prints_usage_and_exits_zero() {
        let mut out = Vec::new();
        assert!(help(&mut out).is_ok());
        let text = String::from_utf8(out).expect("utf8");
        assert_eq!(text, format!("dx sync: {ABOUT}\n{USAGE}\n"));
        assert_eq!(
            help(&mut FailingWriter).map_err(|e| e.exit_code()),
            Err(1_i32)
        );
        Write::flush(&mut FailingWriter).expect("flush is a no-op");
    }

    #[test]
    fn every_refresh_outcome_names_its_own_line() {
        let identity = "ab".repeat(32);
        assert_eq!(
            installed_message(&RefreshOutcome::AlreadyCurrent, 3, &identity),
            format!("dx sync: already current (.dx/local/bin {identity})")
        );
        assert_eq!(
            installed_message(&RefreshOutcome::InstalledFresh, 3, &identity),
            format!("dx sync: installed 3 tool(s) (.dx/local/bin {identity})")
        );
        assert_eq!(
            installed_message(&RefreshOutcome::InstalledReplacement, 3, &identity),
            format!("dx sync: replaced managed tree with 3 tool(s) (.dx/local/bin {identity})")
        );
    }
}
