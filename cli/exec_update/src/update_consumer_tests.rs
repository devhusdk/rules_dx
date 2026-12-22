use super::launch_with;
use super::lock_refresh_head;
use crate::staged::Scratch;
use dx_plan::args;
use dx_process::root_lock;
use dx_testing::cli;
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
