use super::{dir_arg, no_head, ws};
use crate::backend::{
    BackendError, BackendPlan, CheckPlan, Request, UvClosure, check_configured, plan_configured,
    strings,
};
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, Selection};
use std::fs;
use std::path::Path;

const FLUTTER_PUBSPEC: &str = "dependencies:\n  flutter:\n    sdk: flutter\n";

fn swift_set() -> ResolvedSet {
    ResolvedSet {
        name: "swift".to_owned(),
        ecosystem: Ecosystem::SwiftPm,
        dir: "app".to_owned(),
        manifests: vec!["app/Package.swift".to_owned()],
        locks: vec!["app/Package.resolved".to_owned()],
        repository: None,
        unread: None,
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
        unread: None,
    }
}

fn swift_update(packages: &[&str], offline: bool) -> Result<BackendPlan, BackendError> {
    plan_configured(&Request {
        workspace: ws(),
        set: &swift_set(),
        selection: &Selection::Packages(strings(packages)),
        offline,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
}

#[test]
fn swift_check_resolves_in_a_copy_and_compares() {
    let plan = check_configured(&Request {
        workspace: ws(),
        set: &swift_set(),
        selection: &Selection::Full,
        offline: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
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
        let _unused = check_configured(&Request {
            workspace: ws(),
            set: &swift_set(),
            selection: &request,
            offline,
            head: &no_head(),
            closure: &UvClosure::default(),
        })
        .unwrap_err();
    }
}

#[test]
fn swift_update_names_identities_and_refuses_offline() {
    let Ok(BackendPlan::Sequence(runs)) = swift_update(&["github.com/vapor/Vapor"], false) else {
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
        swift_update(&["a"], true),
        Err(BackendError::OfflineRequired { .. })
    ));
}

#[cfg(unix)]
#[test]
fn a_swift_run_copies_only_a_state_file_that_swift_wrote() {
    use std::process::Command;
    for (writes, apply, want_code, want) in [
        ("true", true, 0i32, None),
        ("true", false, 0i32, None),
        ("echo pins > Package.resolved", true, 0i32, Some("pins\n")),
        ("echo pins > Package.resolved", false, 1i32, None),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-swift-state-");
        fs::create_dir_all(scratch.path().join("app")).expect("app");
        let argv = crate::backend::swift_argv(
            scratch.path(),
            &swift_set(),
            &no_head(),
            apply,
            &strings(&["package", "resolve"]),
        )
        .expect("argv");
        let under = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--run_under="))
            .expect("run_under");
        let status = Command::new("sh")
            .arg("-c")
            .arg(format!("{under} sh -c '{writes}'"))
            .status()
            .expect("sh");
        assert_eq!(status.code(), Some(want_code), "{writes} {apply}");
        let state = fs::read_to_string(scratch.path().join("app/Package.resolved")).ok();
        assert_eq!(state.as_deref(), want, "{writes} {apply}");
    }
}

#[test]
fn a_swift_run_whose_folder_cannot_be_copied_does_not_start_swift() {
    use std::process::Command;
    let scratch = dx_test_scratch::tempdir("dx-swift-copy-");
    let argv = crate::backend::swift_argv(
        scratch.path(),
        &swift_set(),
        &no_head(),
        true,
        &strings(&["package", "resolve"]),
    )
    .expect("argv");
    let under = argv
        .iter()
        .find_map(|arg| arg.strip_prefix("--run_under="))
        .expect("run_under");
    let ran = scratch.path().join("ran");
    let status = Command::new("sh")
        .arg("-c")
        .arg(format!("{under} touch '{}'", ran.display()))
        .status()
        .expect("sh");
    assert_eq!(status.code(), Some(1));
    assert!(!ran.exists());
}

#[test]
fn a_local_swift_package_outside_the_copied_folder_is_refused() {
    for (path, refused) in [
        ("../Shared", true),
        ("Vendor/../../Shared", true),
        ("Vendor/../Shared", false),
        ("/opt/Shared", false),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-swift-local-");
        let manifest = format!(
            "let package = Package(\n    name: \"app\",\n    dependencies: [.package(path: \"{path}\")]\n)\n"
        );
        dx_test_scratch::write(scratch.path(), "app/Package.swift", &manifest).expect("manifest");
        let planned = crate::backend::swift_argv(
            scratch.path(),
            &swift_set(),
            &no_head(),
            true,
            &strings(&["package", "resolve"]),
        );
        assert_eq!(
            matches!(planned, Err(crate::backend::BackendError::OutsidePath { .. })),
            refused,
            "{path}: {planned:?}"
        );
    }
}

fn opam_tail(selection: &Selection) -> String {
    let plan = plan_configured(&Request {
        workspace: ws(),
        set: &opam_set(),
        selection,
        offline: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    });
    let BackendPlan::Run { argv, .. } = plan.expect("plan") else {
        panic!("expected a run");
    };
    let start = argv.iter().position(|arg| arg == "run").expect("run");
    argv[start..].join(" ")
}

#[test]
fn opam_update_runs_the_lock_step_with_upgrade() {
    let lock = format!(
        "run @rules_dx//ocaml/private/tools/lock -- --dir {}",
        dir_arg("app")
    );
    assert_eq!(
        opam_tail(&Selection::Packages(strings(&["astring"]))),
        format!("{lock} --upgrade astring")
    );
    assert_eq!(opam_tail(&Selection::Full), format!("{lock} --upgrade-all"));
}

fn pub_set() -> ResolvedSet {
    ResolvedSet {
        name: "dart_deps".to_owned(),
        ecosystem: Ecosystem::Pub,
        dir: "app".to_owned(),
        manifests: vec!["app/pubspec.yaml".to_owned()],
        locks: vec!["app/pubspec.lock".to_owned()],
        repository: None,
        unread: None,
    }
}

fn pub_workspace(pubspec: &str) -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::tempdir("pub_backend");
    dx_test_scratch::write(dir.path(), "app/pubspec.yaml", pubspec).unwrap();
    dir
}

fn pub_plan(
    workspace: &Path,
    request: &Selection,
    offline: bool,
) -> Result<BackendPlan, BackendError> {
    plan_configured(&Request {
        workspace,
        set: &pub_set(),
        selection: request,
        offline,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
}

#[test]
fn pub_update_runs_the_lock_step_with_upgrade() {
    let dir = pub_workspace("name: app\n");
    let app = dir.path().join("app").display().to_string();
    let BackendPlan::Run { argv, .. } = pub_plan(
        dir.path(),
        &Selection::Packages(vec!["http".to_owned(), "path".to_owned()]),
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
    } = pub_plan(dir.path(), &Selection::Full, false).expect("plan")
    else {
        panic!("expected a run");
    };
    assert_eq!(
        plan_argv[plan_argv.len() - 6..].join(" "),
        format!("run @rules_dx//dart/private/tools/lock -- --dir {app} --upgrade-all")
    );
}

#[test]
fn pub_update_refuses_offline() {
    let dir = pub_workspace("name: app\n");
    assert!(matches!(
        pub_plan(dir.path(), &Selection::Full, true),
        Err(BackendError::OfflineRequired { .. })
    ));
    let flutter = pub_workspace(FLUTTER_PUBSPEC);
    assert!(matches!(
        pub_plan(flutter.path(), &Selection::Full, true),
        Err(BackendError::OfflineRequired { .. })
    ));
}

#[test]
fn a_pubspec_it_cannot_read_fails_the_update_and_the_check() {
    let dir = pub_workspace("");
    fs::write(dir.path().join("app/pubspec.yaml"), b"\xff").expect("bytes");
    let update = pub_plan(dir.path(), &Selection::Full, false).map(|_| ());
    let check = check_configured(&Request {
        workspace: dir.path(),
        set: &pub_set(),
        selection: &Selection::Full,
        offline: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    .map(|_| ());
    for (verb, result) in [("update", update), ("check", check)] {
        let error = result.expect_err(verb);
        assert!(
            error
                .to_string()
                .contains("could not read app/pubspec.yaml"),
            "{verb}: {error}"
        );
    }
}

#[test]
fn flutter_pub_update_runs_the_flutter_pub_target() {
    let dir = pub_workspace(FLUTTER_PUBSPEC);
    let BackendPlan::Run { argv, env } = pub_plan(
        dir.path(),
        &Selection::Packages(vec!["http".to_owned()]),
        false,
    )
    .expect("plan") else {
        panic!("expected a run");
    };
    let position = argv
        .iter()
        .position(|arg| arg == "@rules_dx//flutter:pub")
        .expect("flutter pub target");
    let app = dir.path().join("app").to_string_lossy().into_owned();
    assert_eq!(
        argv[position + 1..],
        ["--", "upgrade", "http", "--directory", app.as_str()]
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
        check_configured(&Request {
            workspace: dir.path(),
            set: &pub_set(),
            selection: &Selection::Full,
            offline,
            head: &no_head(),
            closure: &UvClosure::default(),
        })
    };
    let Ok(CheckPlan::Run { argv, .. }) = check(true) else {
        panic!("expected a run");
    };
    let position = argv
        .iter()
        .position(|arg| arg == "@rules_dx//flutter:pub")
        .expect("flutter pub target");
    let app = dir.path().join("app").to_string_lossy().into_owned();
    assert_eq!(
        argv[position + 1..],
        [
            "--",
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
        check_configured(&Request {
            workspace: dir.path(),
            set: &pub_set(),
            selection: request,
            offline,
            head: &no_head(),
            closure: &UvClosure::default(),
        })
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
