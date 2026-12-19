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

const ABOUT: &str = "install the staged environment tree into .dx/local/bin";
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
mod tests {
    use super::*;
    use dx_env::RefreshOutcome;
    use std::ffi::OsStr;

    struct Installed {
        lock_timeout: Duration,
        metadata: Option<OsString>,
        staged_bin: Option<OsString>,
        workspace: Option<OsString>,
    }

    struct FailingWriter;

    impl Write for FailingWriter {
        #[inline]
        fn by_ref(&mut self) -> &mut Self
        where
            Self: Sized,
        {
            self
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }

        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("closed"))
        }
    }

    fn plan_of(args: &[&str]) -> Result<Plan, DxError> {
        let owned: Vec<OsString> = args.iter().map(OsString::from).collect();
        plan(&owned)
    }

    fn installed(args: &[&str]) -> Installed {
        match plan_of(args).expect("plan must accept these arguments") {
            Plan::Help => panic!("expected an install plan"), // LCOV_EXCL_LINE - reason: test failure arm, issue: 8104
            Plan::Install {
                lock_timeout,
                metadata,
                staged_bin,
                workspace,
            } => Installed {
                lock_timeout,
                metadata,
                staged_bin,
                workspace,
            },
        }
    }

    fn rejected(args: &[&str]) -> String {
        plan_of(args)
            .expect_err("plan must reject these arguments")
            .message()
            .to_owned()
    }

    fn run_of(args: &[&OsStr]) -> Result<(), DxError> {
        let owned: Vec<OsString> = args.iter().map(|arg| arg.to_os_string()).collect();
        run(&owned, || None)
    }

    #[test]
    fn run_names_what_stops_an_install() {
        let scratch = dx_test_scratch::tempdir("env-run-");
        let bin = scratch.path().join("bin");
        fs::create_dir_all(&bin).expect("bin");
        let absent = scratch.path().join("absent.json");
        let malformed = scratch.path().join("malformed.json");
        fs::write(&malformed, "not json").expect("metadata");
        let staged = |metadata: &Path| {
            run_of(&[
                OsStr::new("--staged-bin"),
                bin.as_os_str(),
                OsStr::new("--metadata"),
                metadata.as_os_str(),
            ])
            .expect_err("install must fail")
            .message()
            .to_owned()
        };
        assert!(staged(&absent).starts_with("dx sync: cannot read staged metadata"));
        assert!(staged(&malformed).starts_with("dx sync: "));
        let workspace = [OsStr::new("--workspace"), scratch.path().as_os_str()];
        assert!(
            run_of(&workspace)
                .expect_err("no default tree")
                .message()
                .contains("default tree not found")
        );
        assert_eq!(
            run_of(&[OsStr::new("--staged-bin")])
                .expect_err("usage")
                .kind(),
            dx_error::ErrorKind::Usage
        );
    }

    #[test]
    fn the_default_tree_is_the_first_metadata_file_beside_a_bin_dir() {
        let scratch = dx_test_scratch::tempdir("env-tree-");
        let metadata = scratch.path().join("default_tree.metadata.json");
        fs::write(&metadata, "{}").expect("metadata");
        assert_eq!(locate_default_tree(|_, _| None), None);
        assert_eq!(locate_default_tree(|_, _| Some(metadata.clone())), None);
        let bin = scratch.path().join(dx_env::BIN_DIR_NAME);
        fs::create_dir_all(&bin).expect("bin");
        assert_eq!(
            locate_default_tree(|_, _| Some(metadata.clone())),
            Some((bin, metadata))
        );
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
            Plan::Install { workspace, .. } => assert_eq!(workspace, Some(raw)),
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
        assert_eq!(error.exit_code(), 2i32);
        assert!(error.message().contains(USAGE));
    }

    #[test]
    fn help_prints_usage_and_exits_zero() {
        let mut out = Vec::new();
        help(&mut out).expect("help writes to a buffer");
        let text = String::from_utf8(out).expect("utf8");
        assert_eq!(text, format!("dx sync: {ABOUT}\n{USAGE}\n"));
        assert_eq!(
            help(&mut FailingWriter).map_err(|failure| failure.exit_code()),
            Err(1i32)
        );
        Write::flush(&mut FailingWriter).expect("flush is a no-op");
    }

    #[test]
    fn every_refresh_outcome_names_its_own_line() {
        let identity = "ab".repeat(32);
        assert_eq!(
            RefreshOutcome::AlreadyCurrent.message(3, &identity),
            format!("dx sync: already current (.dx/local/bin {identity})")
        );
        assert_eq!(
            RefreshOutcome::InstalledFresh.message(3, &identity),
            format!("dx sync: installed 3 tool(s) (.dx/local/bin {identity})")
        );
        assert_eq!(
            RefreshOutcome::InstalledReplacement.message(3, &identity),
            format!("dx sync: replaced managed tree with 3 tool(s) (.dx/local/bin {identity})")
        );
    }
}
