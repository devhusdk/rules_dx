#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
use dx_deploy_tools::{archive_extract, archive_listing};
use dx_testing::env_file;
use dx_testing_image::fatbin::{library_search_paths, needed_libraries};
use std::process::Command;

fn identity_runtimes(identity: &str) -> Vec<Vec<&str>> {
    identity
        .lines()
        .filter_map(|line| line.strip_prefix("runtime:"))
        .map(|rest| rest.split_whitespace().collect())
        .collect()
}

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
    let runtimes = identity_runtimes(&identity);
    for (name, provenance) in [
        ("gcc_linux_glibc", "os_supplied"),
        ("gcc_linux_libstdcxx", "app_local"),
    ] {
        assert!(
            runtimes.iter().any(|f| f[0] == name && f[2] == provenance),
            "IDENTITY: {identity}"
        );
    }

    let app = dir.join("hello_cxx_gcc");
    let bytes = std::fs::read(&app).expect("read app");
    let needed = needed_libraries(&bytes).expect("needed libraries");
    for lib in ["libstdc++.so.6", "libgcc_s.so.1"] {
        assert!(
            needed.iter().any(|name| name == lib),
            "app does not need {lib}: {needed:?}"
        );
        assert!(dir.join(lib).is_file(), "{lib} is not in the archive");
    }
    let search = library_search_paths(&bytes).expect("library search paths");
    assert!(
        search.iter().any(|path| path == "$ORIGIN"),
        "app does not load from its own directory: {search:?}"
    );
    assert!(
        !search.iter().any(|path| path.contains("dx_gcc")),
        "app searches the toolchain: {search:?}"
    );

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
