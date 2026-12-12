use super::{no_head, ws};
use crate::backend::{
    BackendError, BackendPlan, CheckPlan, UV_BIN_VAR, UV_HOST_ENV, UV_HOST_ENV_REASON,
    UV_PYTHON_VAR, UvClosure, check_configured, host_env_refusal, plan_configured,
    plan_configured_bazel_lock,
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
    }
}

fn closure() -> UvClosure {
    UvClosure {
        uv: Some(abs("uv")),
        python: Some(abs("python3")),
        ..UvClosure::default()
    }
}

fn abs(name: &str) -> String {
    if cfg!(windows) {
        format!("C:\\pinned\\{name}")
    } else {
        format!("/pinned/{name}")
    }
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
    let BackendPlan::Run { argv, .. } = plan_configured(
        ws(),
        &set,
        &Selection::Full,
        false,
        false,
        &no_head(),
        &closure(),
    )
    .expect("configured update") else {
        panic!("expected a run");
    };
    assert_uv_argv(&argv, false, false);
    for offline in [false, true] {
        let CheckPlan::Run {
            argv: check_argv, ..
        } = check_configured(
            ws(),
            &set,
            &Selection::Full,
            offline,
            false,
            &no_head(),
            &closure(),
        )
        .expect("configured check")
        else {
            panic!("expected a run");
        };
        assert_uv_argv(&check_argv, true, offline);
    }
}

#[test]
fn configured_uv_without_a_pinned_closure_is_unavailable() {
    let set = configured_set("apps/frontend");
    let cases = [
        (UvClosure::default(), UV_BIN_VAR),
        (
            UvClosure {
                uv: Some("uv".to_owned()),
                python: Some(abs("python3")),
                ..UvClosure::default()
            },
            UV_BIN_VAR,
        ),
        (
            UvClosure {
                uv: Some(abs("uv")),
                python: None,
                ..UvClosure::default()
            },
            UV_PYTHON_VAR,
        ),
        (
            UvClosure {
                uv: Some(abs("uv")),
                python: Some("python3".to_owned()),
                ..UvClosure::default()
            },
            UV_PYTHON_VAR,
        ),
    ];
    for (closure, var) in cases {
        let error = plan_configured(
            ws(),
            &set,
            &Selection::Full,
            false,
            false,
            &no_head(),
            &closure,
        )
        .expect_err("update needs the pinned closure");
        assert!(
            matches!(error, BackendError::BackendUnavailable { var: got, .. } if got == var),
            "{error:?}"
        );
        let message = error.to_string();
        assert!(message.starts_with("backend_unavailable:"), "{message}");
        assert!(message.contains("cannot run uv for frontend"), "{message}");
        assert!(message.contains("frontend"), "{message}");
        assert!(message.contains(var), "{message}");
        assert!(message.contains("PATH is never searched"), "{message}");
        let error_2 = check_configured(
            ws(),
            &set,
            &Selection::Full,
            false,
            false,
            &no_head(),
            &closure,
        )
        .expect_err("check needs the pinned closure");
        assert!(
            matches!(error_2, BackendError::BackendUnavailable { var: got, .. } if got == var),
            "{error_2:?}"
        );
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
    };
    let request = Selection::Packages(vec!["rules_cc".to_owned()]);
    let planned = plan_configured(ws(), &set, &request, false, false, &no_head(), &closure())
        .expect_err("bazel pins are not resolved");
    let checked = check_configured(ws(), &set, &request, false, false, &no_head(), &closure())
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
    let error = plan_configured(
        ws(),
        &set,
        &Selection::Packages(vec!["anyio".to_owned()]),
        false,
        false,
        &no_head(),
        &closure(),
    )
    .expect_err("configured selective stays unsupported");
    assert!(
        matches!(error, BackendError::Unsupported { .. }),
        "{error:?}"
    );
    assert!(error.to_string().contains("frontend"));
    let error_2 = check_configured(
        ws(),
        &set,
        &Selection::Packages(vec!["anyio".to_owned()]),
        false,
        false,
        &no_head(),
        &closure(),
    )
    .expect_err("configured selective check stays unsupported");
    assert!(
        matches!(error_2, BackendError::Unsupported { .. }),
        "{error_2:?}"
    );
    let error_3 = plan_configured(
        ws(),
        &set,
        &Selection::Full,
        true,
        false,
        &no_head(),
        &closure(),
    )
    .expect_err("offline update needs network");
    assert!(
        matches!(error_3, BackendError::OfflineRequired { .. }),
        "{error_3:?}"
    );
    assert!(error_3.to_string().contains("offline_required"));
}

#[test]
fn frozen_configured_update_is_locked_while_check_passes_through() {
    let set = configured_set("apps/frontend");
    let error = plan_configured(
        ws(),
        &set,
        &Selection::Full,
        false,
        true,
        &no_head(),
        &closure(),
    )
    .expect_err("configured update frozen");
    assert!(
        matches!(error, BackendError::FrozenLocked { .. }),
        "{error:?}"
    );
    assert!(error.to_string().contains("frozen_locked"), "{error}");
    assert!(error.to_string().contains("frontend"), "{error}");
    let checked = check_configured(
        ws(),
        &set,
        &Selection::Full,
        false,
        true,
        &no_head(),
        &closure(),
    )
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
