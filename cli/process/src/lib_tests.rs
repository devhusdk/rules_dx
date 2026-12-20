use super::*;
use dx_host_env::home_with;

#[cfg(unix)]
use std::fs::Permissions;
#[cfg(unix)]
use std::os::unix::fs::symlink;

const ROOT: &str = if cfg!(windows) { "C:" } else { "" };

struct FakeRunner {
    status: ChildStatus,
}

impl Runner for FakeRunner {
    runner_head!();

    fn run(&self, argv: &[String], cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        if argv.is_empty() || !(cwd.is_absolute() || cwd.as_os_str() == ".") {
            return Err(io::Error::other("unexpected run request"));
        }
        Ok(self.status)
    }

    runner_tail!();
}

struct Plain;

impl Runner for Plain {
    runner_head!();

    fn run(&self, _: &[String], _: &Path, _: &[(&str, &str)]) -> io::Result<ChildStatus> {
        Ok(ChildStatus::exited(3))
    }

    runner_tail!();
}

#[test]
fn discovers_the_module_at_the_start_or_an_ancestor() {
    let scratch = dx_test_scratch::tempdir("dx-discover-ancestor-");
    let root = scratch.path();
    let nested = root.join("sub").join("dir");
    fs::create_dir_all(&nested).expect("dirs");
    fs::write(root.join("MODULE.bazel"), "").expect("marker");
    for start in [nested.as_path(), root] {
        assert_eq!(discover(start, None).expect("discover"), root);
    }
}

#[test]
fn override_with_module_wins() {
    let scratch = dx_test_scratch::tempdir("dx-discover-override-");
    let start = scratch.path().join("repo").join("sub");
    let other = scratch.path().join("other");
    fs::create_dir_all(&start).expect("start");
    fs::create_dir_all(&other).expect("other");
    fs::write(other.join("MODULE.bazel"), "").expect("marker");
    assert_eq!(discover(&start, Some(&other)).expect("override"), other);
}

#[test]
fn override_without_marker_fails() {
    let scratch = dx_test_scratch::tempdir("dx-discover-no-marker-");
    let other = scratch.path().join("other");
    fs::create_dir_all(&other).expect("other");
    let err = discover(scratch.path(), Some(&other)).expect_err("must fail");
    assert_eq!(
        err,
        DiscoverError::InvalidOverride {
            path: other.clone()
        }
    );
    assert_eq!(
        err.to_string(),
        format!(
            "--workspace {} has no MODULE.bazel (workspace_not_found)",
            other.display()
        )
    );
}

#[test]
fn missing_module_lists_searched_and_suggests_override() {
    let scratch = dx_test_scratch::tempdir("dx-discover-missing-");
    let repo = scratch.path().join("repo");
    let sub = repo.join("sub");
    fs::create_dir_all(&sub).expect("dirs");
    let err = search([sub.as_path(), repo.as_path()]).expect_err("must fail");
    assert_eq!(
        err,
        DiscoverError::NotFound {
            searched: vec![sub, repo]
        }
    );
    assert_eq!(
        err.to_string(),
        "no MODULE.bazel in 2 directories; run inside a workspace, pass --workspace <path>, or run dx init here to start one (workspace_not_found)"
    );
}

#[test]
fn real_fs_roundtrip_discovers_workspace() {
    let scratch = dx_test_scratch::tempdir("dx-discover-");
    let root = scratch.path().to_path_buf();
    let nested = root.join("a").join("b");
    fs::create_dir_all(&nested).expect("dirs");
    fs::write(root.join("MODULE.bazel"), "module(name = \"t\")\n").expect("marker");
    let found = discover_real(&nested, None).expect("real discover");
    let canonical_root = root.canonicalize().expect("canonical root");
    assert_eq!(found, canonical_root);
    scratch.close().expect("cleanup");
}

#[test]
fn bazel_run_dir_keeps_absolute_values_and_falls_back_to_cwd() {
    let scratch = dx_test_scratch::tempdir("dx-bazel-run-dir-");
    let cwd = scratch.path().join("cwd");
    let given = scratch.path().join("given");
    fs::create_dir_all(&cwd).expect("cwd");
    fs::create_dir_all(&given).expect("given");
    let canonical_cwd = cwd.canonicalize().expect("canonical cwd");
    assert_eq!(
        bazel_run_dir(Some(given.as_os_str()), &cwd),
        given.canonicalize().expect("canonical given")
    );
    assert_eq!(
        bazel_run_dir(Some(OsStr::new("relative/x")), &cwd),
        canonical_cwd
    );
    assert_eq!(bazel_run_dir(None, &cwd), canonical_cwd);
    let missing = scratch.path().join("missing");
    assert_eq!(bazel_run_dir(Some(missing.as_os_str()), &cwd), missing);
    scratch.close().expect("cleanup");
}

#[test]
fn current_directory_is_the_process_cwd_outside_bazel_run() {
    assert_eq!(env::var_os("BUILD_WORKING_DIRECTORY"), None);
    assert_eq!(
        current_directory().expect("current directory"),
        canonicalize_or_keep(&env::current_dir().expect("cwd"))
    );
}

#[test]
fn bazel_run_dir_resolves_workspace_and_here_outside_the_runfiles_cwd() {
    let scratch = dx_test_scratch::tempdir("dx-bazel-run-here-");
    let ws = scratch.path().join("ws");
    let sub = ws.join("pkg").join("sub");
    let runfiles = scratch.path().join("runfiles");
    fs::create_dir_all(&sub).expect("sub");
    fs::create_dir_all(&runfiles).expect("runfiles");
    let workspace = bazel_run_dir(Some(ws.as_os_str()), &runfiles);
    let here = bazel_run_dir(Some(sub.as_os_str()), &runfiles);
    assert_eq!(workspace, ws.canonicalize().expect("canonical ws"));
    assert_eq!(
        here.strip_prefix(&workspace)
            .expect("here is under the workspace"),
        Path::new("pkg").join("sub")
    );
    scratch.close().expect("cleanup");
}

#[test]
fn scope_rendering_stays_compact() {
    assert_eq!(describe_scope(&Scope::Repository), "//...");
    assert_eq!(
        describe_scope(&Scope::Pattern("//src/auth/...".to_owned())),
        "//src/auth/..."
    );
    assert_eq!(
        describe_scope(&Scope::Labels(vec![
            "//a:a".to_owned(),
            "//b/...".to_owned()
        ])),
        "//a:a //b/..."
    );
    assert_eq!(
        describe_scope(&Scope::ResolvedOwners(vec!["//a:a".to_owned()])),
        "//a:a"
    );
    assert_eq!(describe_scope(&Scope::Count(1)), "1 target");
    assert_eq!(describe_scope(&Scope::Count(3)), "3 targets");
    assert_eq!(describe_scope(&Scope::Count(0)), "0 targets");
}

#[test]
fn summaries_never_render_argv() {
    let summary = operation_summary("lint", "analysis", &Scope::Count(3));
    assert_eq!(summary, "Running lint analysis for 3 targets");
    let repo_summary = operation_summary("lint", "analysis", &Scope::Repository);
    assert_eq!(repo_summary, "Running lint analysis for //...");
    let pattern_summary = operation_summary(
        "lint",
        "analysis",
        &Scope::Pattern("//src/auth/...".to_owned()),
    );
    assert_eq!(pattern_summary, "Running lint analysis for //src/auth/...");
}

#[test]
fn protected_check_accepts_repeated_required_value() {
    let protected = vec![ProtectedFlag {
        allowed: Vec::new(),
        name: "keep_going".to_owned(),
        required: Some("--keep_going".to_owned()),
    }];
    let kept = check_protected(&["--keep_going".to_owned()], &protected).expect("repeat");
    assert_eq!(kept, vec!["--keep_going".to_owned()]);
}

#[test]
fn protected_check_rejects_conflict_without_echoing_values() {
    let protected = vec![ProtectedFlag {
        allowed: Vec::new(),
        name: "keep_going".to_owned(),
        required: Some("--keep_going".to_owned()),
    }];
    let err =
        check_protected(&["--keep_going=false".to_owned()], &protected).expect_err("conflict");
    assert_eq!(err.kind(), dx_error::ErrorKind::Usage);
    assert_eq!(
        err.to_string(),
        "conflicting_option: --keep_going conflicts with required workflow policy"
    );
}

#[test]
fn protected_check_rejects_bare_name_against_valued_requirement() {
    let protected = vec![ProtectedFlag {
        allowed: Vec::new(),
        name: "config".to_owned(),
        required: Some("--config=dx".to_owned()),
    }];
    let err = check_protected(&["--config=other".to_owned()], &protected).expect_err("conflict");
    assert_eq!(err.kind(), dx_error::ErrorKind::Usage);
    assert_eq!(
        err.to_string(),
        "conflicting_option: --config conflicts with required workflow policy"
    );
}

#[test]
fn protected_check_accepts_allowed_extras_beside_required() {
    let protected = vec![ProtectedFlag {
        allowed: vec!["--config=ci".to_owned()],
        name: "config".to_owned(),
        required: Some("--config=dx".to_owned()),
    }];
    let kept = check_protected(
        &["--config=ci".to_owned(), "--config=dx".to_owned()],
        &protected,
    )
    .expect("blessed extra passes");
    assert_eq!(
        kept,
        vec!["--config=ci".to_owned(), "--config=dx".to_owned()]
    );
    let err = check_protected(&["--config=other".to_owned()], &protected).expect_err("conflict");
    assert_eq!(err, conflicting_option("config"));
}

#[test]
fn protected_check_rejects_unconditional_flag() {
    let protected = vec![ProtectedFlag {
        allowed: Vec::new(),
        name: "build_event_json_file".to_owned(),
        required: None,
    }];
    let err = check_protected(
        &["--build_event_json_file=/tmp/bep.json".to_owned()],
        &protected,
    )
    .expect_err("conflict");
    assert_eq!(
        err.to_string(),
        "conflicting_option: --build_event_json_file conflicts with required workflow policy"
    );
}

#[test]
fn protected_check_preserves_unrelated_order() {
    let protected = vec![ProtectedFlag {
        allowed: Vec::new(),
        name: "keep_going".to_owned(),
        required: Some("--keep_going".to_owned()),
    }];
    let kept = check_protected(
        &[
            "--jobs=4".to_owned(),
            "plain".to_owned(),
            "--keep_going".to_owned(),
        ],
        &protected,
    )
    .expect("kept");
    assert_eq!(
        kept,
        vec![
            "--jobs=4".to_owned(),
            "plain".to_owned(),
            "--keep_going".to_owned()
        ]
    );
}

#[test]
fn startup_and_binary_args_are_detected() {
    assert!(is_startup_option("--output_base=/tmp/x"));
    assert!(is_startup_option("--bazelrc=/tmp/rc"));
    assert!(is_startup_option("--home_rc"));
    assert!(!is_startup_option("--jobs=4"));
    assert!(!is_startup_option("plain"));
    assert!(!is_startup_option("--"));
    for name in STARTUP_OPTIONS {
        assert!(is_startup_option(&format!("--{name}=x")), "--{name}=x");
        assert!(is_startup_option(&format!("--{name}")), "--{name}");
    }
    assert!(is_test_binary_arg("--test_arg=fast"));
    assert!(!is_test_binary_arg("--jobs=4"));
    assert!(!is_test_binary_arg("plain"));
    assert_eq!(flag_name("--"), None);
    assert_eq!(flag_name("plain"), None);
}

#[test]
fn internal_errors_render_without_echoing_values() {
    assert_eq!(
        invalid_required_option("keep_going").to_string(),
        format!(
            "internal_error: required workflow option --keep_going is missing; {BUG_REPORT_HINT}"
        )
    );
    let setting_err =
        setting_name("clippy_output_diagnostics=true").expect_err("malformed setting");
    assert_eq!(
        setting_err.to_string(),
        format!(
            "internal_error: malformed required setting clippy_output_diagnostics=true; expected --name=value; {BUG_REPORT_HINT}"
        )
    );
    assert_eq!(
        unsupported_command("lint").to_string(),
        format!("internal_error: lint does not support this plan; {BUG_REPORT_HINT}")
    );
}

fn build_workflow_argv(
    bazel_command: &str,
    user_options: &[String],
    required_options: &[String],
    protected: &[ProtectedFlag],
    labels: &[String],
    startup_options: &[String],
) -> Result<Vec<String>, DxError> {
    build_workflow_argv_with(
        ArgvPolicy::new(&BazelRcPolicy::hermetic()),
        WorkflowArgv::new(
            bazel_command,
            SharedSettingGuards::new("rules_dx", bazel_command, false)?,
        )
        .with_user_options(user_options)
        .with_required_options(required_options)
        .with_protected(protected)
        .with_labels(labels)
        .with_startup_options(startup_options),
    )
}

fn argv_of(startup: &[&str], rest: &[&str]) -> Vec<String> {
    let owned_startup: Vec<String> = startup.iter().map(|opt| (*opt).to_owned()).collect();
    let mut argv = startup_argv(&owned_startup);
    argv.extend(rest.iter().map(|arg| (*arg).to_owned()));
    argv
}

#[test]
fn workflow_argv_orders_startup_command_user_required_labels() {
    let protected = vec![ProtectedFlag {
        allowed: Vec::new(),
        name: "keep_going".to_owned(),
        required: Some("--keep_going".to_owned()),
    }];
    let argv = build_workflow_argv(
        "build",
        &["--jobs=4".to_owned(), "--keep_going".to_owned()],
        &["--keep_going".to_owned(), "--config=dx".to_owned()],
        &protected,
        &["//...".to_owned()],
        &[],
    )
    .expect("argv");
    assert_eq!(
        argv,
        argv_of(
            &[],
            &[
                "build",
                "--jobs=4",
                "--keep_going",
                "--keep_going",
                "--config=dx",
                "//...",
            ]
        )
    );
}

#[test]
fn workflow_argv_required_options_follow_user_config() {
    let argv = build_workflow_argv(
        "test",
        &[
            "--config=remote".to_owned(),
            "--remote_download_minimal".to_owned(),
            "--jobs=4".to_owned(),
        ],
        &["--remote_download_outputs=all".to_owned()],
        &[],
        &["//...".to_owned()],
        &[],
    )
    .expect("argv");
    assert_eq!(
        argv,
        argv_of(
            &[],
            &[
                "test",
                "--config=remote",
                "--remote_download_minimal",
                "--jobs=4",
                "--remote_download_outputs=all",
                "//...",
            ]
        )
    );
}

#[test]
fn workflow_argv_rejects_startup_options() {
    let err = build_workflow_argv(
        "build",
        &["--output_base=/tmp/x".to_owned()],
        &[],
        &[],
        &["//...".to_owned()],
        &[],
    )
    .expect_err("startup");
    assert_eq!(
        err.to_string(),
        "invalid_usage: --output_base is a startup option; use native bazel"
    );
}

#[test]
fn workflow_argv_rejects_test_binary_args_outside_test_commands() {
    for command in ["build", "run", "lint"] {
        let err = build_workflow_argv(
            command,
            &["--test_arg=fast".to_owned()],
            &[],
            &[],
            &["//...".to_owned()],
            &[],
        )
        .expect_err("binary args");
        assert_eq!(
            err.to_string(),
            "invalid_usage: --test_arg targets the test binary; use native bazel",
            "{command}"
        );
    }
}

#[test]
fn workflow_argv_forwards_test_binary_args_on_test_commands() {
    for command in ["test", "coverage"] {
        let argv = build_workflow_argv(
            command,
            &[
                "--test_arg=--exact".to_owned(),
                "--test_arg".to_owned(),
                "case with spaces h\u{e9}llo".to_owned(),
                "--jobs=4".to_owned(),
            ],
            &["--keep_going".to_owned()],
            &[],
            &["//...".to_owned()],
            &[],
        )
        .expect("argv");
        assert_eq!(
            argv,
            argv_of(
                &[],
                &[
                    command,
                    "--test_arg=--exact",
                    "--test_arg",
                    "case with spaces h\u{e9}llo",
                    "--jobs=4",
                    "--keep_going",
                    "//...",
                ]
            ),
            "{command}"
        );
    }
}

#[test]
fn negative_patterns_follow_a_separator_and_leave_the_options_alone() {
    let options = ["--test_arg=--exact".to_owned(), "--jobs=4".to_owned()];
    let plain = build_workflow_argv(
        "test",
        &options,
        &["--keep_going".to_owned()],
        &[],
        &["//...".to_owned()],
        &[],
    )
    .expect("argv");
    let excluded = build_workflow_argv(
        "test",
        &options,
        &["--keep_going".to_owned()],
        &[],
        &["//...".to_owned(), "-//third_party/...".to_owned()],
        &[],
    )
    .expect("argv");
    let head = plain.len() - 1;
    assert_eq!(
        excluded[..head],
        plain[..head],
        "options and action keys stay"
    );
    assert_eq!(excluded[head..], ["--", "//...", "-//third_party/..."]);
}

#[test]
fn workflow_argv_keeps_test_filter_unchanged_on_test_commands() {
    let argv = build_workflow_argv(
        "test",
        &["--test_filter=unit".to_owned()],
        &[],
        &[],
        &["//...".to_owned()],
        &[],
    )
    .expect("argv");
    assert_eq!(argv.last().map(String::as_str), Some("//..."));
    assert_eq!(
        argv.iter()
            .filter(|arg| *arg == "--test_filter=unit")
            .count(),
        1
    );
}

#[test]
fn workflow_argv_still_protects_capture_options_on_test_commands() {
    let protected = vec![ProtectedFlag {
        allowed: Vec::new(),
        name: "build_event_json_file".to_owned(),
        required: None,
    }];
    let err = build_workflow_argv(
        "test",
        &[
            "--test_arg=fast".to_owned(),
            "--build_event_json_file=x".to_owned(),
        ],
        &[],
        &protected,
        &["//...".to_owned()],
        &[],
    )
    .expect_err("protected capture option");
    assert_eq!(err, conflicting_option("build_event_json_file"));
    let workflow_err = build_workflow_argv(
        "test",
        &["--output_base=/tmp/x".to_owned()],
        &[],
        &[],
        &["//...".to_owned()],
        &[],
    )
    .expect_err("startup option");
    assert_eq!(workflow_err, startup_option("output_base"));
}

#[test]
fn qualified_startup_options_validate_as_single_tokens() {
    for token in [
        "--output_base=/tmp/x",
        "--output_user_root=/tmp/y",
        "--output_base=/tmp/a b/\u{fc}n\u{ef}code",
    ] {
        assert_eq!(
            validate_startup_option(token).expect("qualified"),
            token.to_owned(),
            "{token} must pass through as one token"
        );
    }
    for (token, flag) in [
        ("--output_base", "output_base"),
        ("--output_base=", "output_base"),
        ("--output_user_root", "output_user_root"),
    ] {
        let err = validate_startup_option(token).expect_err("missing value");
        assert_eq!(
            err,
            StartupOptionError::MissingValue {
                flag: flag.to_owned(),
            },
            "{token}"
        );
        assert_eq!(
            err.to_string(),
            format!("missing value: --bazel-startup-option --{flag} needs =<path>"),
            "{token}"
        );
    }
    for (token, flag) in [
        ("--jobs=4", "jobs"),
        ("--home_rc", "home_rc"),
        ("--nohome_rc", "nohome_rc"),
        ("--bazelrc=/tmp/rc", "bazelrc"),
        ("--host_jvm_args=-Xmx1g", "host_jvm_args"),
        ("--server_jvm_out=/tmp/jvm.out", "server_jvm_out"),
        ("--bogus=1", "bogus"),
        ("plain", "plain"),
        ("", ""),
        ("output_base=hunter2", "output_base"),
        (
            "https://user:hunter2@cache.example",
            "https://(credentials)@cache.example",
        ),
    ] {
        let err = validate_startup_option(token).expect_err("unsupported");
        assert_eq!(
            err,
            StartupOptionError::UnsupportedStartup {
                flag: flag.to_owned(),
            },
            "{token:?}"
        );
        assert_eq!(
            err.to_string(),
            format!(
                "unsupported startup option: --{flag}; want --output_base=<path>|--output_user_root=<path>"
            ),
            "{token:?}"
        );
    }
}

#[test]
fn url_credentials_are_redacted_and_other_text_is_kept() {
    for (text, want) in [
        (
            "--remote_cache=grpcs://user:pw@cache.example:443/x",
            "--remote_cache=grpcs://(credentials)@cache.example:443/x",
        ),
        (
            "a https://t@h/p and http://u:p@g",
            "a https://(credentials)@h/p and http://(credentials)@g",
        ),
        ("https://cache.example/a@b", "https://cache.example/a@b"),
        ("no url here", "no url here"),
        ("trailing://", "trailing://"),
    ] {
        assert_eq!(redact_url_credentials(text), want, "{text}");
    }
}

#[test]
fn startup_argv_prefixes_the_launcher_and_managed_policy() {
    assert_eq!(
        startup_argv(&[]),
        vec![
            "bazel".to_owned(),
            "--nohome_rc".to_owned(),
            "--nosystem_rc".to_owned(),
        ]
    );
    assert_eq!(
        startup_argv(&[
            "--output_base=/tmp/a".to_owned(),
            "--output_user_root=/tmp/b".to_owned(),
        ]),
        vec![
            "bazel".to_owned(),
            "--nohome_rc".to_owned(),
            "--nosystem_rc".to_owned(),
            "--output_base=/tmp/a".to_owned(),
            "--output_user_root=/tmp/b".to_owned(),
        ]
    );
}

#[test]
fn workflow_argv_inserts_startup_options_before_the_verb() {
    let argv = build_workflow_argv(
        "test",
        &["--jobs=4".to_owned()],
        &["--config=dx".to_owned()],
        &[],
        &["//...".to_owned()],
        &[
            "--output_base=/tmp/a b".to_owned(),
            "--output_user_root=/tmp/\u{fc}n\u{ef}code".to_owned(),
        ],
    )
    .expect("argv");
    assert_eq!(
        argv,
        argv_of(
            &[
                "--output_base=/tmp/a b",
                "--output_user_root=/tmp/\u{fc}n\u{ef}code"
            ],
            &["test", "--jobs=4", "--config=dx", "//..."]
        )
    );
}

#[test]
fn execution_gaps_forwarding_matrix_is_wont_fix() {
    for (startup, flag) in [
        ("--bazelrc=/tmp/rc", "bazelrc"),
        ("--home_rc", "home_rc"),
        ("--nohome_rc", "nohome_rc"),
        ("--system_rc", "system_rc"),
        ("--nosystem_rc", "nosystem_rc"),
        ("--output_base=/tmp/x", "output_base"),
        ("--output_user_root=/tmp/y", "output_user_root"),
        ("--host_jvm_args=-Xmx1g", "host_jvm_args"),
        ("--server_jvm_out=/tmp/jvm.out", "server_jvm_out"),
    ] {
        assert!(
            is_startup_option(startup),
            "{startup} must count as startup"
        );
        let err = build_workflow_argv(
            "build",
            &[startup.to_owned()],
            &[],
            &[],
            &["//...".to_owned()],
            &[],
        )
        .expect_err("startup must fail");
        assert_eq!(err, startup_option(flag), "{startup}");
    }
    for binary in ["--test_arg=fast", "--test_arg"] {
        assert!(
            is_test_binary_arg(binary),
            "{binary} must count as test-binary"
        );
        let err = build_workflow_argv(
            "build",
            &[binary.to_owned()],
            &[],
            &[],
            &["//...".to_owned()],
            &[],
        )
        .expect_err("test-binary must fail outside test commands");
        assert_eq!(err, test_binary_args("test_arg"), "{binary}");
    }
}

#[test]
fn quality_workflows_reject_nokeep_going() {
    let protected = vec![
        ProtectedFlag {
            allowed: Vec::new(),
            name: "keep_going".to_owned(),
            required: Some("--keep_going".to_owned()),
        },
        ProtectedFlag {
            allowed: Vec::new(),
            name: "nokeep_going".to_owned(),
            required: None,
        },
    ];
    let err = build_workflow_argv(
        "build",
        &["--nokeep_going".to_owned()],
        &["--keep_going".to_owned()],
        &protected,
        &["//...".to_owned()],
        &[],
    )
    .expect_err("nokeep_going");
    assert_eq!(err, conflicting_option("nokeep_going"));
}

#[test]
fn workflow_argv_rejects_protected_conflicts() {
    let protected = vec![ProtectedFlag {
        allowed: Vec::new(),
        name: "build_event_json_file".to_owned(),
        required: None,
    }];
    let err = build_workflow_argv(
        "build",
        &["--build_event_json_file=/tmp/bep.json".to_owned()],
        &["--build_event_json_file=/tmp/required.json".to_owned()],
        &protected,
        &["//...".to_owned()],
        &[],
    )
    .expect_err("conflict");
    assert_eq!(
        err.to_string(),
        "conflicting_option: --build_event_json_file conflicts with required workflow policy"
    );
}

#[test]
fn dx_exit_codes_are_frozen() {
    assert_eq!(EXIT_SUCCESS, 0i32);
    assert_eq!(operational_code(), 1i32);
    assert_eq!(pre_exec_code(), 2i32);
}

#[test]
fn ci_gate_matrix_is_single_sourced() {
    for ci in ["true", "TRUE", "True", "1", "yes", "YES"] {
        assert!(is_ci_value(Some(ci)), "{ci:?} must count as CI");
    }
    for local in [
        None,
        Some(""),
        Some("false"),
        Some("0"),
        Some("no"),
        Some("2"),
    ] {
        assert!(!is_ci_value(local), "{local:?} must not count as CI");
    }
    assert_eq!(
        is_ci(),
        is_ci_value(env::var("CI").ok().as_deref()),
        "is_ci must delegate to is_ci_value"
    );
}

#[test]
fn default_withdrawable_run_checks_withdraw_only_before_launch() {
    let runner = FakeRunner {
        status: ChildStatus::exited(3),
    };
    let argv = ["bazel".to_owned(), "run".to_owned()];
    let ran = runner
        .run_withdrawable(&argv, Path::new("."), &[], &|| false)
        .expect("fake");
    assert_eq!(ran, Some(ChildStatus::exited(3)));
    let withdrawn = runner
        .run_withdrawable(&argv, Path::new("."), &[], &|| true)
        .expect("fake");
    assert_eq!(withdrawn, None);
}

#[test]
fn child_status_from_exit_keeps_the_code_or_the_known_signal() {
    assert_eq!(
        ChildStatus::from(lifecycle::Exit::Code(3)),
        ChildStatus {
            code: Some(3i32),
            signal: None
        }
    );
    assert_eq!(
        ChildStatus::from(lifecycle::Exit::Signal(11)),
        ChildStatus {
            code: None,
            signal: Some(11i32)
        }
    );
    assert_eq!(
        ChildStatus::from(lifecycle::Exit::Signal(0)),
        ChildStatus {
            code: None,
            signal: None
        }
    );
}

pub(crate) fn probe_argv(flags: &[&str]) -> Vec<String> {
    let mut argv = vec![dx_testing::process_probe().to_string_lossy().into_owned()];
    argv.extend(flags.iter().map(|flag| (*flag).to_owned()));
    argv
}

#[test]
fn pinned_var_classifies_values() {
    use std::ffi::OsString;
    assert_eq!(PinnedVar::classify(None), PinnedVar::Unset);
    assert_eq!(PinnedVar::classify(Some(OsString::new())), PinnedVar::Unset);
    assert_eq!(
        PinnedVar::classify(Some("relative/x".into())),
        PinnedVar::NotAbsolute
    );
    let scratch = dx_test_scratch::tempdir("dx-pinned-var-");
    let absolute = scratch.path().join("uv");
    assert_eq!(
        PinnedVar::classify(Some(absolute.clone().into())),
        PinnedVar::Path(absolute.clone())
    );
    assert_eq!(PinnedVar::Path(absolute.clone()).path(), Some(absolute));
    assert_eq!(PinnedVar::NotAbsolute.path(), None);
}

#[test]
fn a_stop_signal_maps_to_its_exit_code() {
    assert_eq!(interrupted_code(2), 130i32);
    assert_eq!(interrupted_code(15), 143i32);
}

#[test]
fn interrupted_code_saturates_instead_of_overflowing() {
    assert_eq!(interrupted_code(i32::MAX), i32::MAX);
}

#[test]
fn stdout_broken_pipe_maps_to_141() {
    assert_eq!(broken_pipe_code(), 128i32 + 13i32);
    assert_eq!(EXIT_BROKEN_PIPE, 128i32 + 13i32);
    let broken = io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe");
    assert!(is_broken_pipe_io(&broken));
    assert_eq!(stdout_io_code(&broken), 128i32 + 13i32);
    let other = io::Error::other("boom");
    assert!(!is_broken_pipe_io(&other));
    assert_eq!(stdout_io_code(&other), operational_code());
}

#[test]
fn expand_tilde_uses_home_and_leaves_user() {
    let home = || Some(OsString::from("/home/me"));
    assert_eq!(
        expand_tilde_with(Path::new("~/ws"), home()),
        PathBuf::from("/home/me").join("ws")
    );
    assert_eq!(
        expand_tilde_with(Path::new("~"), home()),
        PathBuf::from("/home/me")
    );
    assert_eq!(
        expand_tilde_with(Path::new("~other/ws"), home()),
        PathBuf::from("~other/ws")
    );
    assert_eq!(
        expand_tilde_with(Path::new("/abs/ws"), home()),
        PathBuf::from("/abs/ws")
    );
}

#[test]
fn expand_tilde_keeps_the_path_under_home() {
    let home = || Some(OsString::from("/home/me"));
    assert_eq!(
        expand_tilde_with(Path::new("~//ws"), home()),
        PathBuf::from("/home/me").join("ws")
    );
}

#[test]
fn expand_tilde_without_home_keeps_the_path() {
    assert_eq!(
        expand_tilde_with(Path::new("~/ws"), None),
        PathBuf::from("~/ws")
    );
}

#[test]
fn empty_home_leaves_tilde_path_unexpanded() {
    let env = |name: &str| (name == "HOME").then(|| OsString::from(""));
    assert_eq!(home_with(env), None);
    assert_eq!(
        expand_tilde_with(Path::new("~/ws"), home_with(env)),
        PathBuf::from("~/ws")
    );
}

#[test]
fn empty_home_falls_back_to_userprofile() {
    let env = |name: &str| match name {
        "HOME" => Some(OsString::new()),
        "USERPROFILE" => Some(OsString::from("/users/me")),
        _ => None,
    };
    assert_eq!(home_with(env), Some(OsString::from("/users/me")));
    assert_eq!(
        expand_tilde_with(Path::new("~/ws"), home_with(env)),
        PathBuf::from("/users/me").join("ws")
    );
    let empty_userprofile = |name: &str| (name == "USERPROFILE").then(OsString::new);
    assert_eq!(home_with(empty_userprofile), None);
}

#[test]
fn output_base_of_value_ignores_unset_and_empty() {
    assert_eq!(output_base_of_value(None), None);
    assert_eq!(
        output_base_of_value(Some(OsString::from(format!("{ROOT}/x/ob/execroot/_main")))),
        Some(PathBuf::from(format!("{ROOT}/x/ob")))
    );
    assert_eq!(output_base_of_value(Some(OsString::new())), None);
}

#[test]
fn override_display_joins_relative_and_keeps_absolute() {
    let base = Path::new("/base");
    assert_eq!(
        resolve_override_display(Path::new("sub/dir"), base),
        PathBuf::from("/base/sub/dir")
    );
    assert_eq!(
        resolve_override_display(Path::new("/abs/ws"), base),
        PathBuf::from("/abs/ws")
    );
}

#[test]
fn real_fs_canonicalizes_dotdot_and_trailing_slash() {
    let scratch = dx_test_scratch::tempdir("dx-workspace-canonical-");
    let root = scratch.path().to_path_buf();
    let nested = root.join("a").join("b");
    fs::create_dir_all(&nested).expect("dirs");
    fs::write(root.join("MODULE.bazel"), "module(name = \"t\")\n").expect("marker");
    let canonical_root = fs::canonicalize(&root).expect("canonical");
    let dotdot = root.join("a").join("b").join("..").join("..");
    let found = discover_real(&dotdot, None).expect("dotdot");
    assert_eq!(found, canonical_root);
    let trailing = PathBuf::from(format!("{}/", root.display()));
    let trailing_found = discover_real(&trailing, None).expect("trailing");
    assert_eq!(trailing_found, canonical_root);
    let override_dotdot = root.join("./a/../");
    let override_found =
        discover_real(&nested, Some(override_dotdot.as_path())).expect("override dotdot");
    assert_eq!(
        override_found,
        canonicalize_or_keep(&root.join("a").join(".."))
    );
    scratch.close().expect("cleanup");
}

#[test]
fn real_fs_symlinked_root_canonicalizes() {
    let scratch = dx_test_scratch::tempdir("dx-workspace-symlink-");
    let root = scratch.path().to_path_buf();
    let real = root.join("real");
    fs::create_dir_all(&real).expect("dirs");
    fs::write(real.join("MODULE.bazel"), "module(name = \"t\")\n").expect("marker");
    let alias = root.join("link");
    link(&real, &alias).expect("symlink");
    let canonical_real = fs::canonicalize(&real).expect("canonical");
    let found = discover_real(&alias.join("sub"), None).expect("symlink start");
    assert_eq!(found, canonical_real);
    let alias_found = discover_real(&root, Some(alias.as_path())).expect("symlink override");
    assert_eq!(alias_found, canonical_real);
    scratch.close().expect("cleanup");
}

#[test]
fn real_fs_dangling_marker_reports_unreadable() {
    let scratch = dx_test_scratch::tempdir("dx-workspace-broken-");
    let root = scratch.path().to_path_buf();
    let marker = root.join("MODULE.bazel");
    dx_os_sys_core::fs::link_dir(&root.join("missing-target"), &marker).expect("dangling link");
    let err = discover_real(&root, Some(root.as_path())).expect_err("broken override");
    let DiscoverError::UnreadableOverride {
        ref path,
        ref reason,
    } = err
    else {
        panic!("got {err:?}");
    };
    assert_eq!(*path, root);
    assert_eq!(
        err.to_string(),
        format!(
            "--workspace {}: MODULE.bazel is unreadable ({reason}); check the symlink target or permissions (workspace_unreadable)",
            root.display()
        )
    );
    let ancestor_err = discover_real(&root.join("sub"), None).expect_err("broken ancestor");
    let DiscoverError::UnreadableMarker {
        path: ref marker_dir,
        reason: ref marker_reason,
    } = ancestor_err
    else {
        panic!("got {ancestor_err:?}");
    };
    assert_eq!(*marker_dir, root);
    assert_eq!(
        ancestor_err.to_string(),
        format!(
            "{}/MODULE.bazel is unreadable ({marker_reason}); check the symlink target or permissions (workspace_unreadable)",
            root.display()
        )
    );
    scratch.close().expect("cleanup");
}

#[test]
fn real_fs_override_keeps_display_path() {
    let scratch = dx_test_scratch::tempdir("dx-workspace-display-");
    let root = scratch.path().to_path_buf();
    fs::create_dir_all(&root).expect("dirs");
    let display = root.join("./missing/../missing");
    let err = discover_real(&root, Some(display.as_path())).expect_err("missing");
    let expected = resolve_override_display(display.as_path(), &root);
    assert!(
        matches!(err, DiscoverError::InvalidOverride { ref path } if *path == expected),
        "got {err:?}"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn disk_space_reads_the_disk_holding_a_real_directory() {
    let scratch = dx_test_scratch::tempdir("dx-disk-space-");
    let space = disk_space(scratch.path()).expect("reads the temp dir");
    assert!(space.total > 0 && space.free <= space.total, "{space:?}");
}

#[test]
fn disk_space_reads_the_nearest_existing_ancestor() {
    let scratch = dx_test_scratch::tempdir("dx-disk-space-missing-");
    let missing = scratch.path().join("dx-missing").join("child");
    assert!(!missing.exists());
    let space = disk_space(&missing).expect("reads the temp dir");
    assert!(space.total > 0 && space.free <= space.total, "{space:?}");
}

#[test]
fn disk_space_without_an_existing_ancestor_is_none() {
    assert_eq!(disk_space(Path::new("")), None);
}

#[test]
fn local_disk_space_matches_disk_space_on_a_local_directory() {
    let scratch = dx_test_scratch::tempdir("dx-local-disk-space-");
    let missing = scratch.path().join("dx-missing").join("child");
    let local = local_disk_space(&missing).expect("the temp dir is local");
    let space = disk_space(&missing).expect("reads the temp dir");
    assert_eq!(local.total, space.total);
}

#[test]
fn local_disk_space_without_an_existing_ancestor_is_none() {
    assert_eq!(local_disk_space(Path::new("")), None);
}

#[test]
fn bazel_head_puts_startup_before_the_verb_and_options_after_verb_options() {
    let head = BazelHead {
        options: vec!["--config=dx_build_dev".to_owned()],
        settings: Vec::new(),
        startup: vec!["--output_base=/ob".to_owned()],
    };
    let argv = head.argv("run");
    let mut expected = startup_argv(&head.startup);
    expected.push("run".to_owned());
    expected.extend(rc::build_verb_options("run", &head.options));
    expected.push("--config=dx_build_dev".to_owned());
    assert_eq!(argv, expected);
    let verb = argv.iter().position(|arg| arg == "run").expect("verb");
    let config = argv
        .iter()
        .position(|arg| arg == "--config=dx_build_dev")
        .expect("config");
    assert!(argv.contains(&"--output_base=/ob".to_owned()));
    assert!(argv.iter().position(|arg| arg == "--output_base=/ob") < Some(verb));
    assert!(config > verb);
}

#[test]
fn bazel_head_settings_follow_options_for_build_like_verbs_only() {
    let head = BazelHead {
        options: vec!["--config=dx_build_dev".to_owned()],
        settings: vec!["--@rules_dx//config:x=true".to_owned()],
        startup: Vec::new(),
    };
    for verb in SHARED_SETTINGS_VERBS {
        let argv = head.argv(verb);
        assert_eq!(
            argv.last().map(String::as_str),
            Some("--@rules_dx//config:x=true"),
            "{verb}"
        );
    }
    for verb in ["fetch", "query", "info"] {
        assert!(
            !head
                .argv(verb)
                .contains(&"--@rules_dx//config:x=true".to_owned()),
            "{verb}"
        );
    }
    let bare = BazelHead {
        settings: Vec::new(),
        ..head.clone()
    };
    assert_eq!(bare.argv("build").len() + 1, head.argv("build").len());
}

fn startup_argv(startup_options: &[String]) -> Vec<String> {
    launcher_head(current(), startup_options)
}

#[test]
fn command_head_matches_the_hand_assembled_launcher_verb_and_verb_options() {
    let policy = current();
    for verb in ["build", "test", "coverage", "run", "query", "info", "fetch"] {
        for user in [&[][..], &["--config=dx".to_owned()][..]] {
            for startup in [&[][..], &["--output_base=/ob".to_owned()][..]] {
                let mut old = startup_argv(startup);
                old.push(verb.to_owned());
                old.extend(policy.verb_options(verb, user));
                assert_eq!(
                    policy.command_head(startup, verb, user),
                    old,
                    "{verb} {user:?} {startup:?}"
                );
            }
        }
    }
}

#[test]
fn settingless_argv_is_the_startup_head_and_verb() {
    let startup = vec!["--output_base=/ob".to_owned()];
    let mut expected = startup_argv(&startup);
    expected.push("query".to_owned());
    assert_eq!(settingless_argv(SettinglessVerb::Query, &startup), expected);
}

#[test]
fn default_bazel_head_is_the_bare_startup_verb_and_verb_options() {
    let mut expected = startup_argv(&[]);
    expected.push("build".to_owned());
    expected.extend(rc::build_verb_options("build", &[]));
    assert_eq!(BazelHead::default().argv("build"), expected);
}

#[test]
fn probe_is_none_when_the_program_is_missing() {
    let _fork = dx_testing::forking();
    assert_eq!(probe("dx-no-such-program-2174", ["x"]), None);
}

#[test]
fn probe_returns_stdout_only_on_success() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-probe-stdout-");
    let stub = |name: &str| {
        dx_testing::stub_tool(scratch.path(), name)
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(probe(&stub("echo-args"), ["hi"]).as_deref(), Some("hi\n"));
    assert_eq!(probe(&stub("partial-fail"), ["x"]), None);
    assert_eq!(probe(&stub("fail"), ["x"]), None);
}

#[cfg(unix)]
#[test]
fn remove_tree_deletes_read_only_trees() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = dx_test_scratch::tempdir("dx-remove-tree-");
    let build = |name: &str| {
        let dir = scratch.path().join(name).join("ro");
        fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("f");
        fs::write(&file, "x").expect("file");
        fs::set_permissions(&file, Permissions::from_mode(0o444)).expect("file");
        fs::set_permissions(&dir, Permissions::from_mode(0o555)).expect("dir");
        scratch.path().join(name)
    };
    let plain = build("plain");
    let tree = build("tree");
    let blocked = fs::remove_dir_all(&plain).is_err();
    assert!(remove_tree(&tree));
    assert!(!tree.exists());
    if blocked {
        make_writable(&plain);
    }
}

#[cfg(windows)]
#[test]
fn remove_tree_reports_a_tree_held_open() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let scratch = dx_test_scratch::tempdir("dx-remove-tree-held-");
    let tree = scratch.path().join("tree");
    fs::create_dir_all(&tree).expect("tree");
    let held = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(tree.join("f"))
        .expect("hold a file open");
    assert!(!remove_tree(&tree));
    drop(held);
    assert!(remove_tree(&tree));
}

#[cfg(unix)]
#[test]
fn remove_tree_never_chmods_a_symlink_target() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = dx_test_scratch::tempdir("dx-remove-tree-link-");
    let outside = scratch.path().join("outside");
    fs::create_dir_all(&outside).expect("outside");
    fs::set_permissions(&outside, Permissions::from_mode(0o555)).expect("outside");
    let tree = scratch.path().join("tree");
    fs::create_dir_all(&tree).expect("tree");
    symlink(&outside, tree.join("link")).expect("link");
    make_writable(&tree);
    assert!(remove_tree(&tree));
    assert!(outside.is_dir());
    let mode = fs::metadata(&outside)
        .expect("outside")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o555);
    fs::set_permissions(&outside, Permissions::from_mode(0o755)).expect("restore");
}

fn os_argv(argv: Vec<String>) -> Vec<OsString> {
    argv.into_iter().map(Into::into).collect()
}

#[test]
fn first_line_within_reads_the_first_stdout_line() {
    let _fork = dx_testing::forking();
    let argv = os_argv(probe_argv(&["--stdout-text=tool 1.2.3"]));
    assert_eq!(
        first_line_within(argv, &|| None),
        Some("tool 1.2.3".to_owned())
    );
}

#[test]
fn first_line_within_rejects_a_failing_tool() {
    let _fork = dx_testing::forking();
    let argv = os_argv(probe_argv(&["--exit-code=3"]));
    assert_eq!(first_line_within(argv, &|| None), None);
}

#[test]
fn first_line_within_runs_with_no_path() {
    let _fork = dx_testing::forking();
    let argv = os_argv(probe_argv(&["--forbid-env=PATH", "--stdout-text=x"]));
    assert_eq!(first_line_within(argv, &|| None), Some("x".to_owned()));
}

#[test]
fn version_line_of_a_missing_tool_is_none() {
    let _fork = dx_testing::forking();
    assert_eq!(
        version_line(Path::new("/nonexistent-dx-tool"), &|| None),
        None
    );
}

#[test]
fn first_line_within_ends_early_when_stopped() {
    let _fork = dx_testing::forking();
    let argv = os_argv(probe_argv(&["--stdout-text=late", "--sleep-ms=5000"]));
    assert_eq!(first_line_within(argv, &|| Some(15i32)), None);
}

#[test]
fn output_base_of_execroot_reads_the_grandparent() {
    assert_eq!(
        output_base_of_execroot(Path::new(&format!("{ROOT}/x/ob/execroot/_main"))),
        Some(PathBuf::from(format!("{ROOT}/x/ob")))
    );
}

#[test]
fn output_base_of_execroot_rejects_other_shapes() {
    for value in [
        "",
        "_main",
        "execroot/_main",
        "/x/ob/_main",
        "/",
        "/execroot",
    ] {
        assert_eq!(output_base_of_execroot(Path::new(value)), None, "{value}");
    }
    let rooted = format!("{ROOT}/x/ob/_main");
    assert_eq!(
        output_base_of_execroot(Path::new(&rooted)),
        None,
        "{rooted}"
    );
}

#[test]
fn runner_defaults_forward_to_run() {
    let argv = ["tool".to_owned()];
    let cwd = Path::new("/");
    assert_eq!(
        Plain.run_hermetic(&argv, cwd, &[]).expect("runs").code,
        Some(3i32)
    );
    let ran = Plain.run_app(&argv, cwd, &[], None, &[]).expect("runs");
    assert_eq!(ran.expect("not withdrawn").code, Some(3i32));
}

#[test]
fn runner_defaults_honor_withdrawal() {
    let argv = ["tool".to_owned()];
    let cwd = Path::new("/");
    let withdrawn = Plain
        .run_withdrawable(&argv, cwd, &[], &|| true)
        .expect("ok");
    assert_eq!(withdrawn, None);
    let withdraw: &dyn Fn() -> bool = &|| true;
    let app = Plain
        .run_app(&argv, cwd, &[], Some(withdraw), &[])
        .expect("ok");
    assert_eq!(app, None);
}

#[test]
fn runner_defaults_know_no_tools() {
    assert_eq!(Plain.pinned_tool("DX_ANY"), PinnedVar::Unset);
    assert_eq!(Plain.tool_version(Path::new("/bin/true")), None);
    assert_eq!(Plain.free_disk_bytes(Path::new("/")), None);
}

#[test]
fn real_marker_hint_reports_only_a_broken_marker() {
    let scratch = dx_test_scratch::tempdir("dx-marker-hint-");
    let root = scratch.path();
    assert_eq!(broken_marker_hint(root), None);
    let plain = scratch.path().join("plain");
    fs::create_dir_all(&plain).expect("plain");
    fs::write(plain.join("MODULE.bazel"), "").expect("marker");
    assert_eq!(broken_marker_hint(&plain), None);
    let target = root.join("target-dir");
    fs::create_dir_all(&target).expect("target");
    link(&target, &root.join("MODULE.bazel")).expect("link");
    assert_eq!(
        broken_marker_hint(root).as_deref(),
        Some("symlink target is not a regular file")
    );
}

#[test]
fn expand_tilde_keeps_a_path_that_is_not_utf8() {
    #[cfg(unix)]
    let text = {
        use std::os::unix::ffi::OsStrExt as _;
        OsStr::from_bytes(b"~/\xff").to_owned()
    };
    #[cfg(windows)]
    let text = {
        use std::os::windows::ffi::OsStringExt as _;
        OsString::from_wide(&[u16::from(b'~'), u16::from(b'/'), 0xD800])
    };
    let path = Path::new(&text);
    assert_eq!(expand_tilde(path), path);
}

#[cfg(unix)]
pub(crate) fn link(target: &Path, link: &Path) -> io::Result<()> {
    symlink(target, link)
}

#[cfg(windows)]
pub(crate) fn link(target: &Path, link: &Path) -> io::Result<()> {
    if target.is_dir() {
        dx_os_sys_core::fs::link_dir(target, link)
    } else {
        fs::hard_link(target, link)
    }
}

#[cfg(windows)]
#[test]
fn disk_space_of_a_missing_directory_is_none() {
    let scratch = dx_test_scratch::tempdir("dx-no-such-dir-");
    let missing = scratch.path().join("dx-no-such-dir-8104");
    assert_eq!(dir_disk_space(&missing), None);
}

#[test]
fn pinned_env_reads_an_unset_variable() {
    assert_eq!(pinned_env("DX_PROCESS_TEST_NEVER_SET"), PinnedVar::Unset);
}

#[test]
fn head_settings_respell_the_rules_dx_repo() {
    assert_eq!(head_settings("rules_dx"), BAZEL_SETTINGS);
    let respelled = head_settings("my_dx");
    assert_eq!(respelled.len(), BAZEL_SETTINGS.len(), "{respelled:?}");
    for (got, setting) in respelled.iter().zip(BAZEL_SETTINGS) {
        assert_eq!(
            got.strip_prefix("--@my_dx//"),
            setting.strip_prefix("--@rules_dx//"),
            "only the repo name of {setting} changes"
        );
    }
}

#[test]
fn only_a_preset_with_every_rust_setting_sets_them() {
    let lines: Vec<String> = head_settings("my_dx")
        .iter()
        .map(|setting| format!("build {setting}\r\n"))
        .collect();
    let rust = format!("# The rust setup flags.\r\n{}", lines.concat());
    assert!(preset_sets_settings(&rust, "my_dx"));
    assert!(!preset_sets_settings(&rust, "rules_dx"));
    let (_, all_but_last) = lines.split_last().expect("dx sets settings");
    assert!(!preset_sets_settings(&all_but_last.concat(), "my_dx"));
    assert!(!preset_sets_settings(
        &rust.replace("build ", "# build "),
        "my_dx"
    ));
    let preset = dx_preset::render_with("my_dx", Some(true));
    assert!(!preset_sets_settings(&preset, "my_dx"));
    assert!(!preset_sets_settings("", "my_dx"));
}

#[test]
fn constructors_carry_the_documented_error_kind() {
    use dx_error::ErrorKind;
    assert_eq!(conflicting_option("x").kind(), ErrorKind::Usage);
    assert_eq!(startup_option("x").kind(), ErrorKind::Usage);
    assert_eq!(test_binary_args("x").kind(), ErrorKind::Usage);
    assert_eq!(invalid_required_option("x").kind(), ErrorKind::Failure);
    assert_eq!(invalid_setting("x").kind(), ErrorKind::Failure);
    assert_eq!(unsupported_command("x").kind(), ErrorKind::Failure);
}

#[test]
fn github_token_prefers_gh_token_and_skips_empty_values() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|entry| entry.0 == name)
                .map(|entry| (*entry.1).to_owned())
        }
    };
    let no_gh = || None;
    assert_eq!(
        github_token_from(env(&[("GITHUB_TOKEN", "b"), ("GH_TOKEN", "a")]), no_gh),
        Some("a".to_owned())
    );
    assert_eq!(
        github_token_from(env(&[("GH_TOKEN", ""), ("GITHUB_TOKEN", "b")]), no_gh),
        Some("b".to_owned())
    );
    assert_eq!(github_token_from(env(&[("GH_TOKEN", "")]), no_gh), None);
}

#[test]
fn github_token_falls_back_to_the_gh_login_only_without_an_env_token() {
    let none = |_: &str| None;
    assert_eq!(
        github_token_from(none, || Some("gho_x\n".to_owned())),
        Some("gho_x".to_owned())
    );
    assert_eq!(github_token_from(none, || Some("\n".to_owned())), None);
    assert_eq!(
        github_token_from(
            |name: &str| (name == "GITHUB_TOKEN").then(|| "env".to_owned()),
            || panic!("gh must not run when the environment has a token")
        ),
        Some("env".to_owned())
    );
}
