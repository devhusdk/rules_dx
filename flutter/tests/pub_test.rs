use dx_testing::CommandExt as _;
use std::process::Command;

use dx_test_scratch::{read_file, tempdir, write_file};
use dx_testing::env_file;
use dx_testing::exit_codes::stderr;
use yaml_serde::Value;

const PUBSPEC: &str =
    "name: app\nenvironment:\n  sdk: ^3.0.0\ndependencies:\n  sky_engine:\n    sdk: flutter\n";

#[test]
fn pub_get_locks_a_package_of_the_flutter_sdk() {
    let scratch = tempdir("flutter-pub");
    let root = scratch.path();
    write_file(root, "app/pubspec.yaml", PUBSPEC);
    let run = Command::new(env_file("FLUTTER_PUB"))
        .args(["get", "--offline"])
        .env("BUILD_WORKSPACE_DIRECTORY", root.join("app"))
        .env("HOME", root)
        .env("PUB_CACHE", root.join("cache"))
        .run_output()
        .expect("run pub");
    assert!(run.status.success(), "{}", stderr(&run));
    let lock: Value = yaml_serde::from_str(&read_file(root, "app/pubspec.lock")).expect("a lock");
    assert_eq!(lock["packages"]["sky_engine"]["source"], "sdk");
    assert_eq!(lock["packages"]["sky_engine"]["description"], "flutter");
}
