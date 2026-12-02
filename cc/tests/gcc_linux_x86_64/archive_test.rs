#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
use dx_deploy_tools::{archive_extract, archive_listing};
use dx_testing::env_file;
use dx_testing_image::fatbin::needed_libraries;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

#[test]
fn gcc_archive_runs_on_a_clean_environment_without_toolchain_files() {
    let archive = env_file("ARCHIVE");
    let mut names: Vec<String> = archive_listing(&archive)
        .expect("list archive")
        .into_iter()
        .map(|(name, _, _)| name)
        .collect();
    names.sort();
    assert_eq!(names, ["IDENTITY.txt", "NOTICE", "hello_gcc"]);

    let guard = dx_test_scratch::scratch("gcc-archive").unwrap();
    let scratch = guard.path();
    let dir = scratch.join("out");
    archive_extract(&archive, &dir).expect("extract archive");

    let identity = std::fs::read_to_string(dir.join("IDENTITY.txt")).expect("IDENTITY");
    assert!(
        identity
            .lines()
            .any(|line| line.starts_with("runtime: gcc_linux_glibc ")
                && line.ends_with(" os_supplied")),
        "IDENTITY: {identity}"
    );

    let app = dir.join("hello_gcc");
    let meta = std::fs::symlink_metadata(&app).expect("stat app");
    assert!(meta.file_type().is_file(), "app is not a regular file");
    assert_eq!(meta.permissions().mode() & 0o777, 0o755);
    assert!(meta.len() > 1000, "app is {} bytes", meta.len());

    let needed =
        needed_libraries(&std::fs::read(&app).expect("read app")).expect("needed libraries");
    for bad in ["libstdc++", "libgcc_s", "dx_gcc"] {
        assert!(
            !needed.iter().any(|lib| lib.contains(bad)),
            "app needs {bad:?}: {needed:?}"
        );
    }

    let out = Command::new(&app)
        .env_clear()
        .current_dir(scratch)
        .output()
        .expect("run app");
    assert!(out.status.success(), "app failed: {out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hello from c");
}
