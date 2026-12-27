use std::fs;
use std::path::Path;
use std::process::Command;

use dx_testing::{env_rlocation, stub_tool};

const DIRECTORY: &str = r"it's a\profile";

fn run_wrapper(scratch: &Path, test_tmpdir: &str, record: &str) -> String {
    let outputs = scratch.join(DIRECTORY);
    fs::create_dir_all(&outputs).expect("create the outputs directory");
    let geckodriver = stub_tool(scratch, "append-1");

    let run = Command::new(env_rlocation("DX_WASM_WRAPPER"))
        .env("BROWSER", outputs.join("firefox"))
        .env("BROWSER_TYPE", "firefox")
        .env("TEST_TMPDIR", test_tmpdir)
        .env("TEST_UNDECLARED_OUTPUTS_DIR", &outputs)
        .env("TEST_WASM_BINARY", env_rlocation("DX_WASM"))
        .env("WASM_BINDGEN_TEST_RUNNER", env_rlocation("DX_WASM_RUNNER"))
        .env("WASM_BINDGEN_USE_BROWSER", "1")
        .env("WEBDRIVER", &geckodriver)
        .env("WEBDRIVER_ARGS", "")
        .env("WEBDRIVER_JSON", env_rlocation("DX_WEBDRIVER_JSON"))
        .output()
        .expect("run the browser test wrapper");

    fs::read_to_string(scratch.join(record))
        .unwrap_or_else(|error| panic!("geckodriver did not run: {error}: {run:?}"))
}

#[test]
fn geckodriver_gets_every_path_unchanged() {
    let scratch = tempfile::tempdir().expect("create a scratch directory");
    let outputs = scratch.path().join(DIRECTORY);
    let test_tmpdir = scratch.path().display().to_string();

    let args = run_wrapper(scratch.path(), &test_tmpdir, "args.txt");

    for want in [
        format!("--profile-root={}", outputs.join("profile_root").display()),
        format!("--binary={}", outputs.join("firefox").display()),
    ] {
        assert!(args.lines().any(|arg| arg == want), "no {want} in {args}");
    }
}

#[test]
fn firefox_gets_a_home_it_accepts() {
    let scratch = tempfile::tempdir().expect("create a scratch directory");
    let mut test_tmpdir = scratch.path().display().to_string();
    if cfg!(windows) {
        test_tmpdir = test_tmpdir.replace('\\', "/");
    }

    let vars = run_wrapper(scratch.path(), &test_tmpdir, "env.txt");

    for name in ["CFFIXED_USER_HOME", "USERPROFILE"] {
        let home = vars
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .unwrap_or_else(|| panic!("geckodriver got no {name}"));
        assert_eq!(Path::new(home), scratch.path(), "{name}");
        assert!(!cfg!(windows) || !home.contains('/'), "{name}={home}");
    }
}
