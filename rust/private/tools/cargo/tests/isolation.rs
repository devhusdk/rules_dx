//! The cargo wrapper ignores host cargo config and writes the same lock every run.

use dx_testing::CommandExt as _;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn wrapper() -> PathBuf {
    let key = env::var("DX_CARGO_WRAPPER").expect("DX_CARGO_WRAPPER");
    runfiles::Runfiles::create()
        .expect("runfiles")
        .rlocation(&key)
        .filter(|path| path.exists())
        .unwrap_or_else(|| panic!("{key} is not in the runfiles"))
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

fn workspace(root: &Path) -> PathBuf {
    let dir = root.join("ws");
    write(
        &dir.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
    );
    write(
        &dir.join("crates/app/Cargo.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nshared = { path = \"../shared\" }\n",
    );
    write(&dir.join("crates/app/src/lib.rs"), "");
    write(
        &dir.join("crates/shared/Cargo.toml"),
        "[package]\nname = \"shared\"\nversion = \"0.2.0\"\nedition = \"2024\"\n",
    );
    write(&dir.join("crates/shared/src/lib.rs"), "");
    dir
}

/// Runs `generate-lockfile` under a host whose cargo config and rustc would break or change it.
fn lock(dir: &Path, host: &Path) -> String {
    let lock = dir.join("Cargo.lock");
    if lock.exists() {
        fs::remove_file(&lock).expect("rm lock");
    }
    let manifest = dir.join("Cargo.toml");
    let output = Command::new(wrapper())
        .args(["generate-lockfile", "--manifest-path"])
        .arg(&manifest)
        .env("BUILD_WORKING_DIRECTORY", dir)
        .env("HOME", host)
        .env("CARGO_HOME", host.join(".cargo"))
        .env("CARGO_REGISTRIES_CRATES_IO_PROTOCOL", "not-a-protocol")
        .env("CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS", "not-a-mode")
        .env("RUSTC", host.join("no-rustc"))
        .env("RUSTC_WRAPPER", host.join("no-wrapper"))
        .run_output()
        .expect("run the wrapper");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    fs::read_to_string(lock).expect("Cargo.lock")
}

#[test]
fn host_cargo_config_does_not_reach_the_lock_and_the_lock_is_stable() {
    let root = PathBuf::from(env::var("TEST_TMPDIR").expect("TEST_TMPDIR"));
    let host = root.join("host");
    write(&host.join(".cargo/config.toml"), "this is not toml\n");
    let dir = workspace(&root);
    let first = lock(&dir, &host);
    assert!(first.contains("name = \"app\""), "{first}");
    assert!(first.contains("name = \"shared\""), "{first}");
    assert_eq!(lock(&dir, &host), first);
}
