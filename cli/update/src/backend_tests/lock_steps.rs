use super::{dir_arg, no_head, ws};
use crate::backend::{
    BackendError, BackendPlan, CheckPlan, Request, UvClosure, check_configured, plan_configured,
    plan_ruby_lock,
};
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, Selection};
use std::path::Path;

fn ruby_set() -> ResolvedSet {
    ResolvedSet {
        name: "bundle".to_owned(),
        ecosystem: Ecosystem::Ruby,
        dir: "app".to_owned(),
        manifests: vec!["app/Gemfile".to_owned()],
        locks: vec!["app/Gemfile.lock".to_owned()],
        repository: None,
        unread: None,
    }
}

#[test]
fn ruby_lock_runs_the_pinned_resolver_on_the_gemfile_dir() {
    let plan = plan_ruby_lock(
        Path::new("/ws"),
        &ruby_set(),
        "rake",
        false,
        false,
        &no_head(),
    )
    .expect("plan");
    assert_eq!(plan.dir, "app");
    assert_eq!(plan.env, Vec::<(String, String)>::new());
    let resolver = "@rules_dx//ruby/private/tools/lock";
    let tail = plan.argv.iter().position(|arg| arg == resolver);
    let tail_2 = &plan.argv[tail.expect("resolver target")..];
    let dir = Path::new("/ws").join("app");
    assert_eq!(
        tail_2,
        [
            resolver,
            "--",
            "--dir",
            &dir.to_string_lossy(),
            "--upgrade",
            "rake"
        ]
    );
}

#[test]
fn ruby_lock_refuses_frozen_and_offline() {
    assert!(matches!(
        plan_ruby_lock(
            Path::new("/ws"),
            &ruby_set(),
            "rake",
            false,
            true,
            &no_head()
        ),
        Err(BackendError::FrozenLocked { .. })
    ));
    assert!(matches!(
        plan_ruby_lock(
            Path::new("/ws"),
            &ruby_set(),
            "rake",
            true,
            false,
            &no_head()
        ),
        Err(BackendError::OfflineRequired { .. })
    ));
}

#[test]
fn ruby_runs_the_lock_step_and_upgrades_named_gems() {
    let dir = dx_test_scratch::tempdir("ruby_backend");
    let gems = ResolvedSet {
        name: "gems".to_owned(),
        ecosystem: Ecosystem::Ruby,
        dir: "native".to_owned(),
        manifests: vec!["native/Gemfile".to_owned()],
        locks: vec!["native/ruby.lock.json".to_owned()],
        repository: None,
        unread: None,
    };
    let set_dir = dir.path().join("native").display().to_string();
    let plan = |request: &Selection, offline: bool, frozen: bool| {
        plan_configured(&Request {
            workspace: dir.path(),
            set: &gems,
            selection: request,
            offline,
            frozen,
            head: &no_head(),
            closure: &UvClosure::default(),
        })
    };
    let check = |request: &Selection, offline: bool| {
        check_configured(&Request {
            workspace: dir.path(),
            set: &gems,
            selection: request,
            offline,
            frozen: false,
            head: &no_head(),
            closure: &UvClosure::default(),
        })
    };
    let tail = |argv: &[String], from: &str| {
        let at = argv.iter().position(|arg| arg == from).expect("run");
        argv[at..].join(" ")
    };
    let BackendPlan::Run { argv, .. } = plan(&Selection::Full, false, false).expect("plan") else {
        panic!("expected a run");
    };
    assert_eq!(
        tail(&argv, "run"),
        format!("run @rules_dx//ruby/private/tools/lock -- --dir {set_dir}")
    );
    let named = Selection::Packages(vec!["rack".to_owned(), "rake".to_owned()]);
    let BackendPlan::Run {
        argv: plan_argv, ..
    } = plan(&named, false, false).expect("plan")
    else {
        panic!("expected a run");
    };
    assert_eq!(
        tail(&plan_argv, "run"),
        format!(
            "run @rules_dx//ruby/private/tools/lock -- --dir {set_dir} --upgrade rack --upgrade rake"
        )
    );
    let CheckPlan::Run {
        argv: check_argv, ..
    } = check(&Selection::Full, false).expect("check")
    else {
        panic!("expected a run");
    };
    assert_eq!(
        tail(&check_argv, "run"),
        format!("run @rules_dx//ruby/private/tools/lock -- --dir {set_dir} --check")
    );
    assert!(matches!(
        check(&named, false),
        Err(BackendError::Unsupported { .. })
    ));
    assert!(matches!(
        check(&Selection::Full, true),
        Err(BackendError::OfflineRequired { .. })
    ));
    assert!(matches!(
        plan(&Selection::Full, true, false),
        Err(BackendError::OfflineRequired { .. })
    ));
    assert!(matches!(
        plan(&Selection::Full, false, true),
        Err(BackendError::FrozenLocked { .. })
    ));
}

#[test]
fn a_whole_set_lock_step_plans_and_checks_the_set_dir() {
    let cases: [(Ecosystem, &str, &str, &[&str], &str); 8] = [
        (
            Ecosystem::Ansible,
            "play",
            "requirements.yml",
            &["ansible.lock.json"],
            "@rules_dx//ansible/private/tools/lock",
        ),
        (
            Ecosystem::Bicep,
            "infra",
            "*.bicep",
            &["bicep.lock.json"],
            "@rules_dx//bicep/private/tools/lock",
        ),
        (
            Ecosystem::Cabal,
            "hs",
            "cabal.project",
            &["cabal.project.freeze", "cabal.lock.json"],
            "@rules_dx//haskell/private/tools/lock",
        ),
        (
            Ecosystem::Dub,
            "native",
            "dub.json",
            &["dub.lock.json"],
            "@rules_dx//d/private/tools/lock",
        ),
        (
            Ecosystem::Fpm,
            "native",
            "fpm.toml",
            &["fpm.lock.json"],
            "@rules_dx//fortran/private/tools/lock",
        ),
        (
            Ecosystem::LuaRocks,
            "lua",
            "*.rockspec",
            &["luarocks.lock.json"],
            "@rules_dx//lua/private/tools/lock",
        ),
        (
            Ecosystem::Nuget,
            "third_party/dotnet",
            "paket.dependencies",
            &["nuget.lock.json", "paket.lock"],
            "@rules_dx//csharp/private/tools/lock",
        ),
        (
            Ecosystem::Zig,
            "native",
            "build.zig.zon",
            &["zig.lock.json"],
            "@rules_dx//zig/private/tools/lock",
        ),
    ];
    let named = Selection::Packages(vec!["one".to_owned()]);
    for (ecosystem, dir, manifest, locks, resolver) in cases {
        let set = ResolvedSet {
            name: format!("{dir}-set"),
            ecosystem,
            dir: dir.to_owned(),
            manifests: vec![format!("{dir}/{manifest}")],
            locks: locks.iter().map(|lock| format!("{dir}/{lock}")).collect(),
            repository: None,
            unread: None,
        };
        let plan = |request: &Selection, offline: bool, frozen: bool| {
            plan_configured(&Request {
                workspace: ws(),
                set: &set,
                selection: request,
                offline,
                frozen,
                head: &no_head(),
                closure: &UvClosure::default(),
            })
        };
        let check = |request: &Selection, offline: bool| {
            check_configured(&Request {
                workspace: ws(),
                set: &set,
                selection: request,
                offline,
                frozen: false,
                head: &no_head(),
                closure: &UvClosure::default(),
            })
        };
        let lock_step = format!("run {resolver} -- --dir {}", dir_arg(dir));
        let BackendPlan::Run { argv, .. } = plan(&Selection::Full, false, false).expect("plan")
        else {
            panic!("expected a run for {resolver}");
        };
        assert_eq!(argv[argv.len() - 5..].join(" "), lock_step);
        let CheckPlan::Run {
            argv: check_argv, ..
        } = check(&Selection::Full, false).expect("check")
        else {
            panic!("expected a check run for {resolver}");
        };
        assert_eq!(
            check_argv[check_argv.len() - 6..].join(" "),
            format!("{lock_step} --check")
        );
        for error in [
            plan(&named, false, false).expect_err("one package is not resolved alone"),
            check(&named, false).expect_err("one package is not checked alone"),
        ] {
            assert!(
                matches!(error, BackendError::Unsupported { set: ref unsupported, .. } if *unsupported == set.name),
                "{resolver}: {error:?}"
            );
        }
        for error in [
            plan(&Selection::Full, true, false).expect_err("offline update"),
            check(&Selection::Full, true).expect_err("offline check"),
        ] {
            assert!(
                matches!(error, BackendError::OfflineRequired { .. }),
                "{resolver}: {error:?}"
            );
        }
        let frozen = plan(&Selection::Full, false, true).expect_err("frozen update");
        assert!(
            matches!(frozen, BackendError::FrozenLocked { .. }),
            "{resolver}: {frozen:?}"
        );
    }
}
