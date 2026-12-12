use super::{dir_arg, no_head, ws};
use crate::backend::{
    BackendError, BackendPlan, CheckPlan, UvClosure, check_configured, plan_configured,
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

fn ansible_set() -> ResolvedSet {
    ResolvedSet {
        name: "cols".to_owned(),
        ecosystem: Ecosystem::Ansible,
        dir: "play".to_owned(),
        manifests: vec!["play/requirements.yml".to_owned()],
        locks: vec!["play/ansible.lock.json".to_owned()],
        repository: None,
    }
}

#[test]
fn ansible_update_runs_the_lock_step() {
    let dir = dx_test_scratch::tempdir("ansible_backend");
    let plan = |request: &Selection, offline: bool, frozen: bool| {
        plan_configured(
            dir.path(),
            &ansible_set(),
            request,
            offline,
            frozen,
            &no_head(),
            &UvClosure::default(),
        )
    };
    let BackendPlan::Run { argv, .. } = plan(&Selection::Full, false, false).expect("plan") else {
        panic!("expected a run");
    };
    assert_eq!(
        argv[argv.len() - 5..].join(" "),
        format!(
            "run @rules_dx//ansible/private/tools/lock -- --dir {}",
            dir.path().join("play").display()
        )
    );
    assert!(matches!(
        plan(&Selection::Packages(vec!["a.one".to_owned()]), false, false),
        Err(BackendError::Unsupported { .. })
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

fn luarocks_set() -> ResolvedSet {
    ResolvedSet {
        name: "rocks".to_owned(),
        ecosystem: Ecosystem::LuaRocks,
        dir: "lua".to_owned(),
        manifests: vec!["lua/*.rockspec".to_owned()],
        locks: vec!["lua/luarocks.lock.json".to_owned()],
        repository: None,
    }
}

#[test]
fn luarocks_update_runs_the_lock_step() {
    let dir = dx_test_scratch::tempdir("luarocks_backend");
    let plan = |request: &Selection, offline: bool| {
        plan_configured(
            dir.path(),
            &luarocks_set(),
            request,
            offline,
            false,
            &no_head(),
            &UvClosure::default(),
        )
    };
    let BackendPlan::Run { argv, .. } = plan(&Selection::Full, false).expect("plan") else {
        panic!("expected a run");
    };
    assert_eq!(
        argv[argv.len() - 5..].join(" "),
        format!(
            "run @rules_dx//lua/private/tools/lock -- --dir {}",
            dir.path().join("lua").display()
        )
    );
    assert!(matches!(
        plan(&Selection::Packages(vec!["inspect".to_owned()]), false),
        Err(BackendError::Unsupported { .. })
    ));
    assert!(matches!(
        plan(&Selection::Full, true),
        Err(BackendError::OfflineRequired { .. })
    ));
}

fn rehash_set(name: &str, ecosystem: Ecosystem, manifest: &str, lock: &str) -> ResolvedSet {
    ResolvedSet {
        name: name.to_owned(),
        ecosystem,
        dir: "native".to_owned(),
        manifests: vec![manifest.to_owned()],
        locks: vec![lock.to_owned()],
        repository: None,
    }
}

#[test]
fn dub_runs_the_lock_step_for_the_whole_set() {
    let dir = dx_test_scratch::tempdir("dub_backend");
    let dub = rehash_set(
        "dub",
        Ecosystem::Dub,
        "native/dub.json",
        "native/dub.lock.json",
    );
    let run = |request: &Selection, offline: bool, frozen: bool| {
        plan_configured(
            dir.path(),
            &dub,
            request,
            offline,
            frozen,
            &no_head(),
            &UvClosure::default(),
        )
    };
    let BackendPlan::Run { argv, .. } = run(&Selection::Full, false, false).expect("plan") else {
        panic!("expected a run");
    };
    assert_eq!(
        argv[argv.len() - 5..].join(" "),
        format!(
            "run @rules_dx//d/private/tools/lock -- --dir {}",
            dir.path().join("native").display()
        )
    );
    let named = Selection::Packages(vec!["silly".to_owned()]);
    assert!(matches!(
        run(&named, false, false),
        Err(BackendError::Unsupported { .. })
    ));
    assert!(matches!(
        run(&Selection::Full, true, false),
        Err(BackendError::OfflineRequired { .. })
    ));
    assert!(matches!(
        run(&Selection::Full, false, true),
        Err(BackendError::FrozenLocked { .. })
    ));
}

#[test]
fn ruby_runs_the_lock_step_and_upgrades_named_gems() {
    let dir = dx_test_scratch::tempdir("ruby_backend");
    let gems = rehash_set(
        "gems",
        Ecosystem::Ruby,
        "native/Gemfile",
        "native/ruby.lock.json",
    );
    let set_dir = dir.path().join("native").display().to_string();
    let plan = |request: &Selection, offline: bool, frozen: bool| {
        plan_configured(
            dir.path(),
            &gems,
            request,
            offline,
            frozen,
            &no_head(),
            &UvClosure::default(),
        )
    };
    let check = |request: &Selection, offline: bool| {
        check_configured(
            dir.path(),
            &gems,
            request,
            offline,
            false,
            &no_head(),
            &UvClosure::default(),
        )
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
fn zig_and_fpm_run_their_lock_steps() {
    let dir = dx_test_scratch::tempdir("lock_step_backend");
    let named = Selection::Packages(vec!["xxhash".to_owned()]);
    for (set, resolver) in [
        (
            rehash_set(
                "zig",
                Ecosystem::Zig,
                "native/build.zig.zon",
                "native/zig.lock.json",
            ),
            "@rules_dx//zig/private/tools/lock",
        ),
        (
            rehash_set(
                "fpm",
                Ecosystem::Fpm,
                "native/fpm.toml",
                "native/fpm.lock.json",
            ),
            "@rules_dx//fortran/private/tools/lock",
        ),
    ] {
        let run = |request: &Selection, offline: bool| {
            plan_configured(
                dir.path(),
                &set,
                request,
                offline,
                false,
                &no_head(),
                &UvClosure::default(),
            )
        };
        let BackendPlan::Run { argv, .. } = run(&Selection::Full, false).expect("plan") else {
            panic!("expected a run");
        };
        assert_eq!(
            argv[argv.len() - 5..].join(" "),
            format!(
                "run {resolver} -- --dir {}",
                dir.path().join("native").display()
            )
        );
        assert!(matches!(
            run(&named, false),
            Err(BackendError::Unsupported { .. })
        ));
        assert!(matches!(
            run(&Selection::Full, true),
            Err(BackendError::OfflineRequired { .. })
        ));
        let check = |request: &Selection| {
            check_configured(
                dir.path(),
                &set,
                request,
                false,
                false,
                &no_head(),
                &UvClosure::default(),
            )
        };
        let CheckPlan::Run {
            argv: check_argv, ..
        } = check(&Selection::Full).expect("check")
        else {
            panic!("expected a run");
        };
        assert_eq!(
            check_argv[check_argv.len() - 6..].join(" "),
            format!(
                "run {resolver} -- --dir {} --check",
                dir.path().join("native").display()
            )
        );
        assert!(matches!(
            check(&named),
            Err(BackendError::Unsupported { .. })
        ));
    }
}

fn cabal_set() -> ResolvedSet {
    ResolvedSet {
        name: "hackage".to_owned(),
        ecosystem: Ecosystem::Cabal,
        dir: "hs".to_owned(),
        manifests: vec!["hs/cabal.project".to_owned()],
        locks: vec![
            "hs/cabal.project.freeze".to_owned(),
            "hs/cabal.lock.json".to_owned(),
        ],
        repository: None,
    }
}

#[test]
fn cabal_update_runs_the_lock_step() {
    let dir = dx_test_scratch::tempdir("cabal_backend");
    let plan = |request: &Selection, offline: bool, frozen: bool| {
        plan_configured(
            dir.path(),
            &cabal_set(),
            request,
            offline,
            frozen,
            &no_head(),
            &UvClosure::default(),
        )
    };
    let BackendPlan::Run { argv, .. } = plan(&Selection::Full, false, false).expect("plan") else {
        panic!("expected a run");
    };
    assert!(argv.contains(&"@rules_dx//haskell/private/tools/lock".to_owned()));
    assert_eq!(
        argv.last().map(String::as_str),
        Some(dir.path().join("hs").to_string_lossy().as_ref())
    );
    assert!(matches!(
        plan(&Selection::Full, true, false),
        Err(BackendError::OfflineRequired { .. })
    ));
    assert!(matches!(
        plan(&Selection::Full, false, true),
        Err(BackendError::FrozenLocked { .. })
    ));
    drop(
        plan(&Selection::Packages(vec!["safe".to_owned()]), false, false)
            .expect_err("expected an error"),
    );
}

#[test]
fn cabal_check_runs_the_lock_step_in_check_mode() {
    let dir = dx_test_scratch::tempdir("cabal_backend_check");
    let CheckPlan::Run { argv, .. } = check_configured(
        dir.path(),
        &cabal_set(),
        &Selection::Full,
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
    .expect("plan") else {
        panic!("expected a run");
    };
    assert!(argv.contains(&"@rules_dx//haskell/private/tools/lock".to_owned()));
    assert_eq!(argv.last().map(String::as_str), Some("--check"));
}

fn bicep_set() -> ResolvedSet {
    ResolvedSet {
        name: "bicep".to_owned(),
        ecosystem: Ecosystem::Bicep,
        dir: "infra".to_owned(),
        manifests: vec!["infra/*.bicep".to_owned()],
        locks: vec!["infra/bicep.lock.json".to_owned()],
        repository: None,
    }
}

#[test]
fn bicep_check_and_update_run_the_lock_step() {
    let dir = dx_test_scratch::tempdir("bicep_backend");
    let set = bicep_set();
    let plan = |request: &Selection, offline: bool, frozen: bool| {
        plan_configured(
            dir.path(),
            &set,
            request,
            offline,
            frozen,
            &no_head(),
            &UvClosure::default(),
        )
    };
    let check = |request: &Selection, offline: bool| {
        check_configured(
            dir.path(),
            &set,
            request,
            offline,
            false,
            &no_head(),
            &UvClosure::default(),
        )
    };
    let lock_step = format!(
        "run @rules_dx//bicep/private/tools/lock -- --dir {}",
        dir.path().join("infra").display()
    );
    let BackendPlan::Run { argv, .. } = plan(&Selection::Full, false, false).expect("plan") else {
        panic!("expected a run");
    };
    assert_eq!(argv[argv.len() - 5..].join(" "), lock_step);
    let CheckPlan::Run {
        argv: check_argv, ..
    } = check(&Selection::Full, false).expect("check")
    else {
        panic!("expected a run");
    };
    assert_eq!(
        check_argv[check_argv.len() - 6..].join(" "),
        format!("{lock_step} --check")
    );
    let module = Selection::Packages(vec!["br/public:avm/res/storage/storage-account".to_owned()]);
    for error in [
        plan(&module, false, false).expect_err("one module is not resolved alone"),
        check(&module, false).expect_err("one module is not checked alone"),
    ] {
        assert!(
            matches!(error, BackendError::Unsupported { set: ref unsupported, .. } if unsupported == "bicep"),
            "{error:?}"
        );
    }
    for error in [
        plan(&Selection::Full, true, false).expect_err("offline update"),
        check(&Selection::Full, true).expect_err("offline check"),
    ] {
        assert!(
            matches!(error, BackendError::OfflineRequired { .. }),
            "{error:?}"
        );
    }
    assert!(matches!(
        plan(&Selection::Full, false, true),
        Err(BackendError::FrozenLocked { .. })
    ));
}

fn nuget_set() -> ResolvedSet {
    ResolvedSet {
        name: "nuget".to_owned(),
        ecosystem: Ecosystem::Nuget,
        dir: "third_party/dotnet".to_owned(),
        manifests: vec!["third_party/dotnet/paket.dependencies".to_owned()],
        locks: vec![
            "third_party/dotnet/nuget.lock.json".to_owned(),
            "third_party/dotnet/paket.lock".to_owned(),
        ],
        repository: None,
    }
}

#[test]
fn nuget_runs_the_lock_step_for_the_whole_set() {
    let set = nuget_set();
    let closure = UvClosure::default();
    let run = |request: &Selection, offline: bool, frozen: bool| {
        plan_configured(ws(), &set, request, offline, frozen, &no_head(), &closure)
    };
    let BackendPlan::Run { argv, .. } = run(&Selection::Full, false, false).expect("plan") else {
        panic!("expected a run");
    };
    assert_eq!(
        argv[argv.len() - 5..].join(" "),
        format!(
            "run @rules_dx//csharp/private/tools/lock -- --dir {}",
            dir_arg("third_party/dotnet")
        )
    );
    let named = Selection::Packages(vec!["Newtonsoft.Json".to_owned()]);
    assert!(matches!(
        run(&named, false, false),
        Err(BackendError::Unsupported { .. })
    ));
    assert!(matches!(
        run(&Selection::Full, true, false),
        Err(BackendError::OfflineRequired { .. })
    ));
    assert!(matches!(
        run(&Selection::Full, false, true),
        Err(BackendError::FrozenLocked { .. })
    ));
}
