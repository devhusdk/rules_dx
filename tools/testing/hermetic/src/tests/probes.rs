use super::fake_elf;
use crate::constants::{HOME_MARKER, HOME_RC, MACOS_DENIED_MARKER, MISS_MARKER, NETWORK_MARKER};
use crate::manifest::Expect;
use crate::probes::{
    ambient_tools, artifacts, built_query, capture, copy_latest_profile, leak_flags, leaks_build,
    leaks_build_host, leaks_build_windows, passwd_home, probe_expectation, real_ids, status_id,
    unique_machines, verdict, wasm_machine,
};
use core::time::Duration;
use dx_digest::sha256_hex;
use dx_path::host::Os;
use serde_json::json;
use std::fs;
use std::fs::File;
use std::path::PathBuf;
use std::process::Command;
use std::time::SystemTime;

#[test]
fn sha256_matches_the_standard_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    assert_eq!(
        sha256_hex(&[b'a'; 1000]),
        "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
    );
}

#[test]
fn verdict_requires_the_intended_failure_reason() {
    verdict(&Expect::Pass, 0, "").expect("expected success");
    assert_eq!(
        verdict(&Expect::Pass, 1, "").unwrap_err(),
        "exited 1, want 0"
    );
    let fail = Expect::Fail(NETWORK_MARKER.to_owned());
    verdict(&fail, 1, "connect: Network is unreachable").expect("expected success");
    assert_eq!(
        verdict(&fail, 0, "Network is unreachable").unwrap_err(),
        "succeeded, want a failure"
    );
    assert_eq!(
        verdict(&fail, 1, "No such file or directory").unwrap_err(),
        "exited 1 without \"Network is unreachable\""
    );
}

#[test]
fn wasm_machine_names_core_modules() {
    assert_eq!(
        wasm_machine(b"\0asm\x01\0\0\0\x01\x04").as_deref(),
        Some("wasm32")
    );
    assert_eq!(wasm_machine(b"\0asm\x0d\0\x01\0"), None);
    assert_eq!(wasm_machine(b"\0asm\x01\0\0"), None);
    assert_eq!(wasm_machine(b"!<arch>\nxxxxxxxx"), None);
}

#[test]
fn passwd_and_status_name_the_real_user() {
    let passwd = "root:x:0:0:root:/root:/bin/bash\nrunner:x:1001:118::/home/runner:/bin/bash\n";
    assert_eq!(
        passwd_home(passwd, 1001),
        Some(PathBuf::from("/home/runner"))
    );
    assert_eq!(passwd_home(passwd, 7), None);
    let status = "Name:\tqualify\nUid:\t1001\t1001\t1001\t1001\nGid:\t118\t118\t118\t118\n";
    assert_eq!(status_id(status, "Uid:"), Some(1001));
    assert_eq!(status_id(status, "Gid:"), Some(118));
    assert_eq!(status_id(status, "Groups:"), None);
}

#[cfg(unix)]
#[test]
fn ambient_tools_resolve_links_once() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let bin = dir.path().join("bin");
    let usr = dir.path().join("usr bin");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&usr).unwrap();
    fs::write(usr.join("gcc-13"), "").unwrap();
    std::os::unix::fs::symlink(usr.join("gcc-13"), usr.join("gcc")).unwrap();
    std::os::unix::fs::symlink(usr.join("gcc-13"), usr.join("cc")).unwrap();
    std::os::unix::fs::symlink(usr.join("gcc"), bin.join("cc")).unwrap();
    fs::create_dir_all(usr.join("node")).unwrap();
    let found = ambient_tools(&[bin, usr.clone()], &["cc", "gcc", "node", "python3"]);
    let real = fs::canonicalize(usr.join("gcc-13")).unwrap();
    assert_eq!(found, vec![("cc".to_owned(), real)]);
}

#[test]
fn leak_package_targets_stay_out_of_wildcards() {
    let build = leaks_build("cc");
    assert!(build.contains("cmd = \"cc --version > $@\""));
    assert!(build.contains(
        "cmd = \"test \\\"$${DX_HOME_CONFIG:-absent}\\\" = present || { echo dx-hermetic: home config $${DX_HOME_CONFIG:-absent} >&2; exit 1; }; echo present > $@\","
    ));
    assert!(!build.contains(HOME_MARKER));
    assert_eq!(HOME_RC, "build --action_env=DX_HOME_CONFIG=present\n");
    assert!(build.contains("/dev/tcp/1.1.1.1/443"));
    assert_eq!(build.matches("\"manual\"").count(), 3);
    assert!(build.contains("\"requires-network\""));
}

#[test]
fn built_query_drops_manual_targets_from_every_pattern() {
    assert_eq!(
        built_query(&["//...".to_owned()]),
        "(//...) except attr(tags, \"\\bmanual\\b\", //...)"
    );
    assert_eq!(
        built_query(&["//a/...".to_owned(), "//b:c".to_owned()]),
        "(//a/... + //b:c) except attr(tags, \"\\bmanual\\b\", //a/... + //b:c)"
    );
}

#[test]
fn artifacts_hash_and_identify_each_listed_file() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let out = dir.path().join("bazel-out/bin");
    fs::create_dir_all(out.join("tree")).unwrap();
    let mut elf = vec![0x7f, b'E', b'L', b'F', 2, 1, 1, 0];
    elf.resize(18, 0);
    elf.extend_from_slice(&[0xb7, 0x00, 1, 2]);
    fs::write(out.join("app"), &elf).unwrap();
    fs::write(out.join("lib a.a"), b"!<arch>\n").unwrap();
    let listed = "bazel-out/bin/app\n\nbazel-out/bin/lib a.a\nbazel-out/bin/tree\n";
    let found = artifacts(dir.path(), listed).unwrap();
    assert_eq!(
        found,
        vec![
            json!({"path": "bazel-out/bin/app", "bytes": 22u64, "sha256": sha256_hex(&elf), "machine": "aarch64", "producers": []}),
            json!({"path": "bazel-out/bin/lib a.a", "bytes": 8u64, "sha256": sha256_hex(b"!<arch>\n"), "machine": null, "producers": []}),
        ]
    );
    assert_eq!(unique_machines(&found), vec!["aarch64"]);
    let _error3 = artifacts(dir.path(), "bazel-out/bin/tree\n").expect_err("expected an error");
    let _error4 = artifacts(dir.path(), "bazel-out/bin/missing\n").expect_err("expected an error");
}

#[test]
fn artifacts_records_wasm32_for_modules() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let out = dir.path().join("bazel-out/bin");
    fs::create_dir_all(&out).unwrap();
    let module = b"\0asm\x01\0\0\0";
    fs::write(out.join("tasks.wasm"), module).unwrap();
    fs::write(out.join("tasks"), fake_elf()).unwrap();
    let found = artifacts(
        dir.path(),
        "bazel-out/bin/tasks.wasm\nbazel-out/bin/tasks\n",
    )
    .unwrap();
    assert_eq!(found[0]["machine"], "wasm32");
    assert_eq!(found[1]["machine"], "x86_64");
    assert_eq!(unique_machines(&found), vec!["wasm32", "x86_64"]);
}

#[test]
fn ambient_tools_include_versioned_variants() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    for name in ["gcc-12", "g++-12", "clang-16", "gccx", "tar", "gcc-ar"] {
        fs::write(dir.path().join(dx_path::host::host_filename(name)), "").unwrap();
    }
    let found = ambient_tools(&[dir.path().to_path_buf()], &["gcc", "g++", "clang", "tar"]);
    let names: Vec<&str> = found
        .iter()
        .map(|entry| {
            let name = &entry.0;
            name.as_str()
        })
        .collect();
    assert_eq!(names, vec!["gcc-12", "g++-12", "clang-16", "tar"]);
}

#[test]
fn capture_keeps_exit_and_both_streams() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-capture-");
    let tool = dx_testing::sidecar_tool(dir.path(), "out", "err", 3);
    let command = Command::new(&tool);
    let outcome = capture(command).unwrap();
    assert_eq!(
        (
            outcome.exit,
            outcome.stdout.as_str(),
            outcome.stderr.as_str()
        ),
        (3i32, "out", "err")
    );
    let err = capture(Command::new("/no/such/program")).unwrap_err();
    assert!(err.starts_with("cannot start "), "{err}");
}

#[test]
fn cache_miss_expectation_follows_the_host_os() {
    assert_eq!(probe_expectation("cache_miss", Os::Linux).1, MISS_MARKER);
    assert_eq!(probe_expectation("cache_miss", Os::Windows).1, MISS_MARKER);
    assert_eq!(
        probe_expectation("cache_miss", Os::Macos).1,
        MACOS_DENIED_MARKER
    );
}

#[test]
fn leaks_build_host_picks_the_package_for_the_os() {
    assert_eq!(
        leaks_build_host(Os::Windows, "cc"),
        leaks_build_windows("cc")
    );
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(leaks_build_host(os, "cc"), leaks_build("cc"));
    }
}

#[test]
fn only_the_windows_ambient_probe_takes_the_isolated_path() {
    for os in [Os::Linux, Os::Macos, Os::Windows] {
        for name in [
            "network",
            "home_config",
            "home_config_control",
            "cache_miss",
        ] {
            assert!(leak_flags(os, name).is_empty(), "{os:?} {name}");
        }
    }
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(leak_flags(os, "ambient_tool"), Vec::<String>::new());
    }
    assert_eq!(
        leak_flags(Os::Windows, "ambient_tool"),
        vec!["--action_env=PATH", "--action_env=PATHEXT"]
    );
}

#[test]
fn copy_latest_profile_takes_the_newest_trace() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let base = dir.path().join("base");
    fs::create_dir_all(&base).unwrap();
    let now = SystemTime::now();
    for (name, age) in [
        ("command-old.profile.gz", 60),
        ("command-new.profile.gz", 0),
    ] {
        let path = base.join(name);
        fs::write(&path, name).unwrap();
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(now - Duration::from_secs(age)).unwrap();
    }
    fs::write(base.join("other.gz"), "other").unwrap();
    let dest = dir.path().join("probe.profile.gz");
    copy_latest_profile(&base, &dest);
    assert_eq!(fs::read_to_string(&dest).unwrap(), "command-new.profile.gz");

    let empty = dir.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    let missing = dir.path().join("none.profile.gz");
    copy_latest_profile(&empty, &missing);
    assert!(!missing.exists());
}

#[test]
fn real_ids_are_zero_on_windows() {
    assert_eq!(real_ids(Os::Windows), Ok((0, 0)));
}
