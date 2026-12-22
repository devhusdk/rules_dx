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
        format!("dx sync: already current (.cache/dx/bin {identity})")
    );
    assert_eq!(
        RefreshOutcome::InstalledFresh.message(3, &identity),
        format!("dx sync: installed 3 tool(s) (.cache/dx/bin {identity})")
    );
    assert_eq!(
        RefreshOutcome::InstalledReplacement.message(3, &identity),
        format!("dx sync: replaced managed tree with 3 tool(s) (.cache/dx/bin {identity})")
    );
}
