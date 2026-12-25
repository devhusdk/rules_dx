use super::{no_head, ws};
use crate::backend::{
    BackendError, BackendPlan, CheckPlan, Request, UvClosure, check_configured, plan_configured,
};
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, Selection};
use dx_process::rc;
use std::env;
use std::path::Path;

const COMPOSER_LOCKS: [&str; 2] = ["php/composer.lock.json", "php/composer.lock"];

const JULIA_BUILD: &str = "julia_pkg_resolve(name = \"resolve\")\njulia_pkg_resolve_test(name = \"resolve_test\", resolver = \":resolve\")\n";

fn composer_set(locks: &[&str]) -> ResolvedSet {
    ResolvedSet {
        name: "php".to_owned(),
        ecosystem: Ecosystem::Composer,
        dir: "php".to_owned(),
        manifests: vec!["php/composer.json".to_owned()],
        locks: locks.iter().map(|lock| (*lock).to_owned()).collect(),
        repository: None,
        unread: None,
    }
}

fn composer_update(
    set: &ResolvedSet,
    offline: bool,
    frozen: bool,
) -> Result<BackendPlan, BackendError> {
    plan_configured(&Request {
        workspace: ws(),
        set,
        selection: &Selection::Packages(vec!["psr/log".to_owned()]),
        offline,
        frozen,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
}

#[test]
fn composer_update_runs_the_lock_step() {
    let set = composer_set(&COMPOSER_LOCKS);
    let BackendPlan::Run { argv, .. } = plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    .expect("plan") else {
        panic!("expected a run");
    };
    assert_eq!(
        argv[argv.len() - 5..].join(" "),
        format!(
            "run @rules_dx//php/private/tools/lock -- --dir {}",
            ws().join("php").display()
        )
    );
}

#[test]
fn composer_update_upgrades_only_the_requested_packages() {
    let set = composer_set(&COMPOSER_LOCKS);
    let BackendPlan::Run { argv, .. } = composer_update(&set, false, false).expect("plan") else {
        panic!("expected a run");
    };
    assert_eq!(
        argv[argv.len() - 7..].join(" "),
        format!(
            "run @rules_dx//php/private/tools/lock -- --dir {} --upgrade psr/log",
            ws().join("php").display()
        )
    );
}

#[test]
fn composer_update_refuses_frozen_and_offline() {
    let set = composer_set(&COMPOSER_LOCKS);
    assert!(matches!(
        composer_update(&set, true, false),
        Err(BackendError::OfflineRequired { .. })
    ));
    assert!(matches!(
        composer_update(&set, false, true),
        Err(BackendError::FrozenLocked { .. })
    ));
}

#[test]
fn composer_check_validates_the_lock() {
    let set = composer_set(&COMPOSER_LOCKS);
    let plan = check_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    .expect("plan");
    let CheckPlan::Run { argv, env } = plan else {
        panic!("expected a run");
    };
    assert_eq!(
        argv[argv.len() - 5..],
        [
            "@rules_dx//php/private/tools:composer",
            "--",
            "validate",
            "--check-lock",
            "--no-check-publish"
        ]
    );
    assert!(env.iter().any(|entry| entry.0 == "COMPOSER_HOME"));
    let cache = rc::user_cache_dir(&|var| env::var(var).ok()).expect("cache");
    for entry in &env {
        let (name, value) = (&entry.0, &entry.1);
        assert!(Path::new(value).starts_with(&cache), "{name}={value}");
    }
}

#[test]
fn composer_check_refuses_a_package_selection() {
    let set = composer_set(&COMPOSER_LOCKS);
    let error = check_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Packages(vec!["psr/log".to_owned()]),
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    .expect_err("refused");
    assert!(error.to_string().contains("whole lock"));
}

fn cpan_set() -> ResolvedSet {
    let hub = dx_families::hub("cpan").expect("setup.hubs entry cpan");
    let state = hub.state.as_ref().expect("cpan state");
    let lock = hub.lock.as_ref().expect("cpan lock");
    ResolvedSet {
        name: "perl".to_owned(),
        ecosystem: Ecosystem::Cpan,
        dir: "app".to_owned(),
        manifests: vec![format!("app/{}", hub.manifest)],
        locks: vec![format!("app/{state}"), format!("app/{lock}")],
        repository: None,
        unread: None,
    }
}

fn cpan_workspace() -> dx_test_scratch::TempDir {
    dx_test_scratch::tempdir("cpan_backend")
}

fn cpan_update(workspace: &Path, offline: bool, frozen: bool) -> Result<BackendPlan, BackendError> {
    plan_configured(&Request {
        workspace,
        set: &cpan_set(),
        selection: &Selection::Packages(vec!["Try::Tiny".to_owned()]),
        offline,
        frozen,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
}

#[test]
fn cpan_update_runs_carton_then_the_lock_step() {
    let dir = cpan_workspace();
    let BackendPlan::Sequence(runs) = cpan_update(dir.path(), false, false).expect("plan") else {
        panic!("expected a sequence");
    };
    assert_eq!(runs.len(), 2);
    let carton = &runs[0].argv;
    let tail = carton
        .iter()
        .position(|arg| arg.starts_with("--run_under="));
    assert_eq!(
        carton[tail.expect("run_under") + 1..],
        [
            "@rules_dx//perl/private/tools:carton",
            "--",
            "update",
            "Try::Tiny"
        ]
    );
    assert!(runs[0].env.iter().any(|entry| {
        let name = &entry.0;
        name == "PERL_CARTON_PATH"
    }));
    let step = &runs[1].argv;
    assert_eq!(
        step[step.len() - 4..step.len() - 1],
        ["@rules_dx//perl/private/tools/lock", "--", "--dir"]
    );
    assert!(step[step.len() - 1].ends_with("app"));
}

#[test]
fn cpan_update_refuses_frozen_and_offline() {
    let dir = cpan_workspace();
    assert!(matches!(
        cpan_update(dir.path(), true, false),
        Err(BackendError::OfflineRequired { .. })
    ));
    assert!(matches!(
        cpan_update(dir.path(), false, true),
        Err(BackendError::FrozenLocked { .. })
    ));
}

#[test]
fn cpan_check_installs_the_snapshot_in_deployment_mode() {
    let plan = check_configured(&Request {
        workspace: ws(),
        set: &cpan_set(),
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    .expect("plan");
    let CheckPlan::Run { argv, .. } = plan else {
        panic!("expected a run");
    };
    assert_eq!(argv[argv.len() - 2..], ["install", "--deployment"]);
    assert!(matches!(
        check_configured(&Request {
            workspace: ws(),
            set: &cpan_set(),
            selection: &Selection::Full,
            offline: true,
            frozen: false,
            head: &no_head(),
            closure: &UvClosure::default(),
        }),
        Err(BackendError::OfflineRequired { .. })
    ));
}

fn julia_set() -> ResolvedSet {
    ResolvedSet {
        name: "julia".to_owned(),
        ecosystem: Ecosystem::Julia,
        dir: "app".to_owned(),
        manifests: vec!["app/Project.toml".to_owned()],
        locks: vec![
            "app/Manifest.toml".to_owned(),
            "app/Manifest.bazel.json".to_owned(),
        ],
        repository: None,
        unread: None,
    }
}

fn julia_workspace(build: &str) -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::tempdir("julia_backend");
    dx_test_scratch::write(dir.path(), "app/BUILD.bazel", build).unwrap();
    dir
}

fn julia_update(
    workspace: &Path,
    request: &Selection,
    offline: bool,
    frozen: bool,
) -> Result<BackendPlan, BackendError> {
    plan_configured(&Request {
        workspace,
        set: &julia_set(),
        selection: request,
        offline,
        frozen,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
}

#[test]
fn julia_update_runs_pkg_update_then_the_resolver() {
    let dir = julia_workspace(JULIA_BUILD);
    let request = Selection::Packages(vec!["JSON".to_owned()]);
    let BackendPlan::Sequence(runs) =
        julia_update(dir.path(), &request, false, false).expect("plan")
    else {
        panic!("expected a sequence");
    };
    assert_eq!(runs.len(), 2);
    let app = dir.path().join("app").to_string_lossy().into_owned();
    assert_eq!(
        runs[0].argv[runs[0].argv.len() - 4..],
        [
            "@rules_dx//julia/private/tools:pkg_update",
            "--",
            app.as_str(),
            "JSON"
        ]
    );
    assert!(runs[0].env.iter().any(|entry| {
        let name = &entry.0;
        name == "JULIA_DEPOT_PATH"
    }));
    assert_eq!(
        runs[1].argv.last().map(String::as_str),
        Some("//app:resolve")
    );
}

#[test]
fn julia_full_update_names_no_package() {
    let dir = julia_workspace(JULIA_BUILD);
    let BackendPlan::Sequence(runs) =
        julia_update(dir.path(), &Selection::Full, false, false).expect("plan")
    else {
        panic!("expected a sequence");
    };
    assert_eq!(
        runs[0].argv.last().map(String::as_str),
        dir.path().join("app").to_str()
    );
}

#[test]
fn julia_update_refuses_without_a_resolver_frozen_and_offline() {
    let bare = julia_workspace("");
    let error = julia_update(bare.path(), &Selection::Full, false, false).expect_err("refused");
    assert!(error.to_string().contains("add a julia_pkg_resolve"));
    let broken = julia_workspace("julia_pkg_resolve(name = ");
    let unparsed =
        julia_update(broken.path(), &Selection::Full, false, false).expect_err("malformed");
    assert!(
        unparsed.to_string().contains("app/BUILD.bazel"),
        "{unparsed}"
    );
    let dir = julia_workspace(JULIA_BUILD);
    assert!(matches!(
        julia_update(dir.path(), &Selection::Full, true, false),
        Err(BackendError::OfflineRequired { .. })
    ));
    assert!(matches!(
        julia_update(dir.path(), &Selection::Full, false, true),
        Err(BackendError::FrozenLocked { .. })
    ));
}

#[test]
fn julia_check_runs_the_resolve_test() {
    let check = |workspace: &Path, request: &Selection, offline: bool| {
        check_configured(&Request {
            workspace,
            set: &julia_set(),
            selection: request,
            offline,
            frozen: false,
            head: &no_head(),
            closure: &UvClosure::default(),
        })
    };
    let dir = julia_workspace(JULIA_BUILD);
    let CheckPlan::Run { argv, .. } = check(dir.path(), &Selection::Full, false).expect("plan")
    else {
        panic!("expected a run");
    };
    assert_eq!(argv.last().map(String::as_str), Some("//app:resolve_test"));
    let bare = julia_workspace("");
    let error = check(bare.path(), &Selection::Full, false).expect_err("refused");
    assert!(error.to_string().contains("add a julia_pkg_resolve_test"));
    assert!(matches!(
        check(dir.path(), &Selection::Full, true),
        Err(BackendError::OfflineRequired { .. })
    ));
}
