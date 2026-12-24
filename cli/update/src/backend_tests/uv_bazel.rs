use super::{abs, no_head, ws};
use crate::backend::{
    BackendError, BackendPlan, CheckPlan, Request, UV_BIN_VAR, UV_BIN_WHAT, UV_HOST_ENV,
    UV_HOST_ENV_REASON, UV_PYTHON_VAR, UV_PYTHON_WHAT, UvClosure, check_configured,
    host_env_refusal, plan_configured, plan_configured_bazel_lock,
};
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, Selection};
use dx_process::BazelHead;

fn configured_set(dir: &str) -> ResolvedSet {
    ResolvedSet {
        name: "frontend".to_owned(),
        ecosystem: Ecosystem::Uv,
        dir: dir.to_owned(),
        manifests: vec![format!("{dir}/pyproject.toml")],
        locks: vec![format!("{dir}/uv.lock")],
        repository: None,
        unread: None,
    }
}

fn closure() -> UvClosure {
    UvClosure {
        uv: Some(abs("uv")),
        python: Some(abs("python3")),
        ..UvClosure::default()
    }
}

fn uv_workspace(settings: &str) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir("uv_backend");
    dx_test_scratch::write_file(
        scratch.path(),
        "apps/frontend/pyproject.toml",
        &format!("[project]\nname = \"frontend\"\nversion = \"0.1.0\"\n{settings}"),
    );
    scratch
}

fn assert_uv_argv(argv: &[String], check: bool, offline: bool) {
    assert_eq!(argv.first(), Some(&abs("uv")));
    assert_eq!(argv.get(1).map(String::as_str), Some("lock"));
    assert_eq!(argv.iter().any(|arg| arg == "--check"), check, "{argv:?}");
    assert_eq!(
        argv.iter().any(|arg| arg == "--offline"),
        offline,
        "{argv:?}"
    );
    let paired = |flag: &str, value: String| {
        argv.windows(2).any(|pair| {
            pair.first().is_some_and(|file| file == flag) && pair.get(1) == Some(&value)
        })
    };
    assert!(
        paired("--directory", "apps/frontend".to_owned()),
        "{argv:?}"
    );
    assert!(paired("--python", abs("python3")), "{argv:?}");
}

#[test]
fn configured_uv_plans_run_the_pinned_closure_in_the_set_directory() {
    let set = configured_set("apps/frontend");
    let scratch = uv_workspace("");
    let BackendPlan::Run { argv, .. } = plan_configured(&Request {
        workspace: scratch.path(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &closure(),
    })
    .expect("configured update") else {
        panic!("expected a run");
    };
    assert_uv_argv(&argv, false, false);
    for offline in [false, true] {
        let CheckPlan::Run {
            argv: check_argv, ..
        } = check_configured(&Request {
            workspace: scratch.path(),
            set: &set,
            selection: &Selection::Full,
            offline,
            frozen: false,
            head: &no_head(),
            closure: &closure(),
        })
        .expect("configured check")
        else {
            panic!("expected a run");
        };
        assert_uv_argv(&check_argv, true, offline);
    }
}

#[test]
fn configured_uv_plans_apply_the_per_package_build_settings() {
    let set = configured_set("apps/frontend");
    let scratch = uv_workspace(
        "[tool.uv]\nno-build-package = [\"grpcio\", \"grpcio-tools\"]\nno-binary-package = [\"rpds-py\"]\n",
    );
    let request = Request {
        workspace: scratch.path(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &closure(),
    };
    let BackendPlan::Run { argv: updated, .. } =
        plan_configured(&request).expect("configured update")
    else {
        panic!("expected a run");
    };
    let CheckPlan::Run { argv: checked, .. } =
        check_configured(&request).expect("configured check")
    else {
        panic!("expected a run");
    };
    for argv in [updated, checked] {
        for flag in [
            "--no-build-package=grpcio",
            "--no-build-package=grpcio-tools",
            "--no-binary-package=rpds-py",
        ] {
            assert!(argv.iter().any(|arg| arg == flag), "{flag}: {argv:?}");
        }
    }
}

#[test]
fn configured_uv_without_a_pinned_closure_is_unavailable() {
    let set = configured_set("apps/frontend");
    let cases = [
        (UvClosure::default(), UV_BIN_VAR, UV_BIN_WHAT),
        (
            UvClosure {
                uv: Some("uv".to_owned()),
                python: Some(abs("python3")),
                ..UvClosure::default()
            },
            UV_BIN_VAR,
            UV_BIN_WHAT,
        ),
        (
            UvClosure {
                uv: Some(abs("uv")),
                python: None,
                ..UvClosure::default()
            },
            UV_PYTHON_VAR,
            UV_PYTHON_WHAT,
        ),
        (
            UvClosure {
                uv: Some(abs("uv")),
                python: Some("python3".to_owned()),
                ..UvClosure::default()
            },
            UV_PYTHON_VAR,
            UV_PYTHON_WHAT,
        ),
    ];
    for (closure, var, what) in cases {
        let want = format!(
            "backend_unavailable: cannot run uv for frontend: set {var} to the absolute path of {what}; PATH is never searched"
        );
        let error = plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: false,
            frozen: false,
            head: &no_head(),
            closure: &closure,
        })
        .expect_err("update needs the pinned closure");
        assert!(
            matches!(error, BackendError::BackendUnavailable { var: got, .. } if got == var),
            "{error:?}"
        );
        assert_eq!(error.coded(), want);
        let error_2 = check_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: false,
            frozen: false,
            head: &no_head(),
            closure: &closure,
        })
        .expect_err("check needs the pinned closure");
        assert!(
            matches!(error_2, BackendError::BackendUnavailable { var: got, .. } if got == var),
            "{error_2:?}"
        );
        assert_eq!(error_2.coded(), want);
    }
}

#[test]
fn configured_bazel_lock_plans_a_nested_mod_deps() {
    let set = bazel_set("tools", "tools/MODULE.bazel.lock");
    let head = BazelHead::new(
        vec!["--config=ci".to_owned()],
        Vec::new(),
        vec!["--output_base=/x".to_owned()],
    );
    let plan = plan_configured_bazel_lock(&set, false, false, &head).expect("plan");
    assert_eq!(plan.dir, "tools");
    assert_eq!(
        plan.argv[plan.argv.len() - 3..],
        ["mod", "deps", "--lockfile_mode=update"]
    );
    assert!(plan.argv.iter().any(|arg| arg == "--max_idle_secs=15"));
    assert!(!plan.argv.iter().any(|arg| arg.contains("--output_base")));
    assert!(!plan.argv.iter().any(|arg| arg.contains("--config")));
}

#[test]
fn configured_bazel_lock_at_the_root_uses_the_head() {
    let set = bazel_set(".", "MODULE.bazel.lock");
    let plan = plan_configured_bazel_lock(&set, false, false, &no_head()).expect("plan");
    assert_eq!(plan.dir, ".");
    assert_eq!(
        plan.argv[plan.argv.len() - 3..],
        ["mod", "deps", "--lockfile_mode=update"]
    );
}

#[test]
fn configured_bazel_lock_refuses_frozen_offline_and_foreign_locks() {
    let set = bazel_set("tools", "tools/MODULE.bazel.lock");
    assert!(matches!(
        plan_configured_bazel_lock(&set, false, true, &no_head()),
        Err(BackendError::FrozenLocked { .. })
    ));
    assert!(matches!(
        plan_configured_bazel_lock(&set, true, false, &no_head()),
        Err(BackendError::OfflineRequired { .. })
    ));
    let foreign = bazel_set("tools", "other/MODULE.bazel.lock");
    assert!(matches!(
        plan_configured_bazel_lock(&foreign, false, false, &no_head()),
        Err(BackendError::Unsupported { .. })
    ));
}

fn bazel_set(dir: &str, lock: &str) -> ResolvedSet {
    ResolvedSet {
        name: "bazel-modules".to_owned(),
        ecosystem: Ecosystem::Bazel,
        dir: dir.to_owned(),
        manifests: vec![format!("{dir}/MODULE.bazel")],
        locks: vec![lock.to_owned()],
        repository: None,
        unread: None,
    }
}

#[test]
fn configured_bazel_selective_points_at_update() {
    let set = ResolvedSet {
        name: "bazel-modules".to_owned(),
        ecosystem: Ecosystem::Bazel,
        dir: "tools".to_owned(),
        manifests: vec!["tools/MODULE.bazel".to_owned()],
        locks: vec!["tools/MODULE.bazel.lock".to_owned()],
        repository: None,
        unread: None,
    };
    let request = Selection::Packages(vec!["rules_cc".to_owned()]);
    let planned = plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &request,
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &closure(),
    })
    .expect_err("bazel pins are not resolved");
    let checked = check_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &request,
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &closure(),
    })
    .expect_err("bazel pins are not checked per module");
    for error in [planned, checked] {
        assert!(
            matches!(
                error,
                BackendError::Unsupported { set: ref unsupported, reason }
                    if unsupported == "bazel-modules"
                        && reason.contains("dx update <set>:<module> <version>")
                        && reason.contains("bazel mod deps")
            ),
            "{error:?}"
        );
    }
}

#[test]
fn configured_uv_selective_and_offline_update_fail_closed() {
    let set = configured_set("apps/frontend");
    let error = plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Packages(vec!["anyio".to_owned()]),
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &closure(),
    })
    .expect_err("configured selective stays unsupported");
    assert!(
        matches!(error, BackendError::Unsupported { .. }),
        "{error:?}"
    );
    assert!(error.to_string().contains("frontend"));
    let error_2 = check_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Packages(vec!["anyio".to_owned()]),
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &closure(),
    })
    .expect_err("configured selective check stays unsupported");
    assert!(
        matches!(error_2, BackendError::Unsupported { .. }),
        "{error_2:?}"
    );
    let error_3 = plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Full,
        offline: true,
        frozen: false,
        head: &no_head(),
        closure: &closure(),
    })
    .expect_err("offline update needs network");
    assert!(
        matches!(error_3, BackendError::OfflineRequired { .. }),
        "{error_3:?}"
    );
    assert_eq!(
        error_3.coded(),
        "offline_required: cannot update frontend without network (re-run without --offline once connected)"
    );
}

#[test]
fn frozen_configured_update_is_locked_while_check_passes_through() {
    let set = configured_set("apps/frontend");
    let error = plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: true,
        head: &no_head(),
        closure: &closure(),
    })
    .expect_err("configured update frozen");
    assert!(
        matches!(error, BackendError::FrozenLocked { .. }),
        "{error:?}"
    );
    assert_eq!(
        error.coded(),
        "frozen_locked: cannot change frontend resolution while frozen (re-run without --frozen to allow resolver changes)"
    );
    let scratch = uv_workspace("");
    let checked = check_configured(&Request {
        workspace: scratch.path(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: true,
        head: &no_head(),
        closure: &closure(),
    })
    .expect("configured check frozen");
    assert!(
        matches!(checked, CheckPlan::Run { .. }),
        "uv lock --check verifies without resolving: {checked:?}"
    );
}

#[test]
fn uv_host_env_that_changes_resolution_is_refused() {
    let set = ResolvedSet {
        name: "pypi".to_owned(),
        ecosystem: Ecosystem::Uv,
        dir: ".".to_owned(),
        manifests: vec!["pyproject.toml".to_owned()],
        locks: vec!["uv.lock".to_owned()],
        repository: None,
        unread: None,
    };
    for key in UV_HOST_ENV {
        let refusal = host_env_refusal(&set, false, &|name| name == key);
        assert_eq!(
            refusal,
            Some(BackendError::Unsupported {
                set: "pypi".to_owned(),
                reason: UV_HOST_ENV_REASON,
            }),
            "{key}"
        );
    }
    assert_eq!(host_env_refusal(&set, true, &|_| false), None);
    assert_eq!(
        host_env_refusal(&set, false, &|name| name == "UV_CACHE_DIR"),
        None
    );
}
