use super::*;

use std::collections::{HashMap, HashSet};

#[cfg(windows)]
const ROOT: &str = "C:";
#[cfg(not(windows))]
const ROOT: &str = "";

struct FakeFs {
    files: HashSet<PathBuf>,
    broken: HashMap<PathBuf, String>,
}

impl FakeFs {
    fn with_files(paths: &[&str]) -> FakeFs {
        FakeFs {
            files: paths.iter().map(PathBuf::from).collect(),
            broken: HashMap::new(),
        }
    }
}

impl Fs for FakeFs {
    fn is_file(&self, path: &Path) -> bool {
        self.files.contains(path)
    }

    fn broken_marker_hint(&self, dir: &Path) -> Option<String> {
        self.broken.get(dir).cloned()
    }
}

#[test]
fn discovers_module_at_start() {
    let fs = FakeFs::with_files(&["/repo/MODULE.bazel"]);
    let found = discover(Path::new("/repo/sub/dir"), None, &fs).expect("discover");
    assert_eq!(found, PathBuf::from("/repo"));
}

#[test]
fn discovers_module_at_start_itself() {
    let fs = FakeFs::with_files(&["/repo/MODULE.bazel"]);
    let found = discover(Path::new("/repo"), None, &fs).expect("discover");
    assert_eq!(found, PathBuf::from("/repo"));
}

#[test]
fn override_with_module_wins() {
    let fs = FakeFs::with_files(&["/other/MODULE.bazel"]);
    let found = discover(Path::new("/repo/sub"), Some(Path::new("/other")), &fs).expect("override");
    assert_eq!(found, PathBuf::from("/other"));
}

#[test]
fn override_without_marker_fails() {
    let fs = FakeFs::with_files(&[]);
    let err = discover(Path::new("/repo"), Some(Path::new("/other")), &fs).expect_err("must fail");
    assert_eq!(
        err,
        DiscoverError::InvalidOverride {
            path: PathBuf::from("/other"),
        }
    );
    assert!(err.to_string().contains("--workspace"));
    assert!(err.to_string().contains("/other"));
}

#[test]
fn override_with_legacy_reports_migration() {
    let fs = FakeFs::with_files(&["/other/WORKSPACE"]);
    let err = discover(Path::new("/repo"), Some(Path::new("/other")), &fs).expect_err("must fail");
    assert_eq!(
        err,
        DiscoverError::UnsupportedLegacy {
            dir: PathBuf::from("/other"),
        }
    );
    assert!(err.to_string().contains("add MODULE.bazel"));
}

#[test]
fn legacy_workspace_bazel_reports_migration() {
    let fs = FakeFs::with_files(&["/repo/WORKSPACE.bazel"]);
    let err = discover(Path::new("/repo/sub"), None, &fs).expect_err("must fail");
    assert!(matches!(err, DiscoverError::UnsupportedLegacy { .. }));
    assert!(err.to_string().contains("WORKSPACE"));
}

#[test]
fn missing_module_lists_searched_and_suggests_override() {
    let fs = FakeFs::with_files(&[]);
    let err = discover(Path::new("/repo/sub"), None, &fs).expect_err("must fail");
    assert!(
        matches!(&err, DiscoverError::NotFound { searched } if searched.contains(&PathBuf::from("/repo/sub")))
    );
    assert!(
        matches!(&err, DiscoverError::NotFound { searched } if searched.contains(&PathBuf::from("/repo")))
    );
    assert!(err.to_string().contains("--workspace"));
    assert!(err.to_string().contains("or run dx init here to start one"));
}

#[test]
fn nearest_legacy_wins_over_distant_module() {
    let fs = FakeFs::with_files(&["/repo/MODULE.bazel", "/repo/sub/WORKSPACE"]);
    let found = discover(Path::new("/repo/sub"), None, &fs).expect("module wins");
    assert_eq!(found, PathBuf::from("/repo"));
}

#[test]
fn real_fs_roundtrip_discovers_workspace() {
    let scratch = dx_test_scratch::scratch("dx-discover-").unwrap();
    let root = scratch.path().to_path_buf();
    let nested = root.join("a").join("b");
    std::fs::create_dir_all(&nested).expect("dirs");
    std::fs::write(root.join("MODULE.bazel"), "module(name = \"t\")\n").expect("marker");
    let found = discover_real(&nested, None).expect("real discover");
    let root = root.canonicalize().expect("canonical root");
    assert_eq!(found, root);
    scratch.close().expect("cleanup");
}

#[test]
fn real_fs_missing_module_suggests_override() {
    let scratch = dx_test_scratch::scratch("dx-missing-").unwrap();
    let root = scratch.path().to_path_buf();
    std::fs::create_dir_all(&root).expect("dirs");
    // On Windows the test tmpdir sits inside the execroot, below its MODULE.bazel.
    let canonical = root.canonicalize().expect("canonical root");
    let outcome = discover_real(&root, None).map_err(|err| err.to_string());
    let escaped = outcome
        .as_ref()
        .is_ok_and(|found| !found.starts_with(&canonical));
    let suggested = outcome
        .as_ref()
        .is_err_and(|err| err.contains("--workspace"));
    assert!(escaped || suggested, "{outcome:?}");
    scratch.close().expect("cleanup");
}

#[test]
fn bazel_run_dir_keeps_absolute_values_and_falls_back_to_cwd() {
    let scratch = dx_test_scratch::scratch("dx-bazel-run-dir-").unwrap();
    let cwd = scratch.path().join("cwd");
    let given = scratch.path().join("given");
    std::fs::create_dir_all(&cwd).expect("cwd");
    std::fs::create_dir_all(&given).expect("given");
    let canonical_cwd = cwd.canonicalize().expect("canonical cwd");
    assert_eq!(
        bazel_run_dir(Some(given.as_os_str()), &cwd),
        given.canonicalize().expect("canonical given")
    );
    assert_eq!(
        bazel_run_dir(Some(std::ffi::OsStr::new("relative/x")), &cwd),
        canonical_cwd
    );
    assert_eq!(bazel_run_dir(None, &cwd), canonical_cwd);
    let missing = scratch.path().join("missing");
    assert_eq!(bazel_run_dir(Some(missing.as_os_str()), &cwd), missing);
    scratch.close().expect("cleanup");
}

#[test]
fn current_directory_is_the_process_cwd_outside_bazel_run() {
    assert!(std::env::var_os("BUILD_WORKING_DIRECTORY").is_none());
    assert_eq!(
        current_directory().expect("current directory"),
        canonicalize_or_keep(&std::env::current_dir().expect("cwd"))
    );
}

#[test]
fn bazel_run_dir_resolves_workspace_and_here_outside_the_runfiles_cwd() {
    let scratch = dx_test_scratch::scratch("dx-bazel-run-here-").unwrap();
    let ws = scratch.path().join("ws");
    let sub = ws.join("pkg").join("sub");
    let runfiles = scratch.path().join("runfiles");
    std::fs::create_dir_all(&sub).expect("sub");
    std::fs::create_dir_all(&runfiles).expect("runfiles");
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
fn launcher_has_no_fallback() {
    assert_eq!(launcher_argv0(), "bazel");
    assert_eq!(WORKFLOW_STARTUP_OPTS, &["--nohome_rc", "--nosystem_rc"]);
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
    let summary = operation_summary("lint", "analysis", &Scope::Repository);
    assert_eq!(summary, "Running lint analysis for //...");
    let summary = operation_summary(
        "lint",
        "analysis",
        &Scope::Pattern("//src/auth/...".to_owned()),
    );
    assert_eq!(summary, "Running lint analysis for //src/auth/...");
}

#[test]
fn protected_check_accepts_repeated_required_value() {
    let protected = vec![ProtectedFlag {
        name: "keep_going".to_owned(),
        required: Some("--keep_going".to_owned()),
        allowed: Vec::new(),
    }];
    let kept = check_protected(&["--keep_going".to_owned()], &protected).expect("repeat");
    assert_eq!(kept, vec!["--keep_going".to_owned()]);
}

#[test]
fn protected_check_rejects_conflict_without_echoing_values() {
    let protected = vec![ProtectedFlag {
        name: "keep_going".to_owned(),
        required: Some("--keep_going".to_owned()),
        allowed: Vec::new(),
    }];
    let err =
        check_protected(&["--keep_going=false".to_owned()], &protected).expect_err("conflict");
    assert_eq!(err.kind(), dx_error::ErrorKind::Usage);
    assert!(err.to_string().contains("conflicting_option"));
    assert!(!err.to_string().contains("false"));
    assert!(err.to_string().contains("--keep_going"));
}

#[test]
fn protected_check_rejects_bare_name_against_valued_requirement() {
    let protected = vec![ProtectedFlag {
        name: "config".to_owned(),
        required: Some("--config=dx".to_owned()),
        allowed: Vec::new(),
    }];
    let err = check_protected(&["--config=other".to_owned()], &protected).expect_err("conflict");
    assert_eq!(err.kind(), dx_error::ErrorKind::Usage);
    assert!(err.to_string().contains("conflicting_option"));
    assert!(!err.to_string().contains("other"));
    assert!(!err.to_string().contains("dx"));
    assert!(err.to_string().contains("--config"));
}

#[test]
fn protected_check_accepts_allowed_extras_beside_required() {
    let protected = vec![ProtectedFlag {
        name: "config".to_owned(),
        required: Some("--config=dx".to_owned()),
        allowed: vec!["--config=ci".to_owned()],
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
    assert_eq!(err.kind(), dx_error::ErrorKind::Usage);
    assert!(err.to_string().contains("conflicting_option"));
}

#[test]
fn protected_check_rejects_unconditional_flag() {
    let protected = vec![ProtectedFlag {
        name: "build_event_json_file".to_owned(),
        required: None,
        allowed: Vec::new(),
    }];
    let err = check_protected(
        &["--build_event_json_file=/tmp/bep.json".to_owned()],
        &protected,
    )
    .expect_err("conflict");
    assert_eq!(err.kind(), dx_error::ErrorKind::Usage);
    assert!(err.to_string().contains("conflicting_option"));
    assert!(!err.to_string().contains("/tmp/bep.json"));
}

#[test]
fn protected_check_preserves_unrelated_order() {
    let protected = vec![ProtectedFlag {
        name: "keep_going".to_owned(),
        required: Some("--keep_going".to_owned()),
        allowed: Vec::new(),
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
    assert!(flag_name("--").is_none());
    assert!(flag_name("plain").is_none());
}

#[test]
fn internal_errors_render_without_echoing_values() {
    let err = invalid_required_option("keep_going");
    assert!(err.to_string().contains("--keep_going"));
    let err = invalid_setting("clippy_output_diagnostics=true");
    assert!(err.to_string().contains("malformed required setting"));
    let err = unsupported_command("lint");
    assert!(err.to_string().contains("lint"));
    assert!(err.to_string().ends_with(BUG_REPORT_HINT));
}

#[test]
fn workflow_argv_orders_startup_command_user_required_labels() {
    let protected = vec![ProtectedFlag {
        name: "keep_going".to_owned(),
        required: Some("--keep_going".to_owned()),
        allowed: Vec::new(),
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
        vec![
            "bazel",
            "--nohome_rc",
            "--nosystem_rc",
            "build",
            "--jobs=4",
            "--keep_going",
            "--keep_going",
            "--config=dx",
            "//...",
        ]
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
        vec![
            "bazel",
            "--nohome_rc",
            "--nosystem_rc",
            "test",
            "--config=remote",
            "--remote_download_minimal",
            "--jobs=4",
            "--remote_download_outputs=all",
            "//...",
        ]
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
    assert_eq!(err, startup_option("output_base"));
    assert!(err.to_string().contains("native bazel"));
    assert!(!err.to_string().contains("/tmp/x"));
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
        assert_eq!(err, test_binary_args("test_arg"), "{command}");
        assert!(err.to_string().contains("native bazel"), "{command}: {err}");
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
                "case with spaces héllo".to_owned(),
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
            vec![
                "bazel",
                "--nohome_rc",
                "--nosystem_rc",
                command,
                "--test_arg=--exact",
                "--test_arg",
                "case with spaces héllo",
                "--jobs=4",
                "--keep_going",
                "//...",
            ],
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
        name: "build_event_json_file".to_owned(),
        required: None,
        allowed: Vec::new(),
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
    assert_eq!(err.kind(), dx_error::ErrorKind::Usage);
    assert!(err.to_string().contains("conflicting_option"));
    let err = build_workflow_argv(
        "test",
        &["--output_base=/tmp/x".to_owned()],
        &[],
        &[],
        &["//...".to_owned()],
        &[],
    )
    .expect_err("startup option");
    assert_eq!(err.kind(), dx_error::ErrorKind::Usage);
}

#[test]
fn qualified_startup_options_validate_as_single_tokens() {
    for token in [
        "--output_base=/tmp/x",
        "--output_user_root=/tmp/y",
        "--output_base=/tmp/a b/ünïcode",
    ] {
        assert_eq!(
            validate_startup_option(token).expect("qualified"),
            token.to_owned(),
            "{token} must pass through as one token"
        );
    }
    for token in ["--output_base", "--output_base=", "--output_user_root"] {
        let err = validate_startup_option(token).expect_err("missing value");
        assert_eq!(
            err,
            StartupOptionError::MissingValue {
                flag: token
                    .strip_prefix("--")
                    .expect("flag")
                    .split('=')
                    .next()
                    .expect("name")
                    .to_owned(),
            },
            "{token}"
        );
        assert!(err.to_string().contains("missing value"), "{token}: {err}");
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
        assert!(err.to_string().contains("unsupported"), "{token:?}: {err}");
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
            "--output_user_root=/tmp/ünïcode".to_owned(),
        ],
    )
    .expect("argv");
    assert_eq!(
        argv,
        vec![
            "bazel",
            "--nohome_rc",
            "--nosystem_rc",
            "--output_base=/tmp/a b",
            "--output_user_root=/tmp/ünïcode",
            "test",
            "--jobs=4",
            "--config=dx",
            "//...",
        ]
    );
}

#[test]
fn execution_gaps_forwarding_matrix_is_wont_fix() {
    for startup in [
        "--bazelrc=/tmp/rc",
        "--home_rc",
        "--nohome_rc",
        "--system_rc",
        "--nosystem_rc",
        "--output_base=/tmp/x",
        "--output_user_root=/tmp/y",
        "--host_jvm_args=-Xmx1g",
        "--server_jvm_out=/tmp/jvm.out",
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
        assert!(
            err.kind() == dx_error::ErrorKind::Usage,
            "{startup} produced {err:?}"
        );
        assert!(err.to_string().contains("native bazel"), "{startup}: {err}");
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
        assert!(
            err.kind() == dx_error::ErrorKind::Usage,
            "{binary} produced {err:?}"
        );
    }
}

#[test]
fn quality_workflows_reject_nokeep_going() {
    let protected = vec![
        ProtectedFlag {
            name: "keep_going".to_owned(),
            required: Some("--keep_going".to_owned()),
            allowed: Vec::new(),
        },
        ProtectedFlag {
            name: "nokeep_going".to_owned(),
            required: None,
            allowed: Vec::new(),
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
    assert_eq!(err.kind(), dx_error::ErrorKind::Usage);
    assert!(err.to_string().contains("conflicting_option"));
}

#[test]
fn workflow_argv_rejects_protected_conflicts() {
    let protected = vec![ProtectedFlag {
        name: "build_event_json_file".to_owned(),
        required: None,
        allowed: Vec::new(),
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
    assert_eq!(err.kind(), dx_error::ErrorKind::Usage);
    assert!(!err.to_string().contains("/tmp/bep.json"));
    assert!(!err.to_string().contains("/tmp/required.json"));
}

#[test]
fn dx_exit_codes_are_frozen() {
    assert_eq!(EXIT_SUCCESS, 0);
    assert_eq!(operational_code(), 1);
    assert_eq!(pre_exec_code(), 2);
}

fn arena_defaults(vars: &[(&str, &str)], linux: bool) -> Vec<(&'static str, &'static str)> {
    let get = |name: &str| {
        vars.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| std::ffi::OsString::from(value))
    };
    bazel_env_defaults(&get, linux)
}

#[test]
fn bazel_env_defaults_mark_the_child_and_set_arena_max_only_when_free() {
    let child = ("DX_BAZEL_CHILD", "1");
    let default = vec![child, ("MALLOC_ARENA_MAX", "2")];
    assert_eq!(arena_defaults(&[], true), default);
    assert_eq!(arena_defaults(&[("MALLOC_ARENA_MAX", "8")], true), [child]);
    assert_eq!(arena_defaults(&[("MALLOC_ARENA_MAX", "")], true), [child]);
    assert_eq!(
        arena_defaults(&[("GLIBC_TUNABLES", "glibc.malloc.arena_max=4")], true),
        [child]
    );
    assert_eq!(
        arena_defaults(&[("GLIBC_TUNABLES", "glibc.malloc.tcache_count=0")], true),
        default
    );
    assert_eq!(arena_defaults(&[], false), [child]);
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
        is_ci_value(std::env::var("CI").ok().as_deref()),
        "is_ci must delegate to is_ci_value"
    );
}

struct FakeRunner {
    status: ChildStatus,
}

impl Runner for FakeRunner {
    fn run(&self, argv: &[String], cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        assert_ne!(argv, [] as [String; 0]);
        assert!(cwd.is_absolute() || cwd.as_os_str() == ".");
        Ok(self.status.clone())
    }
}

#[test]
fn fake_runner_substitutes_the_boundary() {
    let runner = FakeRunner {
        status: ChildStatus::exited(3),
    };
    let status = runner
        .run(
            &["bazel".to_owned(), "build".to_owned()],
            Path::new("."),
            &[],
        )
        .expect("fake");
    assert_eq!(status.code, Some(3));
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
            code: Some(3),
            signal: None
        }
    );
    assert_eq!(
        ChildStatus::from(lifecycle::Exit::Signal(11)),
        ChildStatus {
            code: None,
            signal: Some(11)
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

/// A probe argv that runs the Bazel-built probe with the given flags.
pub(crate) fn probe_argv(flags: &[&str]) -> Vec<String> {
    let mut argv = vec![dx_testing::process_probe().to_string_lossy().into_owned()];
    argv.extend(flags.iter().map(|flag| (*flag).to_owned()));
    argv
}

#[test]
fn pinned_tool_defaults_to_unset() {
    let runner = FakeRunner {
        status: ChildStatus::exited(0),
    };
    assert_eq!(runner.pinned_tool("DX_UV_BIN"), PinnedVar::Unset);
    assert_eq!(runner.pinned_tool("DX_GITLEAKS_BIN"), PinnedVar::Unset);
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
    let scratch = dx_test_scratch::scratch("dx-pinned-var-").unwrap();
    let absolute = scratch.path().join("uv");
    assert_eq!(
        PinnedVar::classify(Some(absolute.clone().into())),
        PinnedVar::Path(absolute.clone())
    );
    assert_eq!(PinnedVar::Path(absolute.clone()).path(), Some(absolute));
    assert_eq!(PinnedVar::NotAbsolute.path(), None);
}

#[test]
fn a_recorded_stop_signal_is_reported_with_its_exit_code() {
    assert_eq!(interrupted(), None);
    #[cfg(windows)]
    {
        use crate::lifecycle::test_exports::RecordStop;
        use dx_os_sys::console::{CtrlEvent, CtrlHandler};
        assert!(!RecordStop::handle(CtrlEvent::Close));
        assert_eq!(interrupted(), None);
        assert!(RecordStop::handle(CtrlEvent::C));
        assert_eq!(interrupted(), Some(2));
    }
    record_interrupt(2);
    assert_eq!(interrupted(), Some(2));
    assert_eq!(interrupted_code(2), 130);
    assert_eq!(interrupted_code(15), 143);
}

#[test]
fn interrupted_code_saturates_instead_of_overflowing() {
    assert_eq!(interrupted_code(i32::MAX), i32::MAX);
}

#[test]
fn stdout_broken_pipe_maps_to_141() {
    assert_eq!(broken_pipe_code(), 128 + 13);
    assert_eq!(EXIT_BROKEN_PIPE, 128 + 13);
    let broken = io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe");
    assert!(is_broken_pipe_io(&broken));
    assert_eq!(stdout_io_code(&broken), 128 + 13);
    let other = io::Error::other("boom");
    assert!(!is_broken_pipe_io(&other));
    assert_eq!(stdout_io_code(&other), operational_code());
}

#[test]
fn override_broken_marker_reports_unreadable() {
    let mut fs = FakeFs::with_files(&[]);
    fs.broken.insert(
        PathBuf::from("/other"),
        "No such file or directory".to_owned(),
    );
    let err = discover(Path::new("/repo"), Some(Path::new("/other")), &fs).expect_err("broken");
    assert!(matches!(err, DiscoverError::UnreadableOverride { .. }));
    assert!(err.to_string().contains("workspace_unreadable"));
    assert!(err.to_string().contains("/other"));
    assert!(err.to_string().contains("No such file"));
}

#[test]
fn ancestor_broken_marker_reports_unreadable() {
    let mut fs = FakeFs::with_files(&[]);
    fs.broken.insert(
        PathBuf::from("/repo"),
        "No such file or directory".to_owned(),
    );
    let err = discover(Path::new("/repo/sub"), None, &fs).expect_err("broken ancestor");
    assert!(matches!(err, DiscoverError::UnreadableMarker { .. }));
    assert!(err.to_string().contains("workspace_unreadable"));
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
    drop(expand_tilde(Path::new("~")));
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
    let scratch = dx_test_scratch::scratch("dx-workspace-canonical-").unwrap();
    let root = scratch.path().to_path_buf();
    let nested = root.join("a").join("b");
    std::fs::create_dir_all(&nested).expect("dirs");
    std::fs::write(root.join("MODULE.bazel"), "module(name = \"t\")\n").expect("marker");
    let canonical_root = std::fs::canonicalize(&root).expect("canonical");
    let dotdot = root.join("a").join("b").join("..").join("..");
    let found = discover_real(&dotdot, None).expect("dotdot");
    assert_eq!(found, canonical_root);
    let trailing = PathBuf::from(format!("{}/", root.display()));
    let found = discover_real(&trailing, None).expect("trailing");
    assert_eq!(found, canonical_root);
    let override_dotdot = root.join("./a/../");
    let found = discover_real(&nested, Some(override_dotdot.as_path())).expect("override dotdot");
    assert_eq!(found, canonicalize_or_keep(&root.join("a").join("..")));
    scratch.close().expect("cleanup");
}

#[cfg(unix)]
#[test]
fn real_fs_symlinked_root_canonicalizes() {
    let scratch = dx_test_scratch::scratch("dx-workspace-symlink-").unwrap();
    let root = scratch.path().to_path_buf();
    let real = root.join("real");
    std::fs::create_dir_all(&real).expect("dirs");
    std::fs::write(real.join("MODULE.bazel"), "module(name = \"t\")\n").expect("marker");
    let link = root.join("link");
    std::os::unix::fs::symlink(&real, &link).expect("symlink");
    let canonical_real = std::fs::canonicalize(&real).expect("canonical");
    let found = discover_real(&link.join("sub"), None).expect("symlink start");
    assert_eq!(found, canonical_real);
    let found = discover_real(&root, Some(link.as_path())).expect("symlink override");
    assert_eq!(found, canonical_real);
    scratch.close().expect("cleanup");
}

#[test]
fn real_fs_broken_marker_carries_io_hint() {
    let scratch = dx_test_scratch::scratch("dx-workspace-broken-").unwrap();
    let root = scratch.path().to_path_buf();
    std::fs::create_dir_all(&root).expect("dirs");
    let missing = root.join("missing-target");
    let marker = root.join("MODULE.bazel");
    link(&missing, &marker).expect("broken link");
    let err = discover_real(&root, Some(root.as_path())).expect_err("broken override");
    assert!(
        matches!(err, DiscoverError::UnreadableOverride { .. }),
        "got {err:?}"
    );
    assert!(err.to_string().contains("workspace_unreadable"));
    let err = discover_real(&root.join("sub"), None).expect_err("broken ancestor");
    assert!(
        matches!(err, DiscoverError::UnreadableMarker { .. }),
        "got {err:?}"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn real_fs_override_keeps_display_path() {
    let scratch = dx_test_scratch::scratch("dx-workspace-display-").unwrap();
    let root = scratch.path().to_path_buf();
    std::fs::create_dir_all(&root).expect("dirs");
    let display = root.join("./missing/../missing");
    let err = discover_real(&root, Some(display.as_path())).expect_err("missing");
    let expected = resolve_override_display(display.as_path(), &root);
    assert!(
        matches!(&err, DiscoverError::InvalidOverride { path } if *path == expected),
        "got {err:?}"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn free_disk_bytes_defaults_to_unknown() {
    struct Plain;
    impl Runner for Plain {
        fn run(&self, _: &[String], _: &Path, _: &[(&str, &str)]) -> io::Result<ChildStatus> {
            Ok(ChildStatus::exited(0))
        }
    }
    assert_eq!(Plain.free_disk_bytes(Path::new("/")), None);
    assert!(Plain.run(&[], Path::new("/"), &[]).is_ok());
}

#[test]
fn disk_space_reads_the_disk_holding_a_real_directory() {
    let scratch = dx_test_scratch::scratch("dx-disk-space-").unwrap();
    let space = disk_space(scratch.path()).expect("reads the temp dir");
    assert!(space.total > 0 && space.free <= space.total, "{space:?}");
}

#[test]
fn disk_space_reads_the_nearest_existing_ancestor() {
    let scratch = dx_test_scratch::scratch("dx-disk-space-missing-").unwrap();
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
fn bazel_head_puts_startup_before_the_verb_and_options_after_verb_options() {
    let head = BazelHead {
        startup: vec!["--output_base=/ob".to_owned()],
        options: vec!["--config=dx_build_dev".to_owned()],
        settings: Vec::new(),
    };
    let argv = head.argv("run");
    let mut expected = startup_argv(&head.startup);
    expected.push("run".to_owned());
    expected.extend(build_verb_options("run", &head.options));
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
        startup: Vec::new(),
        options: vec!["--config=dx_build_dev".to_owned()],
        settings: vec!["--@rules_dx//config:x=true".to_owned()],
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
            !head.argv(verb).iter().any(|arg| arg.contains("config:x")),
            "{verb}"
        );
    }
    let bare = BazelHead {
        settings: Vec::new(),
        ..head.clone()
    };
    assert_eq!(bare.argv("build").len() + 1, head.argv("build").len());
}

#[test]
fn default_bazel_head_is_the_bare_startup_verb_and_verb_options() {
    let mut expected = startup_argv(&[]);
    expected.push("build".to_owned());
    expected.extend(build_verb_options("build", &[]));
    assert_eq!(BazelHead::default().argv("build"), expected);
}

#[test]
fn probe_is_none_when_the_program_is_missing() {
    let _fork = dx_testing::forking();
    assert_eq!(probe("dx-no-such-program-2174", ["x"]), None);
}

#[cfg(unix)]
#[test]
fn probe_returns_stdout_only_on_success() {
    let _fork = dx_testing::forking();
    assert_eq!(probe("sh", ["-c", "echo hi"]).as_deref(), Some("hi\n"));
    assert_eq!(probe("sh", ["-c", "echo partial; exit 1"]), None);
    assert_eq!(probe("false", std::iter::empty::<&str>()), None);
}

#[cfg(windows)]
#[test]
fn probe_returns_stdout_only_on_success() {
    let _fork = dx_testing::forking();
    assert!(probe("cmd", ["/C", "echo hi"]).is_some_and(|text| text.starts_with("hi")));
    assert_eq!(probe("cmd", ["/C", "exit 1"]), None);
}

#[cfg(unix)]
#[test]
fn remove_tree_deletes_read_only_trees() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = dx_test_scratch::scratch("dx-remove-tree-").unwrap();
    let build = |name: &str| {
        let dir = scratch.path().join(name).join("ro");
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("f");
        std::fs::write(&file, "x").expect("file");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).expect("file");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).expect("dir");
        scratch.path().join(name)
    };
    let plain = build("plain");
    let tree = build("tree");
    let blocked = std::fs::remove_dir_all(&plain).is_err();
    assert!(remove_tree(&tree));
    assert!(!tree.exists());
    // As root the permission bits are ignored and `plain` is already gone.
    if blocked {
        make_writable(&plain);
    }
}

#[cfg(windows)]
#[test]
fn remove_tree_reports_a_tree_held_open() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let scratch = dx_test_scratch::scratch("dx-remove-tree-held-").unwrap();
    let tree = scratch.path().join("tree");
    std::fs::create_dir_all(&tree).expect("tree");
    let held = std::fs::OpenOptions::new()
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
    let scratch = dx_test_scratch::scratch("dx-remove-tree-link-").unwrap();
    let outside = scratch.path().join("outside");
    std::fs::create_dir_all(&outside).expect("outside");
    std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o555)).expect("outside");
    let tree = scratch.path().join("tree");
    std::fs::create_dir_all(&tree).expect("tree");
    std::os::unix::fs::symlink(&outside, tree.join("link")).expect("link");
    make_writable(&tree);
    assert!(remove_tree(&tree));
    assert!(outside.is_dir());
    let mode = std::fs::metadata(&outside)
        .expect("outside")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o555);
    std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o755)).expect("restore");
}

fn os_argv(argv: Vec<String>) -> Vec<std::ffi::OsString> {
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
    let argv = os_argv(probe_argv(&["--sleep-ms=60000"]));
    let started = std::time::Instant::now();
    assert_eq!(first_line_within(argv, &|| Some(15)), None);
    assert!(started.elapsed() < VERSION_TIMEOUT);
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

struct Plain;

impl Runner for Plain {
    fn run(&self, _: &[String], _: &Path, _: &[(&str, &str)]) -> io::Result<ChildStatus> {
        Ok(ChildStatus::exited(3))
    }
}

#[test]
fn runner_defaults_forward_to_run() {
    let argv = ["tool".to_owned()];
    let cwd = Path::new("/");
    assert_eq!(
        Plain.run_hermetic(&argv, cwd, &[]).expect("runs").code,
        Some(3)
    );
    let ran = Plain.run_app(&argv, cwd, &[], None, &[]).expect("runs");
    assert_eq!(ran.expect("not withdrawn").code, Some(3));
}

#[test]
fn runner_defaults_honor_withdrawal() {
    let argv = ["tool".to_owned()];
    let cwd = Path::new("/");
    let withdrawn = Plain
        .run_withdrawable(&argv, cwd, &[], &|| true)
        .expect("ok");
    assert!(withdrawn.is_none());
    let withdraw: &dyn Fn() -> bool = &|| true;
    let app = Plain
        .run_app(&argv, cwd, &[], Some(withdraw), &[])
        .expect("ok");
    assert!(app.is_none());
}

#[test]
fn runner_defaults_know_no_tools() {
    assert_eq!(Plain.pinned_tool("DX_ANY"), PinnedVar::Unset);
    assert_eq!(Plain.tool_version(Path::new("/bin/true")), None);
}

#[test]
fn the_default_marker_hint_is_none() {
    struct Bare;
    impl Fs for Bare {
        fn is_file(&self, _: &Path) -> bool {
            false
        }
    }
    assert_eq!(Bare.broken_marker_hint(Path::new("/")), None);
    assert!(!Bare.is_file(Path::new("/")));
}

#[test]
fn real_marker_hint_reports_only_a_broken_marker() {
    let scratch = dx_test_scratch::scratch("dx-marker-hint-").unwrap();
    let root = scratch.path();
    assert_eq!(RealFs.broken_marker_hint(root), None);
    let plain = scratch.path().join("plain");
    std::fs::create_dir_all(&plain).expect("plain");
    std::fs::write(plain.join("MODULE.bazel"), "").expect("marker");
    assert_eq!(RealFs.broken_marker_hint(&plain), None);
    let target = root.join("target-dir");
    std::fs::create_dir_all(&target).expect("target");
    link(&target, &root.join("MODULE.bazel")).expect("link");
    assert_eq!(
        RealFs.broken_marker_hint(root).as_deref(),
        Some("symlink target is not a regular file")
    );
}

#[test]
fn expand_tilde_keeps_a_path_that_is_not_utf8() {
    #[cfg(unix)]
    let text = {
        use std::os::unix::ffi::OsStrExt as _;
        std::ffi::OsStr::from_bytes(b"~/\xff").to_owned()
    };
    #[cfg(windows)]
    let text = {
        use std::os::windows::ffi::OsStringExt as _;
        OsString::from_wide(&[u16::from(b'~'), u16::from(b'/'), 0xD800])
    };
    let path = Path::new(&text);
    assert_eq!(expand_tilde(path), path);
}

/// Links `link` to `target`, a directory link on Windows when the target is a directory.
fn link(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return match target.is_dir() {
        true => std::os::windows::fs::symlink_dir(target, link),
        false => std::os::windows::fs::symlink_file(target, link),
    };
}

#[test]
fn make_writable_clears_read_only_entries_but_not_through_links() {
    let scratch = dx_test_scratch::scratch("dx-writable-tree-").unwrap();
    let tree = scratch.path().join("tree");
    let outside = scratch.path().join("outside.txt");
    std::fs::create_dir_all(&tree).expect("tree");
    let read_only = |path: &Path| {
        std::fs::metadata(path)
            .expect("entry")
            .permissions()
            .readonly()
    };
    let set_read_only = |path: &Path| {
        std::fs::write(path, "x").expect("file");
        let mut permissions = std::fs::metadata(path).expect("file").permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(path, permissions).expect("read-only");
    };
    set_read_only(&tree.join("f"));
    set_read_only(&outside);
    link(&outside, &tree.join("link")).expect("link");
    make_writable(&tree);
    assert!(!read_only(&tree.join("f")));
    assert!(read_only(&outside), "a link target keeps its mode");
    make_writable(&outside);
    assert!(remove_tree(&tree));
    scratch.close().expect("cleanup");
}

#[cfg(windows)]
#[test]
fn disk_space_of_a_missing_directory_is_none() {
    let scratch = dx_test_scratch::scratch("dx-no-such-dir-").unwrap();
    let missing = scratch.path().join("dx-no-such-dir-8104");
    assert_eq!(dir_disk_space(&missing), None);
}

#[test]
fn an_override_with_a_legacy_marker_is_unsupported() {
    let scratch = dx_test_scratch::scratch("dx-override-legacy-").unwrap();
    let root = scratch.path();
    std::fs::write(root.join("WORKSPACE"), "").expect("marker");
    let err = discover_real(root, Some(root)).expect_err("legacy");
    assert!(
        matches!(err, DiscoverError::UnsupportedLegacy { .. }),
        "{err:?}"
    );
}

#[test]
fn workspace_start_and_run_output_base_read_the_environment() {
    let scratch = dx_test_scratch::scratch("dx-workspace-start-").unwrap();
    let cwd = scratch.path();
    assert!(workspace_start(cwd).is_absolute());
    drop(run_output_base());
}

#[test]
fn pinned_env_reads_an_unset_variable() {
    assert_eq!(pinned_env("DX_PROCESS_TEST_NEVER_SET"), PinnedVar::Unset);
}

#[test]
fn make_writable_ignores_a_missing_path() {
    let scratch = dx_test_scratch::scratch("dx-writable-missing-").unwrap();
    make_writable(&scratch.path().join("absent"));
}

#[test]
fn head_settings_respell_the_rules_dx_repo() {
    assert_eq!(head_settings("rules_dx"), BAZEL_SETTINGS);
    assert_eq!(
        head_settings("my_dx"),
        [
            "--@my_dx//config:clippy_output_diagnostics=true",
            "--@my_dx//config:rustc_output_diagnostics=true",
        ]
    );
}

#[test]
fn only_a_layer_with_both_rust_settings_sets_them() {
    let rust = "# The rust setup flags.\r\n\
                build --@my_dx//config:clippy_output_diagnostics=true\r\n\
                build --@my_dx//config:rustc_output_diagnostics=true\r\n";
    assert!(layer_sets_settings(rust, "my_dx"));
    assert!(!layer_sets_settings(rust, "rules_dx"));
    let one = "build --@my_dx//config:clippy_output_diagnostics=true\n";
    assert!(!layer_sets_settings(one, "my_dx"));
    assert!(!layer_sets_settings(
        &rust.replace("build ", "# build "),
        "my_dx"
    ));
    let preset = dx_preset::render_layer_with(dx_preset::Layer::Correctness, "my_dx", Some(true));
    assert!(!layer_sets_settings(&preset, "my_dx"));
    assert!(!layer_sets_settings("", "my_dx"));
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
fn bazel_env_changes_reach_only_bazel_and_yield_to_the_caller() {
    let changes = [
        ("MALLOC_ARENA_MAX", EnvChange::Set(OsString::from("2"))),
        ("BAZEL_SH", EnvChange::Remove),
    ];
    let envs = |command: &Command| -> Vec<(OsString, Option<OsString>)> {
        command
            .get_envs()
            .map(|(key, value)| (key.to_owned(), value.map(OsStr::to_owned)))
            .collect()
    };
    let mut bazel = Command::new(launcher_argv0());
    apply_env_changes(&mut bazel, &changes);
    assert_eq!(
        envs(&bazel),
        [
            (OsString::from("BAZEL_SH"), None),
            (
                OsString::from("MALLOC_ARENA_MAX"),
                Some(OsString::from("2"))
            ),
        ]
    );
    let mut chosen = Command::new(launcher_argv0());
    chosen.env("MALLOC_ARENA_MAX", "8");
    apply_env_changes(&mut chosen, &changes);
    assert_eq!(
        envs(&chosen),
        [
            (OsString::from("BAZEL_SH"), None),
            (
                OsString::from("MALLOC_ARENA_MAX"),
                Some(OsString::from("8"))
            ),
        ]
    );
    let mut git = Command::new("./git");
    apply_env_changes(&mut git, &changes);
    assert_eq!(envs(&git), []);
}

#[test]
fn github_token_prefers_gh_token_and_skips_empty_values() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    };
    assert_eq!(
        github_token_from(env(&[("GITHUB_TOKEN", "b"), ("GH_TOKEN", "a")])),
        Some("a".to_owned())
    );
    assert_eq!(
        github_token_from(env(&[("GH_TOKEN", ""), ("GITHUB_TOKEN", "b")])),
        Some("b".to_owned())
    );
    assert_eq!(github_token_from(env(&[("GH_TOKEN", "")])), None);
}
