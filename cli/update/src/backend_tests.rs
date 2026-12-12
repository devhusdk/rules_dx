use super::*;
use dx_process::BazelHead;
use std::env;
#[cfg(unix)]
use std::ffi::OsStr;

const COMPOSER_LOCKS: [&str; 2] = ["php/composer.lock.json", "php/composer.lock"];

const JULIA_BUILD: &str = "julia_pkg_resolve(name = \"resolve\")\njulia_pkg_resolve_test(name = \"resolve_test\", resolver = \":resolve\")\n";

const FLUTTER_PUBSPEC: &str = "dependencies:\n  flutter:\n    sdk: flutter\n";

fn ws() -> &'static Path {
    Path::new("/dx-workspace")
}

fn ws_arg() -> String {
    ws().to_string_lossy().into_owned()
}

fn dir_arg(rel: &str) -> String {
    ws().join(rel).to_string_lossy().into_owned()
}

fn scratch_arg(rel: &str) -> String {
    let path = Path::new("/scratch/1").join(rel);
    path.to_string_lossy().into_owned()
}

fn no_head() -> BazelHead {
    BazelHead::default()
}

#[test]
fn backend_error_message_starts_with_code() {
    let set = "go".to_owned();
    for error in [
        BackendError::Unsupported {
            set: set.clone(),
            reason: "why",
        },
        BackendError::OfflineRequired { set: set.clone() },
        BackendError::FrozenLocked { set: set.clone() },
        BackendError::NoCacheDir {
            set: set.clone(),
            tool: "opam",
        },
        BackendError::BackendUnavailable {
            set,
            tool: "uv",
            var: UV_BIN_VAR,
            what: "uv",
            detail: None,
        },
    ] {
        assert!(error.to_string().starts_with(error.code()), "{error}");
    }
}

#[test]
fn backend_error_maps_to_a_dx_error_kind() {
    use dx_error::ErrorKind;
    let set = || "go".to_owned();
    let cases = [
        (
            BackendError::Unsupported {
                set: set(),
                reason: "why",
            },
            ErrorKind::Failure,
        ),
        (
            BackendError::OfflineRequired { set: set() },
            ErrorKind::Failure,
        ),
        (
            BackendError::FrozenLocked { set: set() },
            ErrorKind::Failure,
        ),
        (
            BackendError::NonUtf8Path {
                set: set(),
                path: "p".to_owned(),
            },
            ErrorKind::Failure,
        ),
        (
            BackendError::NoCacheDir {
                set: set(),
                tool: "opam",
            },
            ErrorKind::Infra,
        ),
        (
            BackendError::BackendUnavailable {
                set: set(),
                tool: "uv",
                var: UV_BIN_VAR,
                what: "uv",
                detail: None,
            },
            ErrorKind::Infra,
        ),
    ];
    for (error, kind) in cases {
        let text = error.to_string();
        let mapped = DxError::from(error);
        assert_eq!(mapped.kind(), kind, "{text}");
        assert_eq!(mapped.message(), text);
    }
}

#[test]
fn unavailable_renders_the_bazel_detail_and_keeps_the_pin_text() {
    let error = BackendError::BackendUnavailable {
        set: "s".to_owned(),
        tool: "uv",
        var: UV_BIN_VAR,
        what: "uv",
        detail: Some("exit 1: boom".to_owned()),
    };
    let text = error.to_string();
    assert!(text.contains("set DX_UV_BIN"), "{text}");
    assert!(text.contains("PATH is never searched"), "{text}");
    assert!(
        text.ends_with("; Bazel resolution failed: exit 1: boom"),
        "{text}"
    );
}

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

fn composer_set(locks: &[&str]) -> ResolvedSet {
    ResolvedSet {
        name: "php".to_owned(),
        ecosystem: Ecosystem::Composer,
        dir: "php".to_owned(),
        manifests: vec!["php/composer.json".to_owned()],
        locks: locks.iter().map(|lock| (*lock).to_owned()).collect(),
        repository: None,
    }
}

fn composer_update(
    set: &ResolvedSet,
    offline: bool,
    frozen: bool,
) -> Result<BackendPlan, BackendError> {
    plan_configured(
        ws(),
        set,
        &Selection::Packages(vec!["psr/log".to_owned()]),
        offline,
        frozen,
        &no_head(),
        &UvClosure::default(),
    )
}

#[test]
fn composer_update_runs_the_lock_step() {
    let set = composer_set(&COMPOSER_LOCKS);
    let BackendPlan::Run { argv, .. } = plan_configured(
        ws(),
        &set,
        &Selection::Full,
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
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
    let plan = check_configured(
        ws(),
        &set,
        &Selection::Full,
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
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
    let error = check_configured(
        ws(),
        &set,
        &Selection::Packages(vec!["psr/log".to_owned()]),
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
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
    }
}

fn cpan_workspace() -> dx_test_scratch::TempDir {
    dx_test_scratch::scratch("cpan_backend").unwrap()
}

fn cpan_update(workspace: &Path, offline: bool, frozen: bool) -> Result<BackendPlan, BackendError> {
    plan_configured(
        workspace,
        &cpan_set(),
        &Selection::Packages(vec!["Try::Tiny".to_owned()]),
        offline,
        frozen,
        &no_head(),
        &UvClosure::default(),
    )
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
    let plan = check_configured(
        ws(),
        &cpan_set(),
        &Selection::Full,
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
    .expect("plan");
    let CheckPlan::Run { argv, .. } = plan else {
        panic!("expected a run");
    };
    assert_eq!(argv[argv.len() - 2..], ["install", "--deployment"]);
    assert!(matches!(
        check_configured(
            ws(),
            &cpan_set(),
            &Selection::Full,
            true,
            false,
            &no_head(),
            &UvClosure::default()
        ),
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
    }
}

fn julia_workspace(build: &str) -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::scratch("julia_backend").unwrap();
    dx_test_scratch::write(dir.path(), "app/BUILD.bazel", build).unwrap();
    dir
}

fn julia_update(
    workspace: &Path,
    request: &Selection,
    offline: bool,
    frozen: bool,
) -> Result<BackendPlan, BackendError> {
    plan_configured(
        workspace,
        &julia_set(),
        request,
        offline,
        frozen,
        &no_head(),
        &UvClosure::default(),
    )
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
        check_configured(
            workspace,
            &julia_set(),
            request,
            offline,
            false,
            &no_head(),
            &UvClosure::default(),
        )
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
    let dir = dx_test_scratch::scratch("ansible_backend").unwrap();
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
    let dir = dx_test_scratch::scratch("luarocks_backend").unwrap();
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
    let dir = dx_test_scratch::scratch("dub_backend").unwrap();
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
    let dir = dx_test_scratch::scratch("ruby_backend").unwrap();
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
    let dir = dx_test_scratch::scratch("lock_step_backend").unwrap();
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
    let dir = dx_test_scratch::scratch("cabal_backend").unwrap();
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
    let dir = dx_test_scratch::scratch("cabal_backend_check").unwrap();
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

fn swift_set() -> ResolvedSet {
    ResolvedSet {
        name: "swift".to_owned(),
        ecosystem: Ecosystem::SwiftPm,
        dir: "app".to_owned(),
        manifests: vec!["app/Package.swift".to_owned()],
        locks: vec!["app/Package.resolved".to_owned()],
        repository: None,
    }
}

fn opam_set() -> ResolvedSet {
    ResolvedSet {
        name: "ocaml".to_owned(),
        ecosystem: Ecosystem::Opam,
        dir: "app".to_owned(),
        manifests: vec!["app/app.opam".to_owned()],
        locks: vec!["app/app.opam.locked".to_owned()],
        repository: None,
    }
}

fn swift_update(
    packages: &[&str],
    offline: bool,
    frozen: bool,
) -> Result<BackendPlan, BackendError> {
    plan_configured(
        ws(),
        &swift_set(),
        &Selection::Packages(strings(packages)),
        offline,
        frozen,
        &no_head(),
        &UvClosure::default(),
    )
}

fn opam_update(offline: bool, frozen: bool) -> Result<BackendPlan, BackendError> {
    plan_configured(
        ws(),
        &opam_set(),
        &Selection::Packages(vec!["astring".to_owned()]),
        offline,
        frozen,
        &no_head(),
        &UvClosure::default(),
    )
}

#[test]
fn swift_check_resolves_in_a_copy_and_compares() {
    let plan = check_configured(
        ws(),
        &swift_set(),
        &Selection::Full,
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
    .expect("plan");
    let CheckPlan::Sequence(runs) = plan else {
        panic!("expected a sequence");
    };
    assert_eq!(runs.len(), 2);
    let argv = &runs[0].argv;
    assert!(argv.iter().any(|arg| arg.starts_with("--run_under=sh -c")
        && arg.ends_with(&format!("sh '{}' check", dir_arg("app")))));
    assert_eq!(
        runs[1].argv[runs[1].argv.len() - 5..],
        [
            "@rules_dx//swift/private/tools/lock",
            "--",
            "--dir",
            dir_arg("app").as_str(),
            "--check"
        ]
    );
    assert_eq!(
        argv[argv.len() - 4..],
        [
            "@rules_dx//swift/private/tools:swift",
            "--",
            "package",
            "resolve"
        ]
    );
    for (request, offline) in [
        (Selection::Full, true),
        (Selection::Packages(strings(&["a"])), false),
    ] {
        let _unused = check_configured(
            ws(),
            &swift_set(),
            &request,
            offline,
            false,
            &no_head(),
            &UvClosure::default(),
        )
        .unwrap_err();
    }
}

#[test]
fn swift_update_names_identities_and_refuses_frozen_and_offline() {
    let Ok(BackendPlan::Sequence(runs)) = swift_update(&["github.com/vapor/Vapor"], false, false)
    else {
        panic!("expected a sequence");
    };
    assert_eq!(runs.len(), 2);
    assert_eq!(
        runs[1].argv[runs[1].argv.len() - 4..],
        [
            "@rules_dx//swift/private/tools/lock",
            "--",
            "--dir",
            dir_arg("app").as_str()
        ]
    );
    let argv = &runs[0].argv;
    assert!(
        argv.iter()
            .any(|arg| arg.ends_with(&format!("sh '{}' apply", dir_arg("app"))))
    );
    assert_eq!(argv[argv.len() - 3..], ["package", "update", "vapor"]);
    assert!(matches!(
        swift_update(&["a"], true, false),
        Err(BackendError::OfflineRequired { .. })
    ));
    assert!(matches!(
        swift_update(&["a"], false, true),
        Err(BackendError::FrozenLocked { .. })
    ));
}

#[test]
fn opam_update_upgrades_then_relocks() {
    let BackendPlan::Sequence(runs) = opam_update(false, false).expect("plan") else {
        panic!("expected a sequence");
    };
    assert_eq!(runs.len(), 3);
    assert_eq!(
        runs[0].argv[runs[0].argv.len() - 2..],
        ["upgrade", "astring"]
    );
    assert_eq!(runs[1].argv[runs[1].argv.len() - 2..], ["lock", "app.opam"]);
    assert!(
        runs[2]
            .argv
            .iter()
            .any(|first| first == "@rules_dx//ocaml/private/tools/lock")
    );
    assert!(
        runs[0]
            .argv
            .iter()
            .any(|first| first.contains(&format!("cd '{}'", dir_arg("app"))))
    );
    assert!(
        runs[1]
            .argv
            .contains(&"@rules_dx//ocaml/private/tools:opam".to_owned())
    );
    assert!(runs[0].env.iter().any(|entry| {
        let name = &entry.0;
        name == "OPAMROOT"
    }));
}

#[test]
fn opam_update_refuses_frozen_and_offline() {
    assert!(matches!(
        opam_update(false, true),
        Err(BackendError::FrozenLocked { .. })
    ));
    assert!(matches!(
        opam_update(true, false),
        Err(BackendError::OfflineRequired { .. })
    ));
}

#[test]
fn opam_check_dry_runs_the_locked_install() {
    let plan = check_configured(
        ws(),
        &opam_set(),
        &Selection::Full,
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
    .expect("plan");
    let CheckPlan::Run { argv, .. } = plan else {
        panic!("expected a run");
    };
    assert_eq!(
        argv[argv.len() - 6..],
        [
            "install",
            "--locked",
            "--deps-only",
            "--dry-run",
            "--show-actions",
            "."
        ]
    );
    assert!(matches!(
        check_configured(
            ws(),
            &opam_set(),
            &Selection::Full,
            true,
            false,
            &no_head(),
            &UvClosure::default()
        ),
        Err(BackendError::OfflineRequired { .. })
    ));
}

fn pub_set() -> ResolvedSet {
    ResolvedSet {
        name: "dart_deps".to_owned(),
        ecosystem: Ecosystem::Pub,
        dir: "app".to_owned(),
        manifests: vec!["app/pubspec.yaml".to_owned()],
        locks: vec!["app/pubspec.lock".to_owned()],
        repository: None,
    }
}

fn pub_workspace(pubspec: &str) -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::scratch("pub_backend").unwrap();
    dx_test_scratch::write(dir.path(), "app/pubspec.yaml", pubspec).unwrap();
    dir
}

fn pub_plan(
    workspace: &Path,
    request: &Selection,
    offline: bool,
    frozen: bool,
) -> Result<BackendPlan, BackendError> {
    plan_configured(
        workspace,
        &pub_set(),
        request,
        offline,
        frozen,
        &no_head(),
        &UvClosure::default(),
    )
}

#[test]
fn pub_update_runs_the_lock_step_with_upgrade() {
    let dir = pub_workspace("name: app\n");
    let app = dir.path().join("app").display().to_string();
    let BackendPlan::Run { argv, .. } = pub_plan(
        dir.path(),
        &Selection::Packages(vec!["http".to_owned(), "path".to_owned()]),
        false,
        false,
    )
    .expect("plan") else {
        panic!("expected a run");
    };
    assert_eq!(
        argv[argv.len() - 9..].join(" "),
        format!(
            "run @rules_dx//dart/private/tools/lock -- --dir {app} --upgrade http --upgrade path"
        )
    );
    let BackendPlan::Run {
        argv: plan_argv, ..
    } = pub_plan(dir.path(), &Selection::Full, false, false).expect("plan")
    else {
        panic!("expected a run");
    };
    assert_eq!(
        plan_argv[plan_argv.len() - 6..].join(" "),
        format!("run @rules_dx//dart/private/tools/lock -- --dir {app} --upgrade-all")
    );
}

#[test]
fn pub_update_refuses_frozen_and_offline() {
    let dir = pub_workspace("name: app\n");
    assert!(matches!(
        pub_plan(dir.path(), &Selection::Full, true, false),
        Err(BackendError::OfflineRequired { .. })
    ));
    assert!(matches!(
        pub_plan(dir.path(), &Selection::Full, false, true),
        Err(BackendError::FrozenLocked { .. })
    ));
    let flutter = pub_workspace(FLUTTER_PUBSPEC);
    assert!(matches!(
        pub_plan(flutter.path(), &Selection::Full, true, false),
        Err(BackendError::OfflineRequired { .. })
    ));
    assert!(matches!(
        pub_plan(flutter.path(), &Selection::Full, false, true),
        Err(BackendError::FrozenLocked { .. })
    ));
}

#[test]
fn flutter_pub_update_runs_the_rules_flutter_pub_target() {
    let dir = pub_workspace(FLUTTER_PUBSPEC);
    let BackendPlan::Run { argv, env } = pub_plan(
        dir.path(),
        &Selection::Packages(vec!["http".to_owned()]),
        false,
        false,
    )
    .expect("plan") else {
        panic!("expected a run");
    };
    let position = argv
        .iter()
        .position(|arg| arg == "@rules_flutter//flutter/pub")
        .expect("flutter pub target");
    let app = dir.path().join("app").to_string_lossy().into_owned();
    assert_eq!(
        argv[position + 1..],
        ["--", "pub", "upgrade", "http", "--directory", app.as_str()]
    );
    assert!(env.iter().any(|entry| {
        let name = &entry.0;
        name == "PUB_CACHE"
    }));
}

#[test]
fn flutter_pub_check_enforces_the_lockfile() {
    let dir = pub_workspace(FLUTTER_PUBSPEC);
    let check = |offline| {
        check_configured(
            dir.path(),
            &pub_set(),
            &Selection::Full,
            offline,
            false,
            &no_head(),
            &UvClosure::default(),
        )
    };
    let Ok(CheckPlan::Run { argv, .. }) = check(true) else {
        panic!("expected a run");
    };
    let position = argv
        .iter()
        .position(|arg| arg == "@rules_flutter//flutter/pub")
        .expect("flutter pub target");
    let app = dir.path().join("app").to_string_lossy().into_owned();
    assert_eq!(
        argv[position + 1..],
        [
            "--",
            "pub",
            "get",
            "--enforce-lockfile",
            "--offline",
            "--directory",
            app.as_str()
        ]
    );
}

#[test]
fn pub_check_runs_the_lock_step_check() {
    let dir = pub_workspace("name: app\n");
    let app = dir.path().join("app").display().to_string();
    let check = |offline, request: &Selection| {
        check_configured(
            dir.path(),
            &pub_set(),
            request,
            offline,
            false,
            &no_head(),
            &UvClosure::default(),
        )
    };
    let Ok(CheckPlan::Run { argv, .. }) = check(false, &Selection::Full) else {
        panic!("expected a run");
    };
    assert_eq!(
        argv[argv.len() - 6..].join(" "),
        format!("run @rules_dx//dart/private/tools/lock -- --dir {app} --check")
    );
    assert!(matches!(
        check(true, &Selection::Full),
        Err(BackendError::OfflineRequired { .. })
    ));
    assert!(matches!(
        check(false, &Selection::Packages(vec!["http".to_owned()])),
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
    let dir = dx_test_scratch::scratch("bicep_backend").unwrap();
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

fn npm_set(name: &str, dir: &str) -> ResolvedSet {
    ResolvedSet {
        name: name.to_owned(),
        ecosystem: Ecosystem::Npm,
        dir: dir.to_owned(),
        manifests: vec![format!("{dir}/package.json")],
        locks: vec![format!("{dir}/pnpm-lock.yaml")],
        repository: None,
    }
}

#[test]
fn null_device_names_the_os_null_file() {
    assert_eq!(null_device(Os::Windows), "NUL");
    assert_eq!(null_device(Os::Linux), "/dev/null");
    assert_eq!(null_device(Os::Macos), "/dev/null");
}

fn npm_env_expected() -> Vec<(String, String)> {
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    vec![
        ("npm_config_globalconfig".to_owned(), null.to_owned()),
        ("npm_config_userconfig".to_owned(), null.to_owned()),
    ]
}

fn npm_run(head: &BazelHead, run: &[&str], dir: &str, command: &[&str]) -> Vec<String> {
    [
        head.argv("run"),
        strings(run),
        strings(&["@pnpm//:pnpm", "--", "--dir"]),
        vec![dir_arg(dir)],
        strings(command),
    ]
    .concat()
}

#[cfg(unix)]
#[test]
fn non_utf8_set_directory_is_refused_before_any_tool_runs() {
    use std::os::unix::ffi::OsStrExt as _;
    let workspace = Path::new(OsStr::from_bytes(b"/ws\xff"));
    let set = npm_set("frontend", "apps/web");
    let err = plan_configured(
        workspace,
        &set,
        &Selection::Full,
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
    .expect_err("non-UTF-8 dir");
    assert_eq!(err.code(), "invalid_path");
    assert!(err.to_string().contains("/ws\u{fffd}/apps/web"), "{err}");
}

#[test]
fn configured_npm_update_runs_the_consumer_pnpm_in_the_set_directory() {
    let set = npm_set("frontend", "apps/web");
    let head = BazelHead::new(vec![], vec![], vec!["--output_base=/ob".to_owned()]);
    let planned = plan_configured(
        ws(),
        &set,
        &Selection::Full,
        false,
        false,
        &head,
        &UvClosure::default(),
    )
    .expect("npm update");
    assert_eq!(
        planned,
        BackendPlan::Run {
            argv: npm_run(&head, &[], "apps/web", &["install", "--lockfile-only"]),
            env: npm_env_expected(),
        }
    );
    let BackendPlan::Run { argv, .. } = planned else {
        panic!("npm update runs pnpm");
    };
    assert!(runs_bazel(&argv));
    assert!(argv.contains(&"--output_base=/ob".to_owned()), "{argv:?}");
    let planned_2 = plan_configured(
        ws(),
        &set,
        &Selection::Packages(vec!["@types/node".to_owned(), "react".to_owned()]),
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
    .expect("npm selective update");
    assert_eq!(
        planned_2,
        BackendPlan::Run {
            argv: npm_run(
                &no_head(),
                &[],
                "apps/web",
                &["update", "@types/node", "react", "--lockfile-only"]
            ),
            env: npm_env_expected(),
        }
    );
}

#[test]
fn configured_npm_check_verifies_the_lock_without_writing() {
    let set = npm_set("frontend", "apps/web");
    for frozen in [false, true] {
        assert_eq!(
            check_configured(
                ws(),
                &set,
                &Selection::Full,
                false,
                frozen,
                &no_head(),
                &UvClosure::default()
            )
            .expect("npm check"),
            CheckPlan::Run {
                argv: npm_run(
                    &no_head(),
                    &[],
                    "apps/web",
                    &["install", "--lockfile-only", "--frozen-lockfile"]
                ),
                env: npm_env_expected(),
            },
            "frozen {frozen}"
        );
    }
    let checked = check_configured(
        ws(),
        &set,
        &Selection::Full,
        true,
        false,
        &no_head(),
        &UvClosure::default(),
    )
    .expect("npm offline check");
    assert_eq!(
        checked,
        CheckPlan::Run {
            argv: npm_run(
                &no_head(),
                &["--repository_disable_download"],
                "apps/web",
                &[
                    "install",
                    "--lockfile-only",
                    "--frozen-lockfile",
                    "--offline"
                ]
            ),
            env: npm_env_expected(),
        }
    );
    let CheckPlan::Run { argv, .. } = checked else {
        panic!("npm check runs pnpm");
    };
    assert!(runs_bazel(&argv));
    let error = check_configured(
        ws(),
        &set,
        &Selection::Packages(vec!["react".to_owned()]),
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
    .expect_err("selective check");
    assert!(
        matches!(error, BackendError::Unsupported { set: ref unsupported, .. } if unsupported == "frontend"),
        "{error:?}"
    );
}

#[test]
fn configured_npm_offline_and_frozen_updates_refuse_before_running() {
    let set = npm_set("frontend", "apps/web");
    for request in [
        Selection::Full,
        Selection::Packages(vec!["react".to_owned()]),
    ] {
        let error = plan_configured(
            ws(),
            &set,
            &request,
            true,
            false,
            &no_head(),
            &UvClosure::default(),
        )
        .expect_err("offline update");
        assert_eq!(
            error,
            BackendError::OfflineRequired {
                set: "frontend".to_owned()
            }
        );
        let error_2 = plan_configured(
            ws(),
            &set,
            &request,
            false,
            true,
            &no_head(),
            &UvClosure::default(),
        )
        .expect_err("frozen update");
        assert_eq!(
            error_2,
            BackendError::FrozenLocked {
                set: "frontend".to_owned()
            }
        );
    }
}

#[test]
fn configured_npm_root_set_runs_in_the_workspace_root() {
    let set = npm_set("root", ".");
    match plan_configured(
        ws(),
        &set,
        &Selection::Full,
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    ) {
        Ok(BackendPlan::Run { argv, .. }) => {
            let dir = argv
                .iter()
                .skip_while(|arg| *arg != "--dir")
                .nth(1)
                .cloned()
                .unwrap_or_default();
            assert_eq!(dir, ws_arg());
        }
        other => panic!("{other:?}"),
    }
}

fn cargo_set(name: &str, dir: &str, repository: &str) -> ResolvedSet {
    let at = |file: &str| match dir {
        "." => file.to_owned(),
        _ => format!("{dir}/{file}"),
    };
    ResolvedSet {
        name: name.to_owned(),
        ecosystem: Ecosystem::Cargo,
        dir: dir.to_owned(),
        manifests: vec![at("Cargo.toml")],
        locks: vec![at("Cargo.lock")],
        repository: Some(repository.to_owned()),
    }
}

fn cargo_run(head: &BazelHead, dir: &str, command: &[&str]) -> Vec<String> {
    let dir = if dir == "." { ws_arg() } else { dir_arg(dir) };
    let manifest = format!("{dir}/Cargo.toml");
    [
        head.argv("run"),
        strings(&["@rules_dx//rust:cargo", "--"]),
        strings(command),
        strings(&["--manifest-path", &manifest]),
    ]
    .concat()
}

fn cargo_fetch(head: &BazelHead, args: &[&str]) -> Vec<String> {
    [head.argv("fetch"), strings(args)].concat()
}

#[test]
fn configured_cargo_update_runs_the_hermetic_cargo_on_the_set_manifest() {
    let head = BazelHead::new(
        vec!["--config=dx_build_dev".to_owned()],
        vec![],
        vec!["--output_base=/ob".to_owned()],
    );
    for (set, dir) in [
        (cargo_set("crates", "apps/rs", "crates"), "apps/rs"),
        (cargo_set("root", ".", "crates"), "."),
    ] {
        let planned = plan_configured(
            ws(),
            &set,
            &Selection::Full,
            false,
            false,
            &head,
            &UvClosure::default(),
        )
        .expect("cargo update");
        assert_eq!(
            planned,
            BackendPlan::Run {
                argv: cargo_run(&head, dir, &["update"]),
                env: Vec::new(),
            },
            "{}",
            set.name
        );
        let BackendPlan::Run { argv, .. } = planned else {
            panic!("cargo update runs bazel");
        };
        assert!(runs_bazel(&argv));
        let verb = argv.iter().position(|arg| arg == "run").expect("verb");
        assert!(
            argv.iter().position(|arg| arg == "--output_base=/ob") < Some(verb),
            "{argv:?}"
        );
    }
}

#[test]
fn configured_cargo_update_names_the_consumer_rules_dx_repo() {
    let scratch = dx_test_scratch::scratch("cargo_backend").unwrap();
    let workspace = scratch.path();
    std::fs::write(
        workspace.join("MODULE.bazel"),
        "bazel_dep(name = \"rules_dx\", version = \"0.0.0\", repo_name = \"dx\")\n",
    )
    .expect("module");
    let planned = plan_configured(
        workspace,
        &cargo_set("crates", ".", "crates"),
        &Selection::Full,
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
    .expect("cargo update");
    let BackendPlan::Run { argv, .. } = planned else {
        panic!("cargo update runs bazel");
    };
    assert!(argv.contains(&"@dx//rust:cargo".to_owned()), "{argv:?}");
    assert!(
        !argv.iter().any(|arg| arg.starts_with("@rules_dx//")),
        "{argv:?}"
    );
}

#[test]
fn configured_cargo_check_fetches_the_hub() {
    let set = cargo_set("tools", "tools/rs", "tool_crates");
    for frozen in [false, true] {
        assert_eq!(
            check_configured(
                ws(),
                &set,
                &Selection::Full,
                false,
                frozen,
                &no_head(),
                &UvClosure::default()
            )
            .expect("cargo check"),
            CheckPlan::Run {
                argv: cargo_fetch(&no_head(), &["--repo=@tool_crates"]),
                env: Vec::new(),
            },
            "frozen {frozen}"
        );
    }
    assert_eq!(
        check_configured(
            ws(),
            &set,
            &Selection::Full,
            true,
            false,
            &no_head(),
            &UvClosure::default()
        )
        .expect("cargo offline check"),
        CheckPlan::Run {
            argv: cargo_fetch(
                &no_head(),
                &["--repository_disable_download", "--repo=@tool_crates"]
            ),
            env: Vec::new(),
        }
    );
}

#[test]
fn configured_cargo_refuses_offline_frozen_and_package_updates() {
    let set = cargo_set("crates", "apps/rs", "crates");
    for (offline, frozen, want) in [
        (
            true,
            false,
            BackendError::OfflineRequired {
                set: "crates".to_owned(),
            },
        ),
        (
            false,
            true,
            BackendError::FrozenLocked {
                set: "crates".to_owned(),
            },
        ),
    ] {
        assert_eq!(
            plan_configured(
                ws(),
                &set,
                &Selection::Full,
                offline,
                frozen,
                &no_head(),
                &UvClosure::default()
            ),
            Err(want)
        );
    }
    let packages = Selection::Packages(vec!["serde".to_owned()]);
    for (offline, frozen, want) in [
        (
            true,
            false,
            BackendError::OfflineRequired {
                set: "crates".to_owned(),
            },
        ),
        (
            false,
            true,
            BackendError::FrozenLocked {
                set: "crates".to_owned(),
            },
        ),
    ] {
        assert_eq!(
            plan_configured(
                ws(),
                &set,
                &packages,
                offline,
                frozen,
                &no_head(),
                &UvClosure::default()
            ),
            Err(want)
        );
    }
    assert_eq!(
        check_configured(
            ws(),
            &set,
            &packages,
            false,
            false,
            &no_head(),
            &UvClosure::default()
        ),
        Err(BackendError::Unsupported {
            set: "crates".to_owned(),
            reason: CARGO_CHECK_SELECTIVE,
        })
    );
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

fn go_set() -> ResolvedSet {
    ResolvedSet {
        name: "gomods".to_owned(),
        ecosystem: Ecosystem::Go,
        dir: "third_party/go".to_owned(),
        manifests: vec!["third_party/go/go.mod".to_owned()],
        locks: vec!["third_party/go/go.sum".to_owned()],
        repository: None,
    }
}

#[test]
fn configured_go_stages_go_mod_download_with_forced_env() {
    let head = BazelHead::new(
        vec!["--config=dx_build_dev".to_owned()],
        vec!["--@rules_dx//config:x=true".to_owned()],
        vec!["--output_base=/ob".to_owned()],
    );
    let set = go_set();
    let expected = StagedRun {
        tool: StagedTool::GoModDownload,
        argv_head: [
            head.clone().with_settings(Vec::new()).argv("run"),
            strings(&["@rules_dx//go/private/tools:go", "--"]),
        ]
        .concat(),
        env: Vec::new(),
        inputs: vec![
            "third_party/go/go.mod".to_owned(),
            "third_party/go/go.sum".to_owned(),
        ],
        outputs: vec!["third_party/go/go.sum".to_owned()],
    };
    let closure = UvClosure::default();
    assert_eq!(
        plan_configured(ws(), &set, &Selection::Full, false, false, &head, &closure),
        Ok(BackendPlan::Staged(expected.clone()))
    );
    for frozen in [false, true] {
        assert_eq!(
            check_configured(ws(), &set, &Selection::Full, false, frozen, &head, &closure),
            Ok(CheckPlan::Staged(expected.clone()))
        );
    }
    assert_eq!(
        plan_configured(ws(), &set, &Selection::Full, false, true, &head, &closure),
        Err(BackendError::FrozenLocked {
            set: "gomods".to_owned()
        })
    );
    let scratch = Path::new("/scratch/1");
    let argv = expected.argv(scratch).expect("hub");
    assert_eq!(
        argv[expected.argv_head.len()..],
        strings(&["-C", &scratch_arg("out"), "mod", "download", "all"])
    );
    assert_eq!(
        expected.env(scratch),
        vec![
            ("GOENV".to_owned(), "off".to_owned()),
            ("GOWORK".to_owned(), "off".to_owned()),
            ("GOTOOLCHAIN".to_owned(), "local".to_owned()),
            ("GOFLAGS".to_owned(), "-modcacherw".to_owned()),
            ("GOMODCACHE".to_owned(), scratch_arg("gomodcache")),
            ("GOPATH".to_owned(), scratch_arg("gopath")),
            ("GOCACHE".to_owned(), scratch_arg("gocache")),
        ]
    );
    assert_eq!(expected.inputs_dir(scratch), scratch.join("out"));
    assert_eq!(expected.tool_name(), "go");
}

fn hex_set() -> ResolvedSet {
    ResolvedSet {
        name: "deps".to_owned(),
        ecosystem: Ecosystem::Hex,
        dir: "third_party/elixir".to_owned(),
        manifests: vec!["third_party/elixir/mix.exs".to_owned()],
        locks: vec!["third_party/elixir/hex.lock.json".to_owned()],
        repository: None,
    }
}

fn rebar_set() -> ResolvedSet {
    ResolvedSet {
        name: "erl".to_owned(),
        ecosystem: Ecosystem::Hex,
        dir: "third_party/erlang".to_owned(),
        manifests: vec!["third_party/erlang/rebar.config".to_owned()],
        locks: vec!["third_party/erlang/rebar.lock".to_owned()],
        repository: None,
    }
}

#[test]
fn rebar_check_stages_lock_and_update_names_the_packages() {
    let head = no_head();
    let closure = UvClosure::default();
    let set = rebar_set();
    let Ok(CheckPlan::Staged(check)) =
        check_configured(ws(), &set, &Selection::Full, false, true, &head, &closure)
    else {
        panic!("staged check");
    };
    let scratch = Path::new("/scratch/1");
    let argv = check.argv(scratch).expect("hub");
    let under = format!("--run_under=cd '{}' &&", scratch_arg("out"));
    let target = argv
        .iter()
        .position(|arg| *arg == under)
        .expect("run_under");
    assert_eq!(
        argv[target + 1..],
        strings(&["@rules_dx//erlang/private/tools:rebar3", "--", "lock"])
    );
    assert_eq!(check.outputs, ["third_party/erlang/rebar.lock"]);
    assert_eq!(
        check.inputs,
        [
            "third_party/erlang/rebar.config",
            "third_party/erlang/rebar.lock"
        ]
    );
    let env = check.env(scratch);
    for name in [
        "REBAR_CACHE_DIR",
        "REBAR_GLOBAL_CONFIG_DIR",
        "REBAR_BASE_DIR",
        "HEX_HOME",
    ] {
        assert!(
            env.iter().any(|entry| {
                let (key, value) = (&entry.0, &entry.1);
                key == name && Path::new(value).starts_with(scratch)
            }),
            "{name}"
        );
    }
    assert_eq!(check.tool_name(), "rebar3");

    let packages = Selection::Packages(vec!["cowboy".to_owned(), "ranch".to_owned()]);
    let Ok(BackendPlan::Staged(update)) =
        plan_configured(ws(), &set, &packages, false, false, &head, &closure)
    else {
        panic!("staged update");
    };
    assert_eq!(
        update.argv_head[update.argv_head.len() - 3..],
        strings(&["--", "upgrade", "cowboy,ranch"])
    );
    let Ok(BackendPlan::Staged(all)) =
        plan_configured(ws(), &set, &Selection::Full, false, false, &head, &closure)
    else {
        panic!("staged full update");
    };
    assert_eq!(
        all.argv_head[all.argv_head.len() - 2..],
        strings(&["upgrade", "--all"])
    );
    assert_eq!(
        plan_configured(ws(), &set, &Selection::Full, true, false, &head, &closure),
        Err(BackendError::OfflineRequired {
            set: "erl".to_owned()
        })
    );
    assert_eq!(
        plan_configured(ws(), &set, &Selection::Full, false, true, &head, &closure),
        Err(BackendError::FrozenLocked {
            set: "erl".to_owned()
        })
    );
    assert!(matches!(
        check_configured(
            ws(),
            &set,
            &Selection::Packages(vec!["cowboy".to_owned()]),
            false,
            false,
            &head,
            &closure
        ),
        Err(BackendError::Unsupported { .. })
    ));
}

#[test]
fn hex_check_stages_deps_get_and_update_names_the_packages() {
    let head = no_head();
    let closure = UvClosure::default();
    let set = hex_set();
    let Ok(CheckPlan::Staged(check)) =
        check_configured(ws(), &set, &Selection::Full, false, true, &head, &closure)
    else {
        panic!("staged check");
    };
    let scratch = Path::new("/scratch/1");
    let argv = check.argv(scratch).expect("hub");
    let under = format!("--run_under=cd '{}' &&", scratch_arg("out"));
    let target = argv
        .iter()
        .position(|arg| *arg == under)
        .expect("run_under");
    assert_eq!(
        argv[target + 1..],
        strings(&["@rules_dx//elixir/private/tools:mix", "--", "deps.get"])
    );
    assert_eq!(check.outputs, ["third_party/elixir/hex.lock.json"]);
    assert_eq!(
        check.inputs,
        [
            "third_party/elixir/mix.exs",
            "third_party/elixir/hex.lock.json"
        ]
    );
    let env = check.env(scratch);
    assert!(env.contains(&("MIX_HOME".to_owned(), scratch_arg("mix_home"))));
    assert!(env.contains(&("HEX_HOME".to_owned(), scratch_arg("hex_home"))));
    assert_eq!(check.tool_name(), "mix");

    let packages = Selection::Packages(vec!["jason".to_owned(), "plug".to_owned()]);
    let Ok(BackendPlan::Staged(update)) =
        plan_configured(ws(), &set, &packages, false, false, &head, &closure)
    else {
        panic!("staged update");
    };
    let argv_2 = update.argv(scratch).expect("hub");
    assert_eq!(
        argv_2[argv_2.len() - 4..],
        strings(&["--", "deps.update", "jason", "plug"])
    );
    let Ok(BackendPlan::Staged(all)) =
        plan_configured(ws(), &set, &Selection::Full, false, false, &head, &closure)
    else {
        panic!("staged full update");
    };
    assert_eq!(
        all.argv_head[all.argv_head.len() - 2..],
        strings(&["deps.update", "--all"])
    );
}

#[test]
fn hex_refuses_offline_frozen_and_checks_with_packages() {
    let set = hex_set();
    let head = no_head();
    let closure = UvClosure::default();
    let offline = BackendError::OfflineRequired {
        set: "deps".to_owned(),
    };
    assert_eq!(
        check_configured(ws(), &set, &Selection::Full, true, false, &head, &closure),
        Err(offline.clone())
    );
    assert_eq!(
        plan_configured(ws(), &set, &Selection::Full, true, false, &head, &closure),
        Err(offline)
    );
    assert_eq!(
        plan_configured(ws(), &set, &Selection::Full, false, true, &head, &closure),
        Err(BackendError::FrozenLocked {
            set: "deps".to_owned()
        })
    );
    let packages = Selection::Packages(vec!["jason".to_owned()]);
    assert!(matches!(
        check_configured(ws(), &set, &packages, false, false, &head, &closure),
        Err(BackendError::Unsupported { .. })
    ));
}

#[test]
fn configured_go_requires_network_and_refuses_packages() {
    let set = go_set();
    let head = no_head();
    let closure = UvClosure::default();
    for frozen in [false, true] {
        assert_eq!(
            check_configured(ws(), &set, &Selection::Full, true, frozen, &head, &closure),
            Err(BackendError::OfflineRequired {
                set: "gomods".to_owned()
            })
        );
    }
    assert_eq!(
        plan_configured(ws(), &set, &Selection::Full, true, false, &head, &closure),
        Err(BackendError::OfflineRequired {
            set: "gomods".to_owned()
        })
    );
    let packages = Selection::Packages(vec!["github.com/google/go-cmp".to_owned()]);
    let want = BackendError::Unsupported {
        set: "gomods".to_owned(),
        reason: go_whole_graph().expect("hub"),
    };
    assert_eq!(
        plan_configured(ws(), &set, &packages, false, false, &head, &closure),
        Err(want.clone())
    );
    assert_eq!(
        check_configured(ws(), &set, &packages, false, false, &head, &closure),
        Err(want)
    );
}

#[test]
fn go_host_env_that_redirects_or_weakens_fetching_is_refused() {
    let set = go_set();
    for key in GO_HOST_ENV {
        let refusal = host_env_refusal(&set, true, &|name| name == key);
        assert_eq!(
            refusal,
            Some(BackendError::Unsupported {
                set: "gomods".to_owned(),
                reason: GO_HOST_ENV_REASON,
            }),
            "{key}"
        );
    }
    assert_eq!(host_env_refusal(&set, false, &|_| false), None);
    assert_eq!(
        host_env_refusal(&set, false, &|name| name == "GOFLAGS"),
        None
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

fn maven_set(name: &str, repository: &str) -> ResolvedSet {
    ResolvedSet {
        name: name.to_owned(),
        ecosystem: Ecosystem::Maven,
        dir: ".".to_owned(),
        manifests: vec!["MODULE.bazel".to_owned()],
        locks: vec![format!("{repository}_install.json")],
        repository: Some(repository.to_owned()),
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
    }
}

fn catalog_workspace(lock: &str) -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::scratch("maven_catalog").unwrap();
    dx_test_scratch::write(dir.path(), "jvm/libs.versions.toml", "[libraries]\n").unwrap();
    dx_test_scratch::write(dir.path(), "jvm/maven_install.json", lock).unwrap();
    dir
}

#[test]
fn dx_written_maven_set_runs_the_lock_step() {
    let dir = catalog_workspace("{\n  \"__DX_INPUTS_SHA256\": \"x\"\n}\n");
    let jvm = dir.path().join("jvm").display().to_string();
    let run = |request: &Selection| {
        plan_configured(
            dir.path(),
            &catalog_set(),
            request,
            false,
            false,
            &no_head(),
            &UvClosure::default(),
        )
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
    }) = check_configured(
        dir.path(),
        &catalog_set(),
        &Selection::Full,
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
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
    let plan = plan_configured(
        dir.path(),
        &catalog_set(),
        &Selection::Full,
        false,
        false,
        &no_head(),
        &UvClosure::default(),
    )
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
    let plan = plan_configured(
        ws(),
        &set,
        &Selection::Full,
        false,
        false,
        &head,
        &UvClosure::default(),
    )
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
            check_configured(
                ws(),
                &set,
                &Selection::Full,
                offline,
                false,
                &no_head(),
                &UvClosure::default()
            )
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
            plan_configured(
                ws(),
                &set,
                &Selection::Full,
                offline,
                frozen,
                &no_head(),
                &UvClosure::default()
            ),
            Err(want)
        );
    }
    let packages = Selection::Packages(vec!["com.google.guava:guava".to_owned()]);
    let unsupported = Err(BackendError::Unsupported {
        set: "jvm".to_owned(),
        reason: MAVEN_ONE_PACKAGE,
    });
    assert_eq!(
        plan_configured(
            ws(),
            &set,
            &packages,
            false,
            false,
            &no_head(),
            &UvClosure::default()
        ),
        unsupported
    );
    assert_eq!(
        check_configured(
            ws(),
            &set,
            &packages,
            false,
            false,
            &no_head(),
            &UvClosure::default()
        ),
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

#[test]
fn configured_cargo_package_update_names_each_crate() {
    let set = cargo_set("crates", "apps/rs", "crates");
    assert_eq!(
        plan_configured(
            ws(),
            &set,
            &Selection::Packages(vec!["serde".to_owned(), "full".to_owned()]),
            false,
            false,
            &no_head(),
            &UvClosure::default()
        )
        .expect("cargo package plan"),
        BackendPlan::Run {
            argv: cargo_run(
                &no_head(),
                "apps/rs",
                &["update", "-p", "serde", "-p", "full"]
            ),
            env: Vec::new(),
        }
    );
}

#[test]
fn every_ecosystem_row_has_a_backend() {
    for ecosystem in Ecosystem::ALL {
        let module = ecosystem.plan_backend();
        let expected = ecosystem.name();
        let resolver = dx_families::hub(ecosystem.name()).is_some_and(|hub| hub.resolver.is_some());
        assert!(
            module == expected || (module == "resolver" && resolver),
            "{} dispatches to {module}",
            ecosystem.name()
        );
    }
}
