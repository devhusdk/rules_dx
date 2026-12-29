use super::{no_head, ws};
use crate::backend::cpan::{CONFIRM_INSTALLED, RECORD_INSTALLED, REUSE_OR_EMPTY_INSTALL_DIR};
use crate::backend::{
    BackendError, BackendPlan, CheckPlan, Request, UvClosure, check_configured, plan_configured,
    plan_configured_edit,
};
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, Selection};
use dx_process::rc;
use std::env;
use std::fs;
use std::path::Path;

const COMPOSER_LOCKS: [&str; 2] = ["php/composer.lock.json", "php/composer.lock"];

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

fn composer_update(set: &ResolvedSet, offline: bool) -> Result<BackendPlan, BackendError> {
    plan_configured(&Request {
        workspace: ws(),
        set,
        selection: &Selection::Packages(vec!["psr/log".to_owned()]),
        offline,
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
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    .expect("plan") else {
        panic!("expected a run");
    };
    assert_eq!(
        argv[argv.len() - 6..].join(" "),
        format!(
            "run @rules_dx//php/private/tools/lock -- --dir {} --upgrade-all",
            ws().join("php").display()
        )
    );
}

#[test]
fn composer_update_upgrades_only_the_requested_packages() {
    let set = composer_set(&COMPOSER_LOCKS);
    let BackendPlan::Run { argv, .. } = composer_update(&set, false).expect("plan") else {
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
fn composer_update_refuses_offline() {
    let set = composer_set(&COMPOSER_LOCKS);
    assert!(matches!(
        composer_update(&set, true),
        Err(BackendError::OfflineRequired { .. })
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

fn cpan_update(workspace: &Path, offline: bool) -> Result<BackendPlan, BackendError> {
    plan_configured(&Request {
        workspace,
        set: &cpan_set(),
        selection: &Selection::Packages(vec!["Try::Tiny".to_owned()]),
        offline,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
}

#[test]
fn cpan_update_runs_carton_then_the_lock_step() {
    let dir = cpan_workspace();
    let BackendPlan::Sequence(runs) = cpan_update(dir.path(), false).expect("plan") else {
        panic!("expected a sequence");
    };
    assert_eq!(runs.len(), 3);
    for (run, (command, setup)) in runs.iter().zip([
        (["install"].as_slice(), REUSE_OR_EMPTY_INSTALL_DIR),
        (&["update", "Try::Tiny"], RECORD_INSTALLED),
    ]) {
        let carton = &run.argv;
        let tail = carton
            .iter()
            .position(|arg| arg.starts_with("--run_under="))
            .expect("run_under");
        assert!(carton[tail].ends_with(setup), "{}", carton[tail]);
        assert_eq!(
            carton[tail + 1..],
            [&["@rules_dx//perl/private/tools:carton", "--"], command].concat()
        );
        assert!(run.env.iter().any(|entry| {
            let name = &entry.0;
            name == "PERL_CARTON_PATH"
        }));
    }
    let step = &runs[2].argv;
    assert!(
        step.iter().any(|arg| arg.ends_with(CONFIRM_INSTALLED)),
        "{step:?}"
    );
    assert_eq!(
        step[step.len() - 4..step.len() - 1],
        ["@rules_dx//perl/private/tools/lock", "--", "--dir"]
    );
    assert!(step[step.len() - 1].ends_with("app"));
}

fn cpan_full_update(workspace: &Path) -> BackendPlan {
    plan_configured(&Request {
        workspace,
        set: &cpan_set(),
        selection: &Selection::Full,
        offline: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    .expect("plan")
}

#[test]
fn a_full_cpan_update_installs_and_with_a_snapshot_also_moves_every_module() {
    let dir = cpan_workspace();
    let snapshot = dir.path().join(&cpan_set().locks[0]);
    for (snapshot_text, commands) in [
        (None, [["install"].as_slice()].as_slice()),
        (Some(""), &[&["install"], &["update"]]),
    ] {
        if let Some(text) = snapshot_text {
            fs::create_dir_all(snapshot.parent().expect("parent")).expect("dir");
            fs::write(&snapshot, text).expect("snapshot");
        }
        let BackendPlan::Sequence(runs) = cpan_full_update(dir.path()) else {
            panic!("expected a sequence");
        };
        let (lock, carton) = runs.split_last().expect("runs");
        assert_eq!(carton.len(), commands.len());
        for (run, command) in carton.iter().zip(commands) {
            assert!(
                run.argv.ends_with(
                    &[&["@rules_dx//perl/private/tools:carton", "--"], *command]
                        .concat()
                        .into_iter()
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                )
            );
        }
        assert!(
            lock.argv
                .contains(&"@rules_dx//perl/private/tools/lock".to_owned())
        );
    }
}

fn cpan_remove(workspace: &Path, offline: bool) -> Result<BackendPlan, BackendError> {
    plan_configured_edit(&Request {
        workspace,
        set: &cpan_set(),
        selection: &Selection::Full,
        offline,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
}

#[test]
fn cpan_remove_prunes_the_snapshot_with_carton_before_the_lock_step() {
    let dir = cpan_workspace();
    let snapshot = dir.path().join(&cpan_set().locks[0]);
    fs::create_dir_all(snapshot.parent().expect("parent")).expect("dir");
    fs::write(snapshot, "").expect("snapshot");
    let BackendPlan::Sequence(runs) = cpan_remove(dir.path(), false).expect("plan") else {
        panic!("expected a sequence");
    };
    assert_eq!(runs.len(), 2);
    assert!(runs[0].argv.ends_with(&[
        "@rules_dx//perl/private/tools:carton".to_owned(),
        "--".to_owned(),
        "install".to_owned()
    ]));
    assert!(
        runs[1]
            .argv
            .contains(&"@rules_dx//perl/private/tools/lock".to_owned())
    );
    assert!(matches!(
        cpan_remove(dir.path(), true),
        Err(BackendError::OfflineRequired { .. })
    ));
}

#[test]
fn cpan_update_refuses_offline() {
    let dir = cpan_workspace();
    assert!(matches!(
        cpan_update(dir.path(), true),
        Err(BackendError::OfflineRequired { .. })
    ));
}

#[test]
fn cpan_check_installs_the_snapshot_in_deployment_mode() {
    let plan = check_configured(&Request {
        workspace: ws(),
        set: &cpan_set(),
        selection: &Selection::Full,
        offline: false,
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
            head: &no_head(),
            closure: &UvClosure::default(),
        }),
        Err(BackendError::OfflineRequired { .. })
    ));
}

fn upgrading_sets() -> [(ResolvedSet, &'static str); 4] {
    let set = |ecosystem, manifest: &str, locks: &[&str]| ResolvedSet {
        name: "deps".to_owned(),
        ecosystem,
        dir: "app".to_owned(),
        manifests: vec![manifest.to_owned()],
        locks: locks.iter().map(|&lock| lock.to_owned()).collect(),
        repository: None,
        unread: None,
    };
    [
        (
            set(
                Ecosystem::Cabal,
                "app/cabal.project",
                &["app/cabal.project.freeze", "app/cabal.lock.json"],
            ),
            "@rules_dx//haskell/private/tools/lock",
        ),
        (
            set(Ecosystem::Dub, "app/dub.json", &["app/dub.lock.json"]),
            "@rules_dx//d/private/tools/lock",
        ),
        (
            set(Ecosystem::Fpm, "app/fpm.toml", &["app/fpm.lock.json"]),
            "@rules_dx//fortran/private/tools/lock",
        ),
        (
            set(
                Ecosystem::Julia,
                "app/Project.toml",
                &["app/Manifest.toml", "app/Manifest.bazel.json"],
            ),
            "@rules_dx//julia/private/tools/lock",
        ),
    ]
}

fn upgrade(
    set: &ResolvedSet,
    selection: &Selection,
    offline: bool,
) -> Result<BackendPlan, BackendError> {
    plan_configured(&Request {
        workspace: ws(),
        set,
        selection,
        offline,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
}

fn check(
    set: &ResolvedSet,
    selection: &Selection,
    offline: bool,
) -> Result<CheckPlan, BackendError> {
    check_configured(&Request {
        workspace: ws(),
        set,
        selection,
        offline,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
}

#[test]
fn a_lock_step_that_upgrades_gets_the_named_packages_or_all() {
    let app = ws().join("app").to_string_lossy().into_owned();
    for (set, resolver) in upgrading_sets() {
        let ends_with = |argv: &[String], flags: &str| {
            let want = format!("run {resolver} -- --dir {app} {flags}");
            assert!(argv.join(" ").ends_with(&want), "{argv:?}");
        };
        for (request, flags) in [
            (
                Selection::Packages(vec!["one".to_owned(), "two".to_owned()]),
                "--upgrade one --upgrade two",
            ),
            (Selection::Full, "--upgrade-all"),
        ] {
            let BackendPlan::Run { argv, .. } = upgrade(&set, &request, false).expect("plan")
            else {
                panic!("expected a run");
            };
            ends_with(&argv, flags);
        }
        let CheckPlan::Run { argv, .. } = check(&set, &Selection::Full, false).expect("plan")
        else {
            panic!("expected a run");
        };
        ends_with(&argv, "--check");
    }
}

#[test]
fn a_lock_step_that_upgrades_refuses_offline_and_a_check_of_one_package() {
    for (set, _) in upgrading_sets() {
        for error in [
            upgrade(&set, &Selection::Full, true).expect_err("update"),
            check(&set, &Selection::Full, true).expect_err("check"),
        ] {
            assert!(matches!(error, BackendError::OfflineRequired { .. }));
        }
        let one = Selection::Packages(vec!["one".to_owned()]);
        assert!(matches!(
            check(&set, &one, false),
            Err(BackendError::Unsupported { .. })
        ));
    }
}
