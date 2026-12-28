use std::process;
use std::thread;

use dx_atomic_fs::commit::COMMIT_LOCK_FILE_NAME;
use dx_error::{DxError, ErrorKind};

use super::*;

#[test]
fn malformed_records_and_foreign_parent_files_fail_closed() {
    let scratch = dx_test_scratch::tempdir("setup-record-failures-");
    let setup = pair('a', 'b');
    let setups = scratch.path().join("setups");
    let record = setups.join(setup_hex(&setup));
    fs::create_dir_all(&record).expect("record");
    fs::write(record.join(ENVIRONMENT_LINK_NAME), "foreign").expect("not a link");
    assert!(matches!(
        ensure_setup_record(&setups, &setup),
        Err(CommitError::RecordMismatch { reason: _reason })
    ));
    let file = scratch.path().join("foreign");
    fs::write(&file, "foreign").expect("file");
    assert!(matches!(
        ensure_setup_record(&file, &setup),
        Err(CommitError::Install { reason: _reason })
    ));
    assert!(matches!(
        install_and_swap(&file, None, &setup),
        Err(CommitError::Install { reason: _reason })
    ));
    assert_eq!(
        map_commit_error(StageError::Foreign {
            path: file.clone(),
            reason: "foreign reason".into(),
        }),
        CommitError::Install {
            reason: "foreign reason".into()
        }
    );
    assert_eq!(
        map_commit_error(StageError::Install {
            reason: "install reason".into(),
        }),
        CommitError::Install {
            reason: "install reason".into()
        }
    );
    assert!(matches!(
        map_lock_error(LockError::Busy {
            path: file.clone(),
            holder: None
        }),
        CommitError::Busy {
            holder: _holder,
            path: _path
        }
    ));
    let sides = || PreparedSides {
        empty_environment: setup.environment.clone(),
        empty_generated: setup.generated.clone(),
        prepared_environment: Some(setup.environment.clone()),
        prepared_generated: Some(setup.generated.clone()),
    };
    assert!(matches!(
        commit_prepared(&file, sides()),
        Err(CommitError::WorkspaceRoot { path: _path })
    ));
    fs::write(scratch.path().join(".cache"), "foreign").expect("cache collision");
    assert!(matches!(
        commit_pair(scratch.path(), &setup),
        Err(CommitError::Install { reason: _reason })
    ));
    assert!(matches!(
        commit_prepared(scratch.path(), sides()),
        Err(CommitError::Install { reason: _reason })
    ));
    assert!(matches!(
        read_current_pair(scratch.path()),
        Err(CommitError::CurrentInvalid { reason: _reason })
    ));
    assert_eq!(
        fs::read_to_string(file).expect("foreign preserved"),
        "foreign"
    );
}

#[test]
fn exact_labels_pass_through() {
    for label in ["//app:server", "@rules_dx//core/codegen:result_proto_rs"] {
        let scope = resolve_scope(&[label.to_owned()]).expect("exact label");
        assert_eq!(scope, SetupScope::Exact(label.to_owned()));
    }
}

#[test]
fn scope_rejects_non_exact_inputs() {
    assert_eq!(
        resolve_scope(&["//a:x".to_owned(), "//b:y".to_owned()]),
        Err(ScopeError::MultipleTargets { count: 2 })
    );
    for pattern in ["//...", "//app/...", "//app:*", "@repo//pkg:all?"] {
        assert_eq!(
            resolve_scope(&[pattern.to_owned()]),
            Err(ScopeError::TargetPattern {
                value: pattern.to_owned(),
            }),
            "pattern {pattern:?} must fail"
        );
    }
    for other in ["app/server", "gen", "rust", "--profile=fast", ":relative"] {
        assert_eq!(
            resolve_scope(&[other.to_owned()]),
            Err(ScopeError::NotTargetLabel {
                value: other.to_owned(),
            }),
            "non-label {other:?} must fail"
        );
    }
}

#[test]
fn scope_errors_display() {
    assert!(
        ScopeError::MultipleTargets { count: 2 }
            .to_string()
            .contains("at most one target")
    );
}

fn generation(tag: char) -> GenerationId {
    GenerationId::new(&tag.to_string().repeat(64)).expect("fixture digest")
}

fn pair_inputs(
    prepared_environment: Option<GenerationId>,
    prepared_generated: Option<GenerationId>,
    current: Option<SetupPair>,
) -> PairInputs {
    PairInputs {
        current,
        empty_environment: generation('e'),
        empty_generated: generation('0'),
        prepared_environment,
        prepared_generated,
    }
}

#[test]
fn generation_ids_validate_digest_shape() {
    assert_eq!(generation('a').as_str(), &"a".repeat(64));
    assert_eq!(
        GenerationId::new(&"0".repeat(64))
            .expect("valid digest")
            .as_str(),
        "0".repeat(64)
    );
    for bad in [
        String::new(),
        "a".repeat(63),
        "a".repeat(65),
        "A".repeat(64),
        "g".repeat(64),
        format!("{}!", "a".repeat(63)),
    ] {
        assert_eq!(
            GenerationId::new(&bad),
            Err(GenerationIdError(bad.clone())),
            "digest {bad:?} must fail"
        );
    }
    assert!(
        GenerationIdError("x".to_owned())
            .to_string()
            .contains("generation id")
    );
}

#[test]
fn generation_ids_from_digests_need_no_validation() {
    for byte in 0u8..=255 {
        let digest = [byte; 32];
        let id = GenerationId::from_digest(digest);
        assert_eq!(id.as_str(), dx_digest::to_hex(&digest));
        assert_eq!(id.as_str().len(), 64);
        assert_eq!(GenerationId::new(id.as_str()), Ok(id.clone()));
    }
}

#[test]
fn setup_with_both_sides_ignores_current() {
    let pair = resolve_pair(pair_inputs(
        Some(generation('1')),
        Some(generation('2')),
        Some(SetupPair {
            environment: generation('3'),
            generated: generation('4'),
        }),
    ))
    .expect("pair");
    assert_eq!(pair.environment, generation('1'));
    assert_eq!(pair.generated, generation('2'));
}

#[test]
fn independent_sides_carry_the_current_opposite_forward() {
    let current = || SetupPair {
        environment: generation('3'),
        generated: generation('4'),
    };
    let env_pair =
        resolve_pair(pair_inputs(Some(generation('1')), None, Some(current()))).expect("env pair");
    assert_eq!(env_pair.environment, generation('1'));
    assert_eq!(env_pair.generated, generation('4'));
    let codegen_pair = resolve_pair(pair_inputs(None, Some(generation('2')), Some(current())))
        .expect("codegen pair");
    assert_eq!(codegen_pair.environment, generation('3'));
    assert_eq!(codegen_pair.generated, generation('2'));
}

#[test]
fn first_selection_pairs_with_managed_empty_generations() {
    let env_pair = resolve_pair(pair_inputs(Some(generation('1')), None, None)).expect("env pair");
    assert_eq!(env_pair.environment, generation('1'));
    assert_eq!(env_pair.generated, generation('0'));
    let codegen_pair =
        resolve_pair(pair_inputs(None, Some(generation('2')), None)).expect("codegen pair");
    assert_eq!(codegen_pair.environment, generation('e'));
    assert_eq!(codegen_pair.generated, generation('2'));
    let setup_pair = resolve_pair(pair_inputs(
        Some(generation('1')),
        Some(generation('2')),
        None,
    ))
    .expect("setup pair");
    assert_eq!(setup_pair.environment, generation('1'));
    assert_eq!(setup_pair.generated, generation('2'));
}

#[test]
fn scope_without_either_capability_fails() {
    assert_eq!(
        resolve_pair(pair_inputs(None, None, None)),
        Err(ResolveError::NoCapability)
    );
    assert_eq!(
        resolve_pair(pair_inputs(
            None,
            None,
            Some(SetupPair {
                environment: generation('3'),
                generated: generation('4'),
            }),
        )),
        Err(ResolveError::NoCapability)
    );
    assert!(
        ResolveError::NoCapability
            .to_string()
            .contains("no capability")
    );
}

fn pair(env: char, gen_id: char) -> SetupPair {
    SetupPair {
        environment: generation(env),
        generated: generation(gen_id),
    }
}

fn workspace_of(root: &Path) -> PathBuf {
    root.join("ws")
}

fn commit_ok(workspace: &Path, pair: &SetupPair) -> CommitOutcome {
    commit_pair(workspace, pair).expect("commit succeeds")
}

#[test]
fn setup_hex_is_deterministic_lowercase_64() {
    let first = setup_hex(&pair('1', '2'));
    let second = setup_hex(&pair('1', '2'));
    assert_eq!(first, second);
    assert_eq!(first.len(), 64);
    assert!(first.chars().all(|digit| digit.is_ascii_hexdigit()));
    assert_eq!(first, first.to_lowercase());
    assert_ne!(first, setup_hex(&pair('1', '3')));
    assert_ne!(first, setup_hex(&pair('3', '2')));
    assert!(setup_fingerprint(&pair('1', '2')).starts_with("dx-setup/v0\n"));
    insta::assert_snapshot!(setup_fingerprint(&pair('1', '2')), @"dx-setup/v0
1111111111111111111111111111111111111111111111111111111111111111
2222222222222222222222222222222222222222222222222222222222222222
");
}

#[test]
fn fresh_install_noop_and_replacement() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-lifecycle-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let workspace = workspace_of(&root);
    assert_eq!(read_current_pair(&workspace).expect("read"), None);
    assert_eq!(
        commit_ok(&workspace, &pair('1', '2')),
        CommitOutcome::InstalledFresh
    );
    let selected = read_current_pair(&workspace)
        .expect("read")
        .expect("selected");
    assert_eq!(selected, pair('1', '2'));
    assert_eq!(
        commit_ok(&workspace, &pair('1', '2')),
        CommitOutcome::AlreadyCurrent
    );
    assert_eq!(
        commit_ok(&workspace, &pair('3', '4')),
        CommitOutcome::InstalledReplacement
    );
    assert_eq!(
        read_current_pair(&workspace).expect("read"),
        Some(pair('3', '4'))
    );
    let setups = state::local_dir(&workspace).join("setups");
    let record = setups.join(setup_hex(&pair('3', '4')));
    assert!(record.join("environment").is_symlink());
    assert!(record.join("generated").is_symlink());
    assert_eq!(
        fs::read_link(setups.join("current")).expect("pointer"),
        if cfg!(windows) {
            record
        } else {
            PathBuf::from(setup_hex(&pair('3', '4')))
        }
    );
    assert!(!setups.join("current.next").exists());
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn workspace_path_with_spaces_commits() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-with space-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let workspace = workspace_of(&root);
    assert_eq!(
        commit_ok(&workspace, &pair('a', 'b')),
        CommitOutcome::InstalledFresh
    );
    assert_eq!(
        read_current_pair(&workspace).expect("read"),
        Some(pair('a', 'b'))
    );
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn prepared_commits_carry_forward_under_one_lock() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-carry-commit-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let workspace = workspace_of(&root);
    let sides = |env: Option<char>, gen_id: Option<char>| PreparedSides {
        empty_environment: generation('e'),
        empty_generated: generation('0'),
        prepared_environment: env.map(generation),
        prepared_generated: gen_id.map(generation),
    };
    let (first, outcome) = commit_prepared(&workspace, sides(Some('1'), None)).expect("env");
    assert_eq!(outcome, CommitOutcome::InstalledFresh);
    assert_eq!(first, pair('1', '0'));
    let (second, second_outcome) =
        commit_prepared(&workspace, sides(None, Some('2'))).expect("gen");
    assert_eq!(second_outcome, CommitOutcome::InstalledReplacement);
    assert_eq!(second, pair('1', '2'));
    assert_eq!(
        read_current_pair(&workspace).expect("read"),
        Some(pair('1', '2'))
    );
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn prepared_without_capability_fails_before_mutation() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-no-capability-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let workspace = workspace_of(&root);
    let error = commit_prepared(
        &workspace,
        PreparedSides {
            empty_environment: generation('e'),
            empty_generated: generation('0'),
            prepared_environment: None,
            prepared_generated: None,
        },
    )
    .unwrap_err();
    assert_eq!(error, CommitError::NoCapability);
    assert_eq!(read_current_pair(&workspace).expect("read"), None);
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn a_record_left_unfinished_is_completed() {
    for (name, made, empty_directory) in [
        ("no link", false, false),
        ("one link", true, false),
        ("a directory where a link was to be", false, true),
    ] {
        let scratch = dx_test_scratch::tempdir("setup-record-unfinished-");
        let setup = pair('a', 'b');
        let setups = scratch.path().join("setups");
        let record = setups.join(setup_hex(&setup));
        fs::create_dir_all(&record).expect("record");
        if made {
            create_pointer(
                Path::new(&expected_environment_target(&setup)),
                &record.join(ENVIRONMENT_LINK_NAME),
                PointerKind::Directory,
            )
            .expect("environment link");
        }
        if empty_directory {
            fs::create_dir_all(record.join(ENVIRONMENT_LINK_NAME)).expect("directory");
        }
        assert_eq!(
            ensure_setup_record(&setups, &setup).expect(name),
            record,
            "{name}"
        );
        for link in [ENVIRONMENT_LINK_NAME, GENERATED_LINK_NAME] {
            assert!(fs::read_link(record.join(link)).is_ok(), "{name}: {link}");
        }
    }
}

#[test]
fn record_mismatch_preserves_current() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-mismatch-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let workspace = workspace_of(&root);
    assert_eq!(
        commit_ok(&workspace, &pair('1', '2')),
        CommitOutcome::InstalledFresh
    );
    let spoofed = pair('3', '4');
    let setups = state::local_dir(&workspace).join("setups");
    let record = setups.join(setup_hex(&spoofed));
    fs::create_dir_all(&record).expect("spoof record");
    create_pointer(
        Path::new("../../environments/wrong"),
        &record.join("environment"),
        PointerKind::Directory,
    )
    .expect("wrong link");
    create_pointer(
        Path::new(&expected_generated_target(&spoofed)),
        &record.join("generated"),
        PointerKind::Directory,
    )
    .expect("right link");
    let error = commit_pair(&workspace, &spoofed).unwrap_err();
    assert!(matches!(
        error,
        CommitError::RecordMismatch { reason: _reason }
    ));
    assert_eq!(
        read_current_pair(&workspace).expect("read"),
        Some(pair('1', '2'))
    );
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn unmanaged_current_states_fail_closed() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-unmanaged-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let workspace = workspace_of(&root);
    assert_eq!(
        commit_ok(&workspace, &pair('1', '2')),
        CommitOutcome::InstalledFresh
    );
    let setups = state::local_dir(&workspace).join("setups");
    let current = setups.join("current");
    let pointed = fs::read_link(&current).expect("pointer");

    dx_test_scratch::remove_directory_link(&current).expect("remove pointer");
    fs::write(&current, "not a symlink").expect("file pointer");
    assert!(matches!(
        read_current_pair(&workspace),
        Err(CommitError::CurrentInvalid { reason: _reason })
    ));
    assert!(matches!(
        commit_pair(&workspace, &pair('3', '4')),
        Err(CommitError::CurrentInvalid { reason: _reason })
    ));
    fs::remove_file(&current).expect("remove file pointer");

    fs::create_dir_all(&current).expect("dir pointer");
    assert!(matches!(
        read_current_pair(&workspace),
        Err(CommitError::CurrentInvalid { reason: _reason })
    ));
    fs::remove_dir(&current).expect("remove dir pointer");

    create_pointer(Path::new("missing-setup"), &current, PointerKind::Directory)
        .expect("dangling pointer");
    assert!(matches!(
        read_current_pair(&workspace),
        Err(CommitError::CurrentInvalid { reason: _reason })
    ));
    dx_test_scratch::remove_directory_link(&current).expect("remove dangling");
    create_pointer(Path::new(&pointed), &current, PointerKind::Directory).expect("restore pointer");
    assert_eq!(
        read_current_pair(&workspace).expect("read"),
        Some(pair('1', '2'))
    );
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn digest_spoofed_pointer_fails_closed() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-spoof-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let workspace = workspace_of(&root);
    assert_eq!(
        commit_ok(&workspace, &pair('1', '2')),
        CommitOutcome::InstalledFresh
    );
    let setups = state::local_dir(&workspace).join("setups");
    let current = setups.join("current");
    let other = setup_hex(&pair('3', '4'));
    fs::create_dir_all(setups.join(&other)).expect("other record");
    create_pointer(
        Path::new(&expected_environment_target(&pair('1', '2'))),
        &setups.join(&other).join("environment"),
        PointerKind::Directory,
    )
    .expect("env link");
    create_pointer(
        Path::new(&expected_generated_target(&pair('1', '2'))),
        &setups.join(&other).join("generated"),
        PointerKind::Directory,
    )
    .expect("gen link");
    dx_test_scratch::remove_directory_link(&current).expect("remove pointer");
    create_pointer(Path::new(&other), &current, PointerKind::Directory).expect("spoofed pointer");
    assert!(matches!(
        read_current_pair(&workspace),
        Err(CommitError::CurrentInvalid { reason: _reason })
    ));
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn stale_staged_pointer_is_reclaimed() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-stale-next-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let workspace = workspace_of(&root);
    let setups = state::local_dir(&workspace).join("setups");
    fs::create_dir_all(&setups).expect("setups");
    create_pointer(
        Path::new("stale-target"),
        &setups.join("current.next"),
        PointerKind::Directory,
    )
    .expect("stale");
    assert_eq!(
        commit_ok(&workspace, &pair('1', '2')),
        CommitOutcome::InstalledFresh
    );
    assert!(!setups.join("current.next").exists());
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn workspace_missing_fails() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-ws-missing-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let missing = root.join("no-such-dir");
    assert!(matches!(
        read_current_pair(&missing),
        Err(CommitError::WorkspaceRoot { path: _path })
    ));
    assert!(matches!(
        commit_pair(&missing, &pair('1', '2')),
        Err(CommitError::WorkspaceRoot { .. })
    ));
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn busy_lock_fails_after_deadline() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-busy-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let workspace = workspace_of(&root);
    let dx_dir = state::local_dir(&workspace);
    fs::create_dir_all(&dx_dir).expect("dx dir");
    let held = acquire_commit_lock(&ManagedRoot::new(dx_dir), Duration::from_secs(10))
        .expect("hold commit lock");
    let error = commit_pair_with_timeout(&workspace, &pair('1', '2'), Duration::from_millis(1))
        .unwrap_err();
    assert!(matches!(error, CommitError::Busy { .. }));
    let pid = format!("pid {}", process::id());
    let text = error.to_string();
    assert!(text.contains(&pid), "{text}");
    assert!(text.contains("retry"), "{text}");
    drop(held);
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn lock_open_failure_aborts() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-lock-open-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let workspace = workspace_of(&root);
    let dx_dir = state::local_dir(&workspace);
    fs::create_dir_all(&dx_dir).expect("dx dir");
    fs::create_dir_all(dx_dir.join(COMMIT_LOCK_FILE_NAME)).expect("lock is a directory");
    assert!(matches!(
        commit_pair_with_timeout(&workspace, &pair('1', '2'), Duration::from_secs(1)),
        Err(CommitError::LockFailed { .. })
    ));
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn concurrent_commits_serialize_with_idempotent_reuse() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-concurrent-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let workspace = workspace_of(&root);
    let wanted: Vec<SetupPair> = (0..4)
        .map(|i| {
            pair(
                char::from(b'1'.saturating_add(i)),
                char::from(b'a'.saturating_add(i)),
            )
        })
        .collect();
    let outcomes = thread::scope(|scope| {
        let mut handles = Vec::new();
        for candidate in wanted.iter().cycle().take(8) {
            let workspace_ref = &workspace;
            handles.push(scope.spawn(move || commit_pair(workspace_ref, candidate)));
        }
        handles
            .into_iter()
            .map(|handle| handle.join().expect("worker panics fail the test"))
            .collect::<Vec<_>>()
    });
    for outcome in &outcomes {
        assert!(outcome.is_ok(), "racing commit must succeed: {outcome:?}");
    }
    let setups = state::local_dir(&workspace).join("setups");
    for candidate in &wanted {
        let record = setups.join(setup_hex(candidate));
        assert!(record.join("environment").is_symlink());
        assert!(record.join("generated").is_symlink());
    }
    let selected = read_current_pair(&workspace)
        .expect("read")
        .expect("selected");
    assert!(wanted.contains(&selected));
    assert!(!setups.join("current.next").exists());
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn staged_directory_preserves_current() {
    let scratch = {
        let __scratch = dx_test_scratch::tempdir("dx-setup-test-staged-dir-");
        fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
        __scratch
    };
    let root = scratch.path().to_path_buf();
    let workspace = workspace_of(&root);
    assert_eq!(
        commit_ok(&workspace, &pair('1', '2')),
        CommitOutcome::InstalledFresh
    );
    let setups = state::local_dir(&workspace).join("setups");
    fs::create_dir_all(setups.join("current.next")).expect("foreign staged dir");
    let refusal = commit_pair(&workspace, &pair('3', '4'))
        .unwrap_err()
        .to_string();
    assert!(
        refusal.contains(&setups.join("current.next").display().to_string())
            && refusal.contains("refusing to adopt foreign state"),
        "{refusal}"
    );
    assert_eq!(
        read_current_pair(&workspace).expect("read"),
        Some(pair('1', '2'))
    );
    fs::remove_dir(setups.join("current.next")).expect("remove foreign staged dir");
    assert_eq!(
        commit_ok(&workspace, &pair('3', '4')),
        CommitOutcome::InstalledReplacement
    );
    dx_atomic_fs::discard_dir(&root);
}

#[test]
fn resolve_error_maps_to_a_failure() {
    let error = DxError::from(ResolveError::NoCapability);
    assert_eq!(error.kind(), ErrorKind::Failure);
}

#[test]
fn links_outside_the_layout_fail_closed_on_either_side() {
    let selected = pair('1', '2');
    for (side, link, digest) in [
        ("environment", ENVIRONMENT_LINK_NAME, &selected.environment),
        ("generated", GENERATED_LINK_NAME, &selected.generated),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-setup-test-outside-");
        let workspace = workspace_of(scratch.path());
        fs::create_dir_all(&workspace).expect("workspace");
        assert_eq!(
            commit_ok(&workspace, &selected),
            CommitOutcome::InstalledFresh,
            "{side}"
        );
        let setups = state::local_dir(&workspace).join(SETUPS_DIR_NAME);
        let link = setups.join(setup_hex(&selected)).join(link);
        dx_test_scratch::remove_directory_link(&link).expect("remove link");
        let outside = PathBuf::from(format!("../../elsewhere/{}/", digest.as_str()));
        create_pointer(&outside, &link, PointerKind::Directory).expect("outside link");
        assert!(
            matches!(
                read_current_pair(&workspace),
                Err(CommitError::CurrentInvalid { reason: _reason })
            ),
            "{side}"
        );
        assert!(
            matches!(
                ensure_setup_record(&setups, &selected),
                Err(CommitError::RecordMismatch { reason: _reason })
            ),
            "{side}"
        );
        assert!(
            link.is_symlink() && !link.exists(),
            "{side}: the foreign link is left as it was"
        );
    }
}

#[test]
fn layout_targets_match_either_separator_only_on_windows() {
    let want = "../../environments/abc/";
    let base = Path::new("/ws/.cache/dx/setups/current");
    let cases = [
        (Os::Linux, want, true),
        (Os::Macos, want, true),
        (Os::Windows, want, true),
        (Os::Linux, r"..\..\environments\abc\", false),
        (Os::Macos, r"..\..\environments\abc\", false),
        (Os::Windows, r"..\..\environments\abc\", true),
        (Os::Linux, "../../elsewhere/abc/", false),
        (Os::Macos, "../../elsewhere/abc/", false),
        (Os::Windows, "../../elsewhere/abc/", false),
    ];
    for (os, target, expected) in cases {
        assert_eq!(
            is_layout_target(Path::new(target), base, want, os),
            expected,
            "{os:?} {target}"
        );
    }
}

#[test]
fn layout_targets_match_without_a_trailing_separator() {
    let want = "../../environments/abc/";
    let base = Path::new("/ws/.cache/dx/setups/current");
    let cases = [
        (Os::Linux, "../../environments/abc", true),
        (Os::Macos, "../../environments/abc", true),
        (Os::Windows, r"..\..\environments\abc", true),
        (Os::Linux, "../../environments/ab", false),
        (Os::Windows, r"..\..\environments\abcd", false),
    ];
    for (os, target, expected) in cases {
        assert_eq!(
            is_layout_target(Path::new(target), base, want, os),
            expected,
            "{os:?} {target}"
        );
    }
}

#[test]
fn absolute_layout_targets_match_the_resolved_layout() {
    let want = "../../environments/abc/";
    let root = std::path::absolute("/").expect("root");
    let base = root.join("ws/.cache/dx/setups/current");
    for (target, expected) in [
        ("ws/.cache/dx/environments/abc", true),
        ("ws/.cache/dx/environments/other", false),
        ("elsewhere/environments/abc", false),
    ] {
        assert_eq!(
            is_layout_target(&root.join(target), &base, want, Os::host()),
            expected,
            "{target}"
        );
    }
}

#[test]
fn current_pointer_outside_setups_fails_closed() {
    let scratch = dx_test_scratch::tempdir("dx-setup-test-pointer-outside-");
    let workspace = workspace_of(scratch.path());
    fs::create_dir_all(&workspace).expect("workspace");
    let selected = pair('1', '2');
    assert_eq!(
        commit_ok(&workspace, &selected),
        CommitOutcome::InstalledFresh
    );
    let foreign = scratch.path().join("foreign").join(setup_hex(&selected));
    fs::create_dir_all(&foreign).expect("foreign record");
    for (link, target) in [
        (
            ENVIRONMENT_LINK_NAME,
            expected_environment_target(&selected),
        ),
        (GENERATED_LINK_NAME, expected_generated_target(&selected)),
    ] {
        create_pointer(
            Path::new(&target),
            &foreign.join(link),
            PointerKind::Directory,
        )
        .expect("foreign link");
    }
    let current = state::local_dir(&workspace)
        .join(SETUPS_DIR_NAME)
        .join(CURRENT_LINK_NAME);
    dx_test_scratch::remove_directory_link(&current).expect("remove pointer");
    create_pointer(&foreign, &current, PointerKind::Directory).expect("foreign pointer");
    assert!(matches!(
        read_current_pair(&workspace),
        Err(CommitError::CurrentInvalid { reason: _reason })
    ));
}

#[test]
fn missing_current_link_names_the_link() {
    let scratch = dx_test_scratch::tempdir("dx-setup-test-missing-link-");
    let workspace = workspace_of(scratch.path());
    fs::create_dir_all(&workspace).expect("workspace");
    let selected = pair('1', '2');
    assert_eq!(
        commit_ok(&workspace, &selected),
        CommitOutcome::InstalledFresh
    );
    let record = state::local_dir(&workspace)
        .join(SETUPS_DIR_NAME)
        .join(setup_hex(&selected));
    dx_test_scratch::remove_directory_link(&record.join(GENERATED_LINK_NAME)).expect("remove link");
    let Err(CommitError::CurrentInvalid { reason }) = read_current_pair(&workspace) else {
        panic!("a missing generated link is invalid");
    };
    let link = state::local_dir(&workspace)
        .join(SETUPS_DIR_NAME)
        .join(CURRENT_LINK_NAME)
        .join(GENERATED_LINK_NAME);
    assert!(reason.contains(&link.display().to_string()), "{reason}");
}
