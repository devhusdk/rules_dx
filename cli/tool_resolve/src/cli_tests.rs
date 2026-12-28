use super::*;

fn cli(label: &str, var: &str) -> Cli {
    Cli {
        bazel: PathBuf::from("bazel"),
        bazel_args: Vec::new(),
        env_file: None,
        label: label.to_owned(),
        print: true,
        var: var.to_owned(),
        workspace: None,
    }
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|&arg| arg.to_owned()).collect()
}

#[test]
fn bad_variable_names_fail_before_bazel_runs() {
    let cli = cli("@dx_tools//:gitleaks", "DX-BIN");
    let error = run(cli, None, None).unwrap_err();
    assert!(
        error.to_string().contains("DX-BIN"),
        "the diagnostic must name the variable: {error}"
    );
}

#[test]
fn bad_labels_fail_before_bazel_runs() {
    let cli = cli("not a label", "DX_GITLEAKS_BIN");
    let _unused = run(cli, None, None).unwrap_err();
}

#[test]
fn missing_github_env_without_print_or_file_is_a_usage_error() {
    let mut cli = cli("@dx_tools//:gitleaks", "DX_GITLEAKS_BIN");
    cli.print = false;
    let error = run(cli, None, None).unwrap_err();
    match error {
        ResolveError::Usage { detail } => {
            assert!(detail.contains("GITHUB_ENV"), "{detail}");
        }
        other @ (ResolveError::BuildFailed { .. }
        | ResolveError::CqueryFailed { .. }
        | ResolveError::NoArtifact { .. }
        | ResolveError::InfoFailed { .. }
        | ResolveError::MissingArtifact { .. }
        | ResolveError::EnvWrite { .. }) => {
            panic!("a missing GITHUB_ENV must be a usage error: {other}")
        }
    }
}

#[test]
fn an_explicit_env_file_wins_over_github_env() {
    let target = env_target(
        Some(Path::new("explicit.env")),
        Some(OsStr::new("github.env")),
    )
    .unwrap();
    assert_eq!(target, PathBuf::from("explicit.env"));
    let fallback = env_target(None, Some(OsStr::new("github.env"))).unwrap();
    assert_eq!(fallback, PathBuf::from("github.env"));
}

#[test]
fn help_exits_zero() {
    assert_eq!(run_process(&args(&["--help"])), 0i32);
}

#[test]
fn an_argument_error_found_after_parsing_is_a_usage_error() {
    assert_eq!(
        run_process(&args(&["--label", "@dx_tools//:gitleaks", "--var", "1BAD"])),
        ErrorKind::Usage.exit_code()
    );
}

#[test]
fn a_missing_var_is_a_usage_error() {
    assert_eq!(
        run_process(&args(&["--label", "@dx_tools//:gitleaks", "--print"])),
        ErrorKind::Usage.exit_code()
    );
    assert_eq!(ErrorKind::Usage.exit_code(), 2i32);
}
