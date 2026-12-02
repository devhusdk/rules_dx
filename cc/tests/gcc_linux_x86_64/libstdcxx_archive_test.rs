#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
use dx_deploy_tools::{archive_extract, archive_listing};
use dx_testing::env_file;
use dx_testing_image::fatbin::needed_libraries;
use std::process::Command;

#[test]
fn dynamic_libstdcxx_app_ships_its_runtime_and_runs_from_the_archive() {
    let archive = env_file("ARCHIVE");
    let mut names: Vec<String> = archive_listing(&archive)
        .expect("list archive")
        .into_iter()
        .map(|(name, _, _)| name)
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "IDENTITY.txt",
            "NOTICE",
            "hello_cxx_gcc",
            "libgcc_s.so.1",
            "libstdc++.so.6",
            "notices/gcc_linux_libstdcxx",
        ]
    );

    let guard = dx_test_scratch::scratch("gcc-libstdcxx-archive").unwrap();
    let scratch = guard.path();
    let dir = scratch.join("out");
    archive_extract(&archive, &dir).expect("extract archive");

    let identity = std::fs::read_to_string(dir.join("IDENTITY.txt")).expect("IDENTITY");
    for (prefix, suffix) in [
        ("runtime: gcc_linux_glibc ", " os_supplied"),
        ("runtime: gcc_linux_libstdcxx ", " app_local"),
    ] {
        assert!(
            identity
                .lines()
                .any(|line| line.starts_with(prefix) && line.ends_with(suffix)),
            "IDENTITY: {identity}"
        );
    }

    let app = dir.join("hello_cxx_gcc");
    let needed =
        needed_libraries(&std::fs::read(&app).expect("read app")).expect("needed libraries");
    for lib in ["libstdc++.so.6", "libgcc_s.so.1"] {
        assert!(
            needed.iter().any(|name| name == lib),
            "app does not need {lib}: {needed:?}"
        );
        assert!(dir.join(lib).is_file(), "{lib} is not in the archive");
    }

    let out = Command::new(&app)
        .env_clear()
        .current_dir(scratch)
        .output()
        .expect("run app");
    assert!(out.status.success(), "app failed: {out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "hello from c++"
    );
}
