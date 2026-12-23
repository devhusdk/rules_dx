use super::npm_cargo::{cargo_fetch, cargo_set};
use super::{no_head, ws};
use crate::backend::{
    BackendError, BackendPlan, CheckPlan, MAVEN_COURSIER_ENV, MAVEN_ONE_PACKAGE, Request,
    UvClosure, check_configured, host_env_refusal, plan_configured, strings,
};
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, Selection};
use dx_process::BazelHead;

fn maven_set(name: &str, repository: &str) -> ResolvedSet {
    ResolvedSet {
        name: name.to_owned(),
        ecosystem: Ecosystem::Maven,
        dir: ".".to_owned(),
        manifests: vec!["MODULE.bazel".to_owned()],
        locks: vec![format!("{repository}_install.json")],
        repository: Some(repository.to_owned()),
        unread: None,
    }
}

fn catalog_set() -> ResolvedSet {
    ResolvedSet {
        name: "jvm".to_owned(),
        ecosystem: Ecosystem::Maven,
        dir: "jvm".to_owned(),
        manifests: vec!["jvm/libs.versions.toml".to_owned()],
        locks: vec!["jvm/maven_install.json".to_owned()],
        repository: Some("maven".to_owned()),
        unread: None,
    }
}

fn catalog_workspace(lock: &str) -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::tempdir("maven_catalog");
    dx_test_scratch::write(dir.path(), "jvm/libs.versions.toml", "[libraries]\n").unwrap();
    dx_test_scratch::write(dir.path(), "jvm/maven_install.json", lock).unwrap();
    dir
}

#[test]
fn dx_written_maven_set_runs_the_lock_step() {
    let dir = catalog_workspace("{\n  \"__DX_INPUTS_SHA256\": \"x\"\n}\n");
    let jvm = dir.path().join("jvm").display().to_string();
    let run = |request: &Selection| {
        plan_configured(&Request {
            workspace: dir.path(),
            set: &catalog_set(),
            selection: request,
            offline: false,
            frozen: false,
            head: &no_head(),
            closure: &UvClosure::default(),
        })
    };
    let Ok(BackendPlan::Run { argv, .. }) = run(&Selection::Full) else {
        panic!("expected a run");
    };
    assert_eq!(
        argv[argv.len() - 5..].join(" "),
        format!("run @rules_dx//java/private/tools/lock -- --dir {jvm}")
    );
    assert!(matches!(
        run(&Selection::Packages(vec!["com.google.guava:guava".to_owned()])),
        Err(BackendError::Unsupported { reason, .. }) if reason.contains("version catalog")
    ));
    let Ok(CheckPlan::Run {
        argv: check_argv, ..
    }) = check_configured(&Request {
        workspace: dir.path(),
        set: &catalog_set(),
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    else {
        panic!("expected a check run");
    };
    assert_eq!(
        check_argv[check_argv.len() - 6..].join(" "),
        format!("run @rules_dx//java/private/tools/lock -- --dir {jvm} --check")
    );
}

#[test]
fn rules_jvm_external_pinned_catalog_set_keeps_the_pin_target() {
    let dir = catalog_workspace("{\"__INPUT_ARTIFACTS_HASH\":1,\"__RESOLVED_ARTIFACTS_HASH\":2}\n");
    let plan = plan_configured(&Request {
        workspace: dir.path(),
        set: &catalog_set(),
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    .expect("maven update");
    assert_eq!(
        plan,
        BackendPlan::Run {
            argv: [no_head().argv("run"), strings(&["@maven//:pin"])].concat(),
            env: vec![("RULES_JVM_EXTERNAL_REPIN".to_owned(), "1".to_owned())],
        }
    );
}

#[test]
fn configured_maven_update_runs_only_its_pin_target() {
    let head = BazelHead::new(
        vec!["--config=dx_build_dev".to_owned()],
        vec!["--@rules_dx//config:x=true".to_owned()],
        vec!["--output_base=/ob".to_owned()],
    );
    let set = maven_set("tools", "tool_maven");
    let plan = plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &head,
        closure: &UvClosure::default(),
    })
    .expect("maven update");
    assert_eq!(
        plan,
        BackendPlan::Run {
            argv: [
                head.with_settings(Vec::new()).argv("run"),
                strings(&["@tool_maven//:pin"])
            ]
            .concat(),
            env: vec![("RULES_JVM_EXTERNAL_REPIN".to_owned(), "1".to_owned())],
        }
    );
    let BackendPlan::Run { argv, env } = plan else {
        panic!("expected a run");
    };
    assert!(argv.contains(&"--output_base=/ob".to_owned()), "{argv:?}");
    assert!(env.iter().all(|entry| {
        let key = &entry.0;
        key != "REPIN"
    }));
}

#[test]
fn configured_maven_check_fetches_without_repin_env() {
    let set = maven_set("tools", "tool_maven");
    for (offline, args) in [
        (false, vec!["--repo=@tool_maven"]),
        (
            true,
            vec!["--repository_disable_download", "--repo=@tool_maven"],
        ),
    ] {
        assert_eq!(
            check_configured(&Request {
                workspace: ws(),
                set: &set,
                selection: &Selection::Full,
                offline,
                frozen: false,
                head: &no_head(),
                closure: &UvClosure::default(),
            })
            .expect("maven check"),
            CheckPlan::Run {
                argv: cargo_fetch(&no_head(), &args),
                env: Vec::new(),
            },
            "offline {offline}"
        );
    }
}

#[test]
fn configured_maven_refuses_offline_frozen_and_packages() {
    let set = maven_set("jvm", "maven");
    for (offline, frozen, want) in [
        (
            true,
            false,
            BackendError::OfflineRequired {
                set: "jvm".to_owned(),
            },
        ),
        (
            false,
            true,
            BackendError::FrozenLocked {
                set: "jvm".to_owned(),
            },
        ),
    ] {
        assert_eq!(
            plan_configured(&Request {
                workspace: ws(),
                set: &set,
                selection: &Selection::Full,
                offline,
                frozen,
                head: &no_head(),
                closure: &UvClosure::default(),
            }),
            Err(want)
        );
    }
    let packages = Selection::Packages(vec!["com.google.guava:guava".to_owned()]);
    let unsupported = Err(BackendError::Unsupported {
        set: "jvm".to_owned(),
        reason: MAVEN_ONE_PACKAGE,
    });
    assert_eq!(
        plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &packages,
            offline: false,
            frozen: false,
            head: &no_head(),
            closure: &UvClosure::default(),
        }),
        unsupported
    );
    assert_eq!(
        check_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &packages,
            offline: false,
            frozen: false,
            head: &no_head(),
            closure: &UvClosure::default(),
        }),
        unsupported.map(|_: BackendPlan| CheckPlan::Pinned)
    );
}

#[test]
fn maven_host_env_refusal_truth_table() {
    let maven = maven_set("jvm", "maven");
    let cargo = cargo_set("crates", "apps/rs", "crates");
    let with = |key: &'static str| move |name: &str| name == key;
    for key in ["REPIN", "RULES_JVM_EXTERNAL_REPIN"] {
        assert!(
            host_env_refusal(&maven, true, &with(key)).is_some(),
            "{key}"
        );
        assert_eq!(host_env_refusal(&maven, false, &with(key)), None, "{key}");
        assert_eq!(host_env_refusal(&cargo, true, &with(key)), None, "{key}");
    }
    for key in MAVEN_COURSIER_ENV {
        for check in [false, true] {
            assert!(
                host_env_refusal(&maven, check, &with(key)).is_some(),
                "{key}"
            );
        }
        assert_eq!(host_env_refusal(&cargo, true, &with(key)), None, "{key}");
    }
    assert_eq!(host_env_refusal(&maven, true, &|_| false), None);
}
