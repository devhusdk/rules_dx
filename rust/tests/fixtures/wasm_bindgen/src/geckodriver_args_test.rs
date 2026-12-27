use std::fs;
use std::process::Command;

use dx_testing::{env_rlocation, stub_tool};

const DIRECTORY: &str = r"it's a\profile";

#[test]
fn geckodriver_gets_every_path_unchanged() {
    let scratch = tempfile::tempdir().expect("create a scratch directory");
    let outputs = scratch.path().join(DIRECTORY);
    fs::create_dir_all(&outputs).expect("create the outputs directory");
    let geckodriver = stub_tool(scratch.path(), "append-1");
    let firefox = outputs.join("firefox");

    let run = Command::new(env_rlocation("DX_WASM_WRAPPER"))
        .env("BROWSER", &firefox)
        .env("BROWSER_TYPE", "firefox")
        .env("TEST_TMPDIR", scratch.path())
        .env("TEST_UNDECLARED_OUTPUTS_DIR", &outputs)
        .env("TEST_WASM_BINARY", env_rlocation("DX_WASM"))
        .env("WASM_BINDGEN_TEST_RUNNER", env_rlocation("DX_WASM_RUNNER"))
        .env("WASM_BINDGEN_USE_BROWSER", "1")
        .env("WEBDRIVER", &geckodriver)
        .env("WEBDRIVER_ARGS", "")
        .env("WEBDRIVER_JSON", env_rlocation("DX_WEBDRIVER_JSON"))
        .output()
        .expect("run the browser test wrapper");

    let args = fs::read_to_string(scratch.path().join("args.txt"))
        .unwrap_or_else(|error| panic!("geckodriver did not run: {error}: {run:?}"));
    for want in [
        format!("--profile-root={}", outputs.join("profile_root").display()),
        format!("--binary={}", firefox.display()),
    ] {
        assert!(args.lines().any(|arg| arg == want), "no {want} in {args}");
    }
}
