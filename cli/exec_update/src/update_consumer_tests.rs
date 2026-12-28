use super::{Outcomes, RunMode, launch_with, lock_refresh_head, run_staged};
use crate::staged::Scratch;
use dx_plan::args;
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, ResolvedTarget, Selection};
use dx_process::root_lock;
use dx_testing::cli;
use dx_update::backend::{Run, StagedRun};
use std::cell::RefCell;
use std::fs;

#[test]
fn scratch_removal_survives_a_read_only_module_cache() {
    let scratch = Scratch::create("readonly").expect("scratch");
    let dir = scratch.0.join("gomodcache/pkg/mod");
    fs::create_dir_all(&dir).expect("dir");
    let file = dir.join("f.go");
    fs::write(&file, "package f\n").expect("file");
    for entry in [&file, &dir] {
        let mut permissions = fs::metadata(entry).expect("entry").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(entry, permissions).expect("read-only");
    }
    dx_test_scratch::obey_permissions();
    let path = scratch.0.clone();
    drop(scratch);
    assert!(!path.exists(), "{path:?}");
}

#[test]
fn lock_refresh_keeps_startup_options_and_drops_the_build_mode_config() {
    let mut invocation = args::parse(&cli::strings(&["update", "--apply"])).expect("parse");
    invocation.bazel_startup_options = vec!["--output_base=/ob".to_owned()];
    let argv = root_lock::argv(&lock_refresh_head(&invocation));
    assert_eq!(argv.first().map(String::as_str), Some("bazel"));
    assert!(argv.contains(&"--output_base=/ob".to_owned()), "{argv:?}");
    assert!(
        !argv.iter().any(|arg| arg.contains("dx_build_dev")),
        "{argv:?}"
    );
}

struct Recording {
    hermetic: RefCell<Vec<Vec<(String, String)>>>,
}

impl dx_process::Runner for Recording {
    fn run(
        &self,
        _argv: &[String],
        _cwd: &std::path::Path,
        _env: &[(&str, &str)],
    ) -> std::io::Result<dx_process::ChildStatus> {
        Ok(dx_process::ChildStatus::exited(0))
    }

    fn run_hermetic(
        &self,
        _argv: &[String],
        _cwd: &std::path::Path,
        env: &[(&str, &str)],
    ) -> std::io::Result<dx_process::ChildStatus> {
        self.hermetic.borrow_mut().push(
            env.iter()
                .map(|&(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
        );
        Ok(dx_process::ChildStatus::exited(0))
    }
}

#[test]
fn the_hermetic_cargo_launch_receives_the_proxy_environment() {
    let runner = Recording {
        hermetic: RefCell::new(Vec::new()),
    };
    let argv = cli::strings(&["/pinned/cargo", "update"]);
    let extra = [("CARGO_HOME".to_owned(), "/home".to_owned())];
    let network = [("HTTPS_PROXY".to_owned(), "http://proxy:3128".to_owned())];
    let status = launch_with(
        &runner,
        std::path::Path::new("/ws"),
        &argv,
        &extra,
        &network,
    )
    .expect("launch");
    assert_eq!(status, dx_process::ChildStatus::exited(0));
    let envs = runner.hermetic.borrow();
    assert_eq!(envs.len(), 1, "{envs:?}");
    assert!(
        envs[0].contains(&("HTTPS_PROXY".to_owned(), "http://proxy:3128".to_owned())),
        "{envs:?}"
    );
    assert!(
        envs[0].contains(&("CARGO_HOME".to_owned(), "/home".to_owned())),
        "{envs:?}"
    );
}

struct RefreshCannotStart;

impl dx_process::Runner for RefreshCannotStart {
    fn run(
        &self,
        argv: &[String],
        _cwd: &std::path::Path,
        _env: &[(&str, &str)],
    ) -> std::io::Result<dx_process::ChildStatus> {
        if argv.first().is_some_and(|program| program == "refresh") {
            return Err(std::io::Error::other("no more processes"));
        }
        Ok(dx_process::ChildStatus::exited(0))
    }
}

#[test]
fn a_staged_refresh_that_cannot_start_is_an_infrastructure_failure() {
    let workspace = dx_test_scratch::tempdir("dx-staged-refresh-");
    dx_test_scratch::write(workspace.path(), "go.mod", "module m\n").expect("go.mod");
    let target = ResolvedTarget {
        request: Selection::Full,
        set: ResolvedSet {
            name: "go".to_owned(),
            ecosystem: Ecosystem::Go,
            dir: ".".to_owned(),
            manifests: vec!["go.mod".to_owned()],
            locks: Vec::new(),
            repository: None,
            unread: None,
        },
    };
    let run = StagedRun {
        added: None,
        argv_head: cli::strings(&["go"]),
        env: Vec::new(),
        inputs: vec!["go.mod".to_owned()],
        outputs: Vec::new(),
        refresh: vec![Run {
            argv: cli::strings(&["refresh"]),
            env: Vec::new(),
        }],
        tool: dx_update::backend::StagedTool::GoModDownload,
    };
    let mut outcomes = Outcomes::default();
    run_staged(
        &mut outcomes,
        &target,
        &run,
        &RefreshCannotStart,
        workspace.path(),
        RunMode::Update,
    );
    let detail = outcomes.details.get("go").expect("detail");
    assert!(detail.infra, "{}", detail.message);
}
