use crate::constants::{
    ACTION_FLAGS, AMBIENT_MARKER, DX_PROBES, HOME_MARKER, HOME_RC, MACOS_DENIED_MARKER,
    MISS_MARKER, NETWORK_MARKER, REQUIRED_PROBES, SCHEMA, SDK_DIRS, TOOL_DIRS,
    WINDOWS_DENIED_MARKER, shim, shim_name,
};
#[cfg(unix)]
use crate::constants::{APPLE_SUPPORT_SKIP, LEAKS_PACKAGE};
use crate::evidence::{
    CoveredSource, check_coverage, coverage_sources, owned_prefixes, required_probes,
    verify_evidence,
};
use crate::isolation::Isolation;
use crate::manifest::{
    Expect, HostPaths, Manifest, Net, checked_dest, failure_probe_name, parse_manifest,
};
use crate::paths::{
    action_path, ambient_is_masked, ambient_shim_path, applets_dir, canonical, host_bash, markers,
    miss_marker, msvc_denies_apply, network_evidence, real_home, sdk_candidates, shell_flag,
    tool_dirs, windows_bash, windows_host_dirs, windows_msvc_denies, windows_passthrough,
    windows_tool_dirs,
};
use crate::probes::{
    ambient_tools, artifacts, built_query, capture, copy_latest_profile, leak_flags, leaks_build,
    leaks_build_host, leaks_build_windows, passwd_home, probe_expectation, real_ids, status_id,
    unique_machines, verdict, wasm_machine,
};
use crate::qualify::{host_msvc_denies, lock_differs, windows_run_account};
use crate::session::{Outcome, Probe, Session};
#[cfg(unix)]
use crate::startup::remove_root;
use crate::startup::{
    check_windows_sh, command_line_batches, declares_local_rule, detected_windows_sh,
    dx_startup_options, dx_windows_path, external_bzl, external_dirs, host, isolation_check_result,
    isolation_check_script, preflight_argv, qualification_root_for, quoted_len, refetch_candidates,
    show_repo_rules, startup_flags_for, windows_output_base,
};
use crate::workspace::{
    accepted_licenses, bazel_real, consumer_build, find_bazelisk, git, materialize, read_head,
    relocatable, rename_preset, without_license_tags, write,
};
#[cfg(unix)]
use crate::workspace::{copy, executable};
use core::time::Duration;
#[cfg(unix)]
use dx_adopt::user_patches::MODULES;
use dx_digest::sha256_hex;
use dx_path::host::Os;
use serde_json::Value;
use serde_json::json;
use std::env;
use std::env::consts::ARCH;
use std::fs;
use std::fs::File;
#[cfg(unix)]
use std::fs::Permissions;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::time::SystemTime;

const CPP_RUST_LANGUAGES: &[&str] = &["cpp", "rust"];

const OWNED_LCOV: &str = "SF:app/lib/Lib.java\nDA:1,1\nDA:2,0\nend_of_record\nSF:bazel-out/k8-fastbuild/bin/app/lib/BuildInfo.java\nDA:3,0\nend_of_record\n";

const LOCAL_RULES: &str = r#"load(":x.bzl", "y")

def _impl(rctx):
    rctx.file("BUILD", "local = True")

host_platform_repo = repository_rule(
    implementation = _impl,
    doc = """Generates (constraints), with "quotes" and local = True inside.""",
    attrs = {"a": attr.string(default = "local = True")},
    local = True,
)

configured = repository_rule(
    implementation = _impl,
    environ = ["PATH"],  # local = True
    configure = True,
)

pinned = repository_rule(implementation = _impl, doc = "", local = False)

alias = host_platform_repo
"#;

struct FakeHost {
    dir: dx_test_scratch::TempDir,
    host: HostPaths,
}

fn manifest_for(label: &str, languages: &[&str]) -> Manifest {
    Manifest {
        label: label.to_owned(),
        languages: languages
            .iter()
            .map(|language| (*language).to_owned())
            .collect(),
        module: "m".to_owned(),
        repo_name: "r".to_owned(),
        workspace_dir: "ws".to_owned(),
        patterns: vec!["//...".to_owned()],
        failures: Vec::new(),
        fetch_fails: false,
        coverage: Vec::new(),
        covered: Vec::new(),
        generate: false,
        files: Vec::new(),
        module_fragment: Some(PathBuf::from("f")),
        compiler: None,
        platform: String::new(),
        lint_findings: Vec::new(),
        dx: PathBuf::from("d"),
        module_file: PathBuf::from("MODULE.bazel"),
        bazelversion: PathBuf::from(".bazelversion"),
    }
}

fn cpp_rust() -> Manifest {
    manifest_for("//tools/testing/hermetic:cpp_rust", CPP_RUST_LANGUAGES)
}

fn probe_record(name: &str, expect: &str, marker: &str, network: &str, argv: &[&str]) -> Value {
    json!({
        "name": name,
        "verdict": "ok",
        "expect": expect,
        "marker": marker,
        "network": network,
        "argv": argv,
    })
}

fn good_evidence() -> Value {
    let probes: Vec<Value> = REQUIRED_PROBES
        .iter()
        .map(|name| {
            let (expect, marker) = probe_expectation(name, Os::Linux);
            let network = if *name == "fetch" {
                "allowed"
            } else {
                "denied"
            };
            probe_record(name, expect, marker, network, &[])
        })
        .collect();
    json!({
        "schema": SCHEMA,
        "qualification": "//tools/testing/hermetic:cpp_rust",
        "languages": ["cpp", "rust"],
        "rules_dx": {"commit": "abc123", "dirty": false},
        "result": "qualified",
        "host": {"os": "linux", "arch": "x86_64", "kernel": "6.8.0"},
        "probes": probes,
        "artifacts": [
            {"path": "bazel-out/k8-fastbuild/bin/app", "sha256": sha256_hex(b"app"), "machine": "x86_64"},
            {"path": "bazel-out/k8-fastbuild/bin/libapp.a", "sha256": sha256_hex(b"lib"), "machine": null},
        ],
        "target": {"machines": ["x86_64"]},
    })
}

fn verify(evidence: &Value) -> Result<(), String> {
    verify_evidence(evidence, "abc123", &cpp_rust())
}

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
fn consumer_paths_stay_inside_the_workspace() {
    assert_eq!(
        checked_dest("examples/a b/BUILD.bazel").unwrap(),
        "examples/a b/BUILD.bazel"
    );
    for bad in [
        "",
        "/etc/passwd",
        "../up",
        "a/../b",
        "a//b",
        "./a",
        "a\\b",
        "a/",
    ] {
        assert!(checked_dest(bad).is_err(), "{bad:?} must be rejected");
    }
}

#[test]
fn manifest_parses_and_resolves_against_the_runfiles_base() {
    let text = json!({
        "label": "//tools/testing/hermetic:cpp_rust",
        "languages": ["cpp", "rust"],
        "module": "hermetic_consumer",
        "repo_name": "my_dx",
        "workspace_dir": "consumer ws",
        "patterns": ["//..."],
        "failures": {},
        "coverage": [],
        "covered": [],
        "files": [{"src": "examples/x.cc", "dest": "examples/x.cc"}],
        "module_fragment": "tools/testing/hermetic/cpp_rust.MODULE.bazel",
        "dx": "cli/cli/dx",
        "module_file": "MODULE.bazel",
        "bazelversion": ".bazelversion",
    })
    .to_string();
    let manifest = parse_manifest(&text, Path::new("/run")).unwrap();
    assert_eq!(manifest.workspace_dir, "consumer ws");
    assert_eq!(manifest.languages, vec!["cpp", "rust"]);
    assert_eq!(
        manifest.files,
        vec![(
            PathBuf::from("/run/examples/x.cc"),
            "examples/x.cc".to_owned()
        )]
    );
    assert_eq!(manifest.dx, PathBuf::from("/run/cli/cli/dx"));
}

#[test]
fn manifest_rejects_escaping_files_and_empty_patterns() {
    let base = json!({
        "label": "//x:y",
        "languages": ["cpp"],
        "module": "m",
        "repo_name": "r",
        "workspace_dir": "ws",
        "patterns": ["//..."],
        "failures": {},
        "coverage": [],
        "covered": [],
        "files": [{"src": "a", "dest": "../a"}],
        "module_fragment": "f",
        "dx": "d",
        "module_file": "MODULE.bazel",
        "bazelversion": ".bazelversion",
    });
    let err = parse_manifest(&base.to_string(), Path::new("/")).unwrap_err();
    assert!(err.contains("inside the workspace"), "{err}");
    let mut empty = base.clone();
    empty["files"] = json!([]);
    empty["patterns"] = json!([]);
    let empty_err = parse_manifest(&empty.to_string(), Path::new("/")).unwrap_err();
    assert!(
        empty_err.contains("no consumer target patterns"),
        "{empty_err}"
    );
    let mut negative = base.clone();
    negative["files"] = json!([]);
    negative["patterns"] = json!(["//...", "-//slow/..."]);
    let negative_err = parse_manifest(&negative.to_string(), Path::new("/")).unwrap_err();
    assert!(
        negative_err.contains("-//slow/... is negative"),
        "{negative_err}"
    );
    let mut no_language = base;
    no_language["files"] = json!([]);
    no_language["languages"] = json!([]);
    let language_err = parse_manifest(&no_language.to_string(), Path::new("/")).unwrap_err();
    assert!(language_err.contains("no languages"), "{language_err}");
    let mut unnamed = no_language;
    unnamed["languages"] = json!(["cpp"]);
    unnamed["label"] = json!("");
    let unnamed_err = parse_manifest(&unnamed.to_string(), Path::new("/")).unwrap_err();
    assert_eq!(
        unnamed_err,
        "manifest field label must be a non-empty string"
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
fn isolation_script_masks_before_dropping_to_the_real_user() {
    let isolation = Isolation {
        shim: PathBuf::from("/q/bin/ambient-tool"),
        tools: vec![PathBuf::from("/usr/bin/x86_64-linux-gnu-gcc-13")],
        sdk_dirs: vec![PathBuf::from("/opt")],
        home_dirs: vec![PathBuf::from("/home/u/.cargo")],
        home_files: vec![PathBuf::from("/home/u/my rc")],
        ip: PathBuf::from("/usr/sbin/ip"),
        uid: 1001,
        gid: 118,
        launcher: PathBuf::new(),
        grants: Vec::new(),
        denies: Vec::new(),
        group: None,
    };
    assert_eq!(
        isolation.script(Net::Denied),
        "set -eu\n'/usr/sbin/ip' link set lo up\nmount -t tmpfs dx-hermetic '/opt'\nmount -t tmpfs dx-hermetic '/home/u/.cargo'\nmount --bind /dev/null '/home/u/my rc'\nmount --bind '/q/bin/ambient-tool' '/usr/bin/x86_64-linux-gnu-gcc-13'\nexec unshare --user --map-user=1001 --map-group=118 -- \"$@\"\n"
    );
    assert!(!isolation.script(Net::Allowed).contains("link set lo up"));
    let command = isolation.command(Os::Linux, Net::Denied, &["/bin/true".to_owned()]);
    assert_eq!(command.get_program(), "/usr/bin/unshare");
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        &args[..5],
        ["--user", "--map-root-user", "--mount", "--net", "--"]
    );
    assert_eq!(args.last().map(String::as_str), Some("/bin/true"));
    let fetch = isolation.command(Os::Linux, Net::Allowed, &[]);
    assert!(!fetch.get_args().any(|arg| arg == "--net"));
}

#[test]
fn isolation_command_dispatches_on_the_os() {
    let isolation = Isolation {
        launcher: PathBuf::from("appcontainer_run.exe"),
        ..Isolation::default()
    };
    let inner = ["/bin/true".to_owned()];
    assert_eq!(
        isolation
            .command(Os::Linux, Net::Denied, &inner)
            .get_program(),
        "/usr/bin/unshare"
    );
    assert_eq!(
        isolation
            .command(Os::Macos, Net::Denied, &inner)
            .get_program(),
        "/usr/bin/sandbox-exec"
    );
    assert_eq!(
        isolation
            .command(Os::Windows, Net::Denied, &inner)
            .get_program(),
        "appcontainer_run.exe"
    );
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
fn verify_accepts_complete_current_evidence() {
    verify(&good_evidence()).unwrap();
}

#[test]
fn verify_rejects_stale_dirty_or_foreign_evidence() {
    let mut stale = good_evidence();
    stale["rules_dx"]["commit"] = json!("old");
    assert!(verify(&stale).unwrap_err().contains("stale"));
    let mut dirty = good_evidence();
    dirty["rules_dx"]["dirty"] = json!(true);
    assert!(verify(&dirty).unwrap_err().contains("uncommitted"));
    let mut foreign = good_evidence();
    foreign["qualification"] = json!("//other:qualification");
    assert!(
        verify(&foreign)
            .unwrap_err()
            .contains("want //tools/testing/hermetic:cpp_rust")
    );
    let mut schema = good_evidence();
    schema["schema"] = json!("dx.hermetic.v0");
    assert!(verify(&schema).unwrap_err().contains("schema"));
    let mut failed = good_evidence();
    failed["result"] = json!("failed");
    assert!(verify(&failed).unwrap_err().contains("result"));
    let mut hostless = good_evidence();
    hostless["host"]["kernel"] = json!("");
    assert!(verify(&hostless).unwrap_err().contains("host kernel"));
}

#[test]
fn verify_rejects_missing_or_broken_probes() {
    for name in REQUIRED_PROBES {
        let mut missing = good_evidence();
        missing["probes"]
            .as_array_mut()
            .unwrap()
            .retain(|probe| probe["name"] != *name);
        assert_eq!(
            verify(&missing).unwrap_err(),
            format!("evidence is missing required probe {name}")
        );
    }
    let mut wrong = good_evidence();
    wrong["probes"][4]["verdict"] = json!("wrong");
    assert!(verify(&wrong).unwrap_err().contains("did not hold"));
    let mut online = good_evidence();
    online["probes"][1]["network"] = json!("allowed");
    assert!(verify(&online).unwrap_err().contains("ran with network"));
}

fn with_probe(name: &str, field: &str, value: Value) -> Value {
    let mut evidence = good_evidence();
    let probe = evidence["probes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|probe| probe["name"] == name)
        .unwrap();
    probe[field] = value;
    evidence
}

#[test]
fn verify_rejects_probes_that_recorded_the_wrong_expectation() {
    for name in ["ambient_tool", "network", "home_config", "cache_miss"] {
        for (field, value) in [("expect", json!("pass")), ("marker", json!(""))] {
            let flipped = with_probe(name, field, value);
            assert!(verify(&flipped).unwrap_err().contains("recorded expect"));
        }
    }
    let control = with_probe("home_config_control", "expect", json!("fail"));
    assert!(verify(&control).unwrap_err().contains("recorded expect"));
}

#[test]
fn verify_rejects_evidence_for_other_languages() {
    let mut other = good_evidence();
    other["languages"] = json!(["cpp"]);
    assert!(verify(&other).unwrap_err().contains("languages"));
    let mut none = good_evidence();
    none["languages"] = json!(null);
    assert!(verify(&none).unwrap_err().contains("languages"));
    assert!(
        verify_evidence(
            &good_evidence(),
            "abc123",
            &manifest_for("//tools/testing/hermetic:cpp_rust", &[])
        )
        .is_err()
    );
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
fn verify_rejects_missing_or_inconsistent_artifacts() {
    let mut none = good_evidence();
    none["artifacts"] = json!([]);
    assert!(verify(&none).unwrap_err().contains("no built artifacts"));
    let mut undigested = good_evidence();
    undigested["artifacts"][0]["sha256"] = json!("abc");
    assert!(verify(&undigested).unwrap_err().contains("no sha256"));
    let mut mismatch = good_evidence();
    mismatch["target"]["machines"] = json!(["aarch64"]);
    assert!(verify(&mismatch).unwrap_err().contains("disagree"));
    let mut foreign = good_evidence();
    foreign["artifacts"][0]["machine"] = json!(null);
    foreign["target"]["machines"] = json!([]);
    assert!(
        verify(&foreign)
            .unwrap_err()
            .contains("no native artifact machine")
    );
}

#[test]
fn verify_accepts_machine_free_artifacts_for_managed_languages() {
    let mut beam = good_evidence();
    beam["qualification"] = json!("//tools/testing/hermetic:elixir");
    beam["languages"] = json!(["elixir"]);
    beam["artifacts"] = json!([
        {"path": "bazel-out/k8-fastbuild/bin/app.beam", "sha256": sha256_hex(b"beam"), "machine": null},
    ]);
    beam["target"]["machines"] = json!([]);
    verify_evidence(
        &beam,
        "abc123",
        &manifest_for("//tools/testing/hermetic:elixir", &["elixir"]),
    )
    .unwrap();
}

#[test]
fn verify_accepts_tool_only_msix_evidence() {
    let mut msix = good_evidence();
    msix["qualification"] = json!("//tools/testing/hermetic:msix");
    msix["languages"] = json!(["msix"]);
    msix["artifacts"] = json!([
        {"path": "bazel-out/k8-fastbuild/bin/app/tools_test", "sha256": sha256_hex(b"sh"), "machine": null},
    ]);
    msix["target"]["machines"] = json!([]);
    verify_evidence(
        &msix,
        "abc123",
        &manifest_for("//tools/testing/hermetic:msix", &["msix"]),
    )
    .unwrap();
}

fn compiler_manifest() -> Manifest {
    Manifest {
        compiler: Some(("gcc".to_owned(), "GCC: (GNU) 16.2.0".to_owned())),
        ..cpp_rust()
    }
}

#[test]
fn verify_checks_the_compiler_that_built_each_artifact() {
    let mut ev = good_evidence();
    ev["artifacts"][0]["producers"] = json!(["GCC: (GNU) 15.1.0", "GCC: (GNU) 16.2.0"]);
    verify_evidence(&ev, "abc123", &compiler_manifest()).unwrap();

    ev["artifacts"][0]["producers"] = json!(["clang version 23.1.2"]);
    let err = verify_evidence(&ev, "abc123", &compiler_manifest()).unwrap_err();
    assert!(err.contains("not built by gcc"), "{err}");
    assert!(err.contains("clang version 23.1.2"), "{err}");

    ev["artifacts"][0]["producers"] = json!([]);
    let unproven_err = verify_evidence(&ev, "abc123", &compiler_manifest()).unwrap_err();
    assert!(unproven_err.contains("unproven"), "{unproven_err}");
}

fn appimage_evidence() -> Value {
    let mut ev = good_evidence();
    ev["qualification"] = json!("//tools/testing/hermetic:appimage");
    ev["languages"] = json!(["appimage"]);
    ev["artifacts"] = json!([
        {"path": "bazel-out/k8-fastbuild/bin/app/dxappimage.AppImage", "sha256": sha256_hex(b"img"), "machine": null},
    ]);
    ev["target"]["machines"] = json!([]);
    ev
}

#[test]
fn verify_requires_a_native_machine_for_appimage() {
    let err = verify_evidence(
        &appimage_evidence(),
        "abc123",
        &manifest_for("//tools/testing/hermetic:appimage", &["appimage"]),
    )
    .unwrap_err();
    assert!(err.contains("no native artifact machine"), "{err}");
}

#[test]
fn verify_accepts_appimage_evidence_with_an_elf_machine() {
    let mut ev = appimage_evidence();
    ev["artifacts"][0]["machine"] = json!("x86_64");
    ev["target"]["machines"] = json!(["x86_64"]);
    verify_evidence(
        &ev,
        "abc123",
        &manifest_for("//tools/testing/hermetic:appimage", &["appimage"]),
    )
    .unwrap();
}

fn runfiles_manifest() -> Manifest {
    let rel = env::var("DX_HERMETIC_MANIFEST").expect("DX_HERMETIC_MANIFEST names the manifest");
    let text =
        fs::read_to_string(dx_testing::resolve_runfiles(&rel)).expect("manifest is readable");
    let mut value: Value = serde_json::from_str(&text).expect("manifest is JSON");
    value["dx"] = json!(env::var("DX_HERMETIC_DX").expect("DX_HERMETIC_DX names the dx"));
    let base = env::current_dir().expect("runfiles cwd");
    parse_manifest(&value.to_string(), &base).expect("manifest parses")
}

#[test]
fn the_cpp_rust_target_names_a_real_consumer() {
    let manifest = runfiles_manifest();
    assert_eq!(manifest.label, "//tools/testing/hermetic:cpp_rust");
    assert_eq!(manifest.languages, vec!["cpp", "rust"]);
    assert_eq!(manifest.repo_name, "my_dx");
    assert!(
        manifest.workspace_dir.contains(' '),
        "the workspace path keeps a space"
    );
    let dests: Vec<&str> = manifest
        .files
        .iter()
        .map(|entry| {
            let dest = &entry.1;
            dest.as_str()
        })
        .collect();
    for dest in [
        ".bazelrc",
        "BUILD.bazel",
        "cc/tests/fixtures/adopt_cpp/solo/BUILD.bazel",
        "cc/tests/fixtures/adopt_cpp/solo/pure.cc",
        "cc/tests/fixtures/adopt_cpp/solo/pure.h",
        "cc/tests/fixtures/adopt_cpp/solo/pure_test.cc",
        "rust/tests/fixtures/adopt_rust/solo/BUILD.bazel",
        "rust/tests/fixtures/adopt_rust/solo/src/lib.rs",
        "rust/tests/fixtures/adopt_rust/solo/src/net.rs",
    ] {
        assert!(dests.contains(&dest), "missing consumer file {dest}");
    }
    for entry in &manifest.files {
        let (src, dest) = (&entry.0, &entry.1);
        assert!(src.is_file(), "{src:?} for {dest} is not in the runfiles");
        if dest.ends_with("BUILD.bazel") {
            let original = fs::read_to_string(src).unwrap();
            let text = consumer_build(&original, "my_dx");
            assert!(
                text.contains("@my_dx//") || !original.contains("@rules_dx//"),
                "{dest} loads through the renamed repository"
            );
            assert!(
                !text.contains("@rules_dx//"),
                "{dest} must not use the default name"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn the_consumer_materializes_from_dx_init() {
    let manifest = runfiles_manifest();
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let workspace = dir.path().join(&manifest.workspace_dir);
    let source = dir.path().join("rules dx source");
    materialize(&manifest, &workspace, &source, "cc").unwrap();
    let module = fs::read_to_string(workspace.join("MODULE.bazel")).unwrap();
    assert!(
        module.contains("include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")"),
        "{module}"
    );
    let patches = workspace.join("third_party/rules_dx");
    let include = fs::read_to_string(patches.join("rules_dx.MODULE.bazel")).unwrap();
    for name in ["rules_python", "rules_swift", "llvm", "apple_support"] {
        assert!(
            include.contains(&format!("module_name = \"{name}\"")),
            "{include}"
        );
    }
    let mut checked = 0usize;
    for known in MODULES {
        if !include.contains(&format!("module_name = \"{}\"", known.name)) {
            assert!(known.opt_in, "{} is missing from {include}", known.name);
            continue;
        }
        for patch in known.patches {
            if APPLE_SUPPORT_SKIP.contains(&(known.name, patch.file)) {
                continue;
            }
            let written = patches.join(format!("{}.{}", known.name, patch.file));
            assert!(written.is_file(), "{written:?}");
            checked += 1;
        }
    }
    assert!(checked > 0, "no source patch was checked: {include}");
    for (name, file) in APPLE_SUPPORT_SKIP {
        assert!(!patches.join(format!("{name}.{file}")).exists(), "{file}");
    }
    for needle in [
        "module(name = \"hermetic_consumer\")",
        "bazel_dep(name = \"rules_dx\", repo_name = \"my_dx\", version = ",
        "bazel_dep(name = \"googletest\", version = \"1.18.0\")",
        format!("path = \"{}\",", source.display()).as_str(),
    ] {
        assert!(
            module.contains(needle),
            "MODULE.bazel lacks {needle}: {module}"
        );
    }
    assert!(
        !workspace.join(".dx/pins").exists(),
        "dx init writes no version pin"
    );
    assert_eq!(
        fs::read(workspace.join(".bazelversion")).unwrap(),
        fs::read(&manifest.bazelversion).unwrap()
    );
    for entry in &manifest.files {
        let (src, dest) = (&entry.0, &entry.1);
        let original = fs::read(src).unwrap();
        let want_bytes = if dest.ends_with("BUILD.bazel") {
            consumer_build(&String::from_utf8(original).unwrap(), "my_dx").into_bytes()
        } else {
            original
        };
        let got_bytes = fs::read(workspace.join(dest)).unwrap();
        if dest == ".bazelrc" || dest == "BUILD.bazel" {
            let want_text = String::from_utf8(want_bytes).unwrap();
            let got_text = String::from_utf8(got_bytes).unwrap();
            assert!(
                got_text.contains(want_text.trim_end()),
                "{dest} keeps its source: {got_text}"
            );
        } else {
            assert_eq!(got_bytes, want_bytes, "{dest} is derived from its source");
        }
    }
    assert_eq!(
        fs::read_to_string(workspace.join(LEAKS_PACKAGE).join("BUILD.bazel")).unwrap(),
        leaks_build_host(Os::host(), "cc")
    );
}

#[test]
fn materialize_reports_each_missing_input() {
    let real = runfiles_manifest();
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let source = Path::new("/src");
    let blocked = dir.path().join("file");
    fs::write(&blocked, "").unwrap();
    let blocked_err = materialize(&real, &blocked.join("ws"), source, "cc").unwrap_err();
    assert!(blocked_err.starts_with("cannot create "), "{blocked_err}");
    let mut missing = real.clone();
    missing.dx = dir.path().join("no-dx");
    let missing_err = materialize(&missing, &dir.path().join("a"), source, "cc").unwrap_err();
    assert!(
        missing_err.starts_with("cannot run dx init: "),
        "{missing_err}"
    );
    let mut failing = real.clone();
    failing.dx = dx_testing::sidecar_tool(&dir.path().join("failing-dx"), "", "", 1);
    let failing_err = materialize(&failing, &dir.path().join("b"), source, "cc").unwrap_err();
    assert!(failing_err.starts_with("dx init failed: "), "{failing_err}");
    let mut silent = real.clone();
    silent.dx = dx_testing::sidecar_tool(&dir.path().join("silent-dx"), "", "", 0);
    let silent_err = materialize(&silent, &dir.path().join("c"), source, "cc").unwrap_err();
    assert!(
        silent_err.starts_with("dx init wrote no MODULE.bazel: "),
        "{silent_err}"
    );
    let mut no_fragment = real;
    no_fragment.module_fragment = Some(dir.path().join("no-fragment"));
    let fragment_err = materialize(&no_fragment, &dir.path().join("d"), source, "cc").unwrap_err();
    assert!(fragment_err.starts_with("cannot read "), "{fragment_err}");
}

fn fake_host() -> FakeHost {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let root = dir.path();
    for sub in ["sbin", "bin", "sdk", "sdk/bin", "kept-sdk"] {
        fs::create_dir_all(root.join(sub)).unwrap();
    }
    for file in ["sbin/ip", "bin/cc", "bin/gcc-13", "bin/git", "sdk/bin/node"] {
        dx_testing::write(&root.join(file), "#!/bin/sh\n");
    }
    let host = HostPaths {
        ip_candidates: vec![root.join("missing/ip"), root.join("sbin/ip")],
        sdk_candidates: vec![
            root.join("sdk"),
            root.join("absent-sdk"),
            root.join("kept-sdk"),
        ],
        tool_dirs: vec![root.join("bin"), root.join("sdk/bin")],
    };
    FakeHost { dir, host }
}

#[cfg(target_os = "linux")]
#[test]
fn plan_with_masks_fake_tools_sdks_and_home_config_but_keeps_needed_paths() {
    let fake = fake_host();
    let root = fake.dir.path();
    let home = root.join("home");
    fs::create_dir_all(home.join(".cargo")).unwrap();
    fs::create_dir_all(home.join(".config")).unwrap();
    fs::write(home.join(".netrc"), "machine x\n").unwrap();
    fs::write(home.join(".npmrc"), "x\n").unwrap();
    let shim = root.join("shim");
    let keep = vec![
        home.join(".config/dx"),
        home.join(".npmrc"),
        root.join("kept-sdk"),
        root.join("bin/git"),
    ];
    let isolation = Isolation::plan_with(Os::Linux, &fake.host, &shim, &keep, Some(&home)).unwrap();
    assert_eq!(isolation.shim, shim);
    assert_eq!(isolation.home_dirs, vec![home.join(".cargo")]);
    assert_eq!(isolation.home_files, vec![home.join(".netrc")]);
    let status = fs::read_to_string("/proc/self/status").unwrap();
    assert_eq!(Some(isolation.uid), status_id(&status, "Uid:"));
    assert_eq!(Some(isolation.gid), status_id(&status, "Gid:"));
    assert_eq!(isolation.ip, root.join("sbin/ip"));
    assert_eq!(isolation.sdk_dirs, vec![root.join("sdk")]);
    let real = fs::canonicalize(root.join("bin")).unwrap();
    assert_eq!(isolation.tools, vec![real.join("cc"), real.join("gcc-13")]);
}

fn planned_with_home(fake: &FakeHost) -> (Isolation, PathBuf) {
    let root = fake.dir.path();
    let home = root.join("home");
    fs::create_dir_all(home.join(".cargo")).unwrap();
    fs::write(home.join(".netrc"), "machine x\n").unwrap();
    let isolation =
        Isolation::plan_with(Os::Linux, &fake.host, &root.join("shim"), &[], Some(&home)).unwrap();
    (isolation, home)
}

#[test]
fn windows_denies_drop_grants_their_parents_and_repeats() {
    let fake = fake_host();
    let root = fake.dir.path();
    let (mut isolation, home) = planned_with_home(&fake);
    let planned_tools = isolation.tools.clone();
    isolation.grants = vec![root.join("sdk/bin")];
    isolation.tools.push(root.join("sdk/bin/node"));
    isolation.home_files.push(home.join(".cargo/config.toml"));
    isolation.home_files.push(home.join(".netrc"));
    let denies = isolation.windows_denies();
    let mut expected = vec![
        root.join("kept-sdk"),
        home.join(".cargo"),
        home.join(".netrc"),
    ];
    expected.extend(planned_tools);
    assert_eq!(denies, expected);
    for deny in &denies {
        for grant in &isolation.grants {
            assert!(
                !grant.starts_with(deny) && !deny.starts_with(grant),
                "{deny:?}"
            );
        }
    }
}

#[test]
fn windows_denies_are_empty_when_the_grants_cover_everything() {
    let fake = fake_host();
    let (mut isolation, _) = planned_with_home(&fake);
    assert_ne!(isolation.windows_denies(), Vec::<PathBuf>::new());
    isolation.grants = vec![fake.dir.path().to_path_buf()];
    isolation.grants.extend(isolation.tools.clone());
    assert_eq!(isolation.windows_denies(), Vec::<PathBuf>::new());
}

#[cfg(target_os = "linux")]
#[test]
fn plan_with_fails_without_ip() {
    let mut fake = fake_host();
    fake.host.ip_candidates = vec![fake.dir.path().join("none/ip")];
    let err = Isolation::plan_with(
        Os::Linux,
        &fake.host,
        &fake.dir.path().join("shim"),
        &[],
        None,
    )
    .unwrap_err();
    assert_eq!(
        err,
        "namespace isolation needs ip from iproute2 to raise loopback"
    );
}

#[test]
fn plan_with_keep_covering_every_sdk_masks_none() {
    let fake = fake_host();
    let keep = fake.host.sdk_candidates.clone();
    let isolation = Isolation::plan_with(
        Os::Linux,
        &fake.host,
        &fake.dir.path().join("shim"),
        &keep,
        None,
    )
    .unwrap();
    assert_eq!(isolation.sdk_dirs, Vec::<PathBuf>::new());
    assert!(isolation.home_dirs.is_empty() && isolation.home_files.is_empty());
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

fn fixture_session() -> Session {
    Session {
        manifest: parse_manifest(
            &json!({
                "label": "//x:y",
                "languages": ["cpp"],
                "module": "m",
                "repo_name": "r",
                                "workspace_dir": "ws",
                "patterns": ["//..."],
                "failures": {},
                "coverage": [],
                "covered": [],
                "files": [],
                "module_fragment": "f",
                "dx": "d",
                "module_file": "MODULE.bazel",
                "bazelversion": ".bazelversion",
            })
            .to_string(),
            Path::new("/"),
        )
        .unwrap(),
        root: PathBuf::from("/q"),
        workspace: PathBuf::from("/q/consumer ws"),
        out: PathBuf::from("/out"),
        source: PathBuf::from("/src"),
        bazelisk: PathBuf::from("/q/bin/bazelisk"),
        bazel: PathBuf::from("/q/bin/bazelisk"),
        bazelisk_home: PathBuf::from("/q/bazelisk"),
        isolation: Isolation::default(),
        probes: Vec::new(),
        bash: Some(PathBuf::from("/msys/bash.exe")),
        applets: PathBuf::from("/q/applets"),
    }
}

fn fixture_probe() -> Probe<'static> {
    Probe {
        name: "hermetic_test".to_owned(),
        net: Net::Denied,
        home: Path::new("/q/home"),
        output_root: Path::new("/q/cold"),
        repos: Path::new("/q/repos"),
        command: "test",
        targets: vec!["//...".to_owned()],
        extra: vec!["--test_output=errors".to_owned()],
        expect: Expect::Pass,
    }
}

#[test]
fn hermetic_test_builds_generate_check_only_with_coverage_targets() {
    let mut session = fixture_session();
    assert_eq!(session.hermetic_test_targets(), ["//..."]);
    session.manifest.coverage = vec!["//lib:t".to_owned()];
    let label = format!("@{}//dx:generate_check", session.manifest.repo_name);
    assert_eq!(
        session.hermetic_test_targets(),
        ["//...".to_owned(), label.clone()]
    );
    let probe = Probe {
        targets: session.hermetic_test_targets(),
        ..fixture_probe()
    };
    let argv = session.bazel_tail(&probe);
    assert_eq!(argv.last(), Some(&label));
}

#[cfg(unix)]
#[test]
fn each_output_root_has_its_own_dx_disk_cache() {
    let session = fixture_session();
    let cache = |root: &str, command: &'static str| {
        let probe = Probe {
            output_root: Path::new(root),
            command,
            ..fixture_probe()
        };
        session
            .bazel_tail(&probe)
            .into_iter()
            .filter(|arg| arg.starts_with("--disk_cache="))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        cache("/q/warm", "coverage"),
        ["--disk_cache=/q/warm_cache/dx/disk-cache"]
    );
    assert_eq!(cache("/q/cold", "cquery"), Vec::<String>::new());
}

#[test]
fn probes_carry_the_dx_settings_only_on_build_like_verbs_of_a_rust_consumer() {
    let scratch = dx_test_scratch::tempdir("dx-hermetic-settings");
    let session = Session {
        workspace: scratch.path().to_path_buf(),
        ..fixture_session()
    };
    let settings = dx_process::head_settings("r");
    let carried_by = |candidate: &Session| {
        ["cquery", "build", "query", "fetch"].map(|command| {
            let argv = candidate.bazel_tail(&Probe {
                command,
                ..fixture_probe()
            });
            let carried = settings
                .iter()
                .filter(|setting| argv.contains(setting))
                .count();
            (command, carried)
        })
    };
    let none = [("cquery", 0), ("build", 0), ("query", 0), ("fetch", 0)];
    assert_eq!(carried_by(&session), none);
    fs::create_dir_all(scratch.path().join(".dx")).unwrap();
    let preset = settings.iter().map(|setting| format!("build {setting}\n"));
    fs::write(
        scratch.path().join(dx_preset::PRESET_FILE),
        preset.collect::<String>(),
    )
    .unwrap();
    assert_eq!(
        carried_by(&session),
        [("cquery", 2), ("build", 2), ("query", 0), ("fetch", 0)]
    );
}

#[test]
fn qualification_root_stays_under_tmp_off_windows() {
    let tmp = Path::new("/tmp/t");
    assert_eq!(
        qualification_root_for(tmp, false),
        tmp.join("qualification")
    );
}

#[test]
fn qualification_root_on_windows_is_short_and_stable() {
    let tmp = Path::new(r"D:\_bazel\execroot\_main\_tmp\0123456789abcdef0123456789abcdef");
    let root = qualification_root_for(tmp, true);
    let text = root.to_string_lossy().into_owned();
    assert!(text.starts_with(r"D:\q\"), "{text}");
    assert_eq!(text.len(), r"D:\q\".len() + 6);
    assert_eq!(qualification_root_for(tmp, true), root);
    assert_ne!(qualification_root_for(Path::new(r"D:\other"), true), root);
    let relative = Path::new("tmp");
    assert_eq!(
        qualification_root_for(relative, true),
        relative.join("qualification")
    );
}

#[test]
fn longest_npm_package_dir_fits_the_windows_chdir_limit() {
    let tmp = Path::new(r"D:\_bazel\execroot\_main\_tmp\0123456789abcdef0123456789abcdef");
    let package = "bazel-out/x64_windows-fastbuild/bin/javascript/tests/fixtures/node_app/node_modules/.aspect_rules_js/@babel+plugin-syntax-logical-assignment-operators@_-2147483648/node_modules/@babel/plugin-syntax-logical-assignment-operators";
    let output_base = startup_flags_for(&qualification_root_for(tmp, true).join("cold"), true)
        .iter()
        .find_map(|flag| flag.strip_prefix("--output_base=").map(str::to_owned))
        .expect("windows pins the output base");
    let dir = format!(r"{output_base}\execroot\_main\{package}");
    assert!(dir.len() <= 258, "{} characters: {dir}", dir.len());
}

#[test]
fn startup_flags_pin_the_output_base_only_on_windows() {
    assert_eq!(
        startup_flags_for(Path::new(r"D:\q\abc\cold"), true),
        [
            "--nosystem_rc",
            r"--output_user_root=D:\q\abc\cold",
            r"--output_base=D:\q\abc\c",
        ]
    );
    assert_eq!(
        startup_flags_for(Path::new("/q/cold"), false),
        ["--nosystem_rc", "--output_user_root=/q/cold"]
    );
}

#[test]
fn dx_startup_options_carry_the_windows_roots() {
    let options = dx_startup_options(Path::new(r"D:\q\abc\cold"), true);
    assert_eq!(
        options,
        [
            r"--bazel-startup-option=--output_user_root=D:\q\abc\cold",
            r"--bazel-startup-option=--output_base=D:\q\abc\c",
        ]
    );
    for option in &options {
        let token = option.strip_prefix("--bazel-startup-option=").unwrap();
        assert_eq!(
            dx_process::validate_startup_option(token).as_deref(),
            Ok(token)
        );
    }
    assert_eq!(
        dx_startup_options(Path::new("/q/cold"), false),
        Vec::<String>::new()
    );
}

#[test]
fn dx_windows_path_puts_bash_ahead_of_system32() {
    let bin = Path::new(r"D:\q\abc\bin");
    let bash = Path::new("C:/msys64/usr/bin/bash.exe");
    assert_eq!(
        dx_windows_path(bin, Some(bash), r"C:\Windows\System32;C:\Windows"),
        r"D:\q\abc\bin;C:/msys64/usr/bin;C:\Windows\System32;C:\Windows"
    );
    assert_eq!(
        dx_windows_path(bin, None, r"C:\Windows\System32"),
        r"D:\q\abc\bin;C:\Windows\System32"
    );
}

#[test]
fn detected_windows_sh_reads_the_rules_shell_build() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    assert_eq!(detected_windows_sh(dir.path()), None);
    let repo = dir
        .path()
        .join("external")
        .join("rules_shell++sh_configure+local_config_shell");
    fs::create_dir_all(&repo).unwrap();
    fs::write(
        repo.join("BUILD"),
        "sh_toolchain(\n    name = \"linux_sh\",\n    path = \"/bin/bash\",\n)\n\
         sh_toolchain(\n    name = \"windows_sh\",\n    path = \"C:/Windows/System32/bash.exe\",\n)\n",
    )
    .unwrap();
    assert_eq!(
        detected_windows_sh(dir.path()).as_deref(),
        Some("C:/Windows/System32/bash.exe")
    );
}

#[test]
fn check_windows_sh_rejects_the_wsl_stub_and_an_empty_path() {
    let root = r"C:\Windows";
    check_windows_sh("C:/msys64/usr/bin/bash.exe", root).expect("expected success");
    let stub = check_windows_sh("c:/windows/system32/bash.exe", root).unwrap_err();
    assert!(stub.contains("WSL stub"), "{stub}");
    assert!(check_windows_sh("", root).is_err());
}

#[cfg(unix)]
#[test]
fn bazel_argv_pins_startup_and_build_flags_before_the_targets() {
    let argv = fixture_session().bazel_argv(&fixture_probe());
    for item in [
        "HOME=/q/home",
        "PATH=/q/applets",
        "BAZELISK_HOME=/q/bazelisk",
        "XDG_CACHE_HOME=/q/cold_cache",
        "BAZEL_SH=/bin/bash",
    ] {
        assert!(argv[..10].iter().any(|arg| arg == item), "{item}: {argv:?}");
    }
    let gc_size = format!(
        "--experimental_disk_cache_gc_max_size={}",
        dx_process::rc::DISK_CACHE_GC_MAX_SIZE
    );
    let gc_age = format!(
        "--experimental_disk_cache_gc_max_age={}",
        dx_process::rc::DISK_CACHE_GC_MAX_AGE
    );
    let position = |flag: &str| {
        argv.iter()
            .position(|arg| arg == flag)
            .unwrap_or_else(|| panic!("{flag} missing: {argv:?}"))
    };
    assert!(position("--output_user_root=/q/cold") < position("test"));
    assert!(position("--nosystem_rc") < position("test"));
    assert!(position("test") < position("--repository_cache=/q/repos"));
    assert!(position("--sandbox_default_allow_network=false") < position("--"));
    assert!(position("--disk_cache=/q/cold_cache/dx/disk-cache") < position("--"));
    for flag in [gc_size, gc_age] {
        assert!(position(&flag) < position("--"), "{flag}");
    }
    assert_eq!(argv[position("--") + 1..], ["//..."]);
    assert!(argv[9].contains("shutdown"), "{}", argv[9]);
}

#[test]
fn probes_run_the_resolved_bazel_when_it_differs_from_bazelisk() {
    let mut session = fixture_session();
    session.bazel = PathBuf::from("/q/bazelisk/downloads/bazel.exe");
    assert_eq!(
        session.bazel_tail(&fixture_probe())[0],
        "/q/bazelisk/downloads/bazel.exe"
    );
}

#[test]
fn bazel_real_prefers_the_wrapper_line_then_the_first_path_entry() {
    assert_eq!(
        bazel_real("BAZELISK_SKIP_WRAPPER=true\r\nBAZEL_REAL=C:\\q\\bazel.exe\r\n").unwrap(),
        PathBuf::from("C:\\q\\bazel.exe")
    );
    assert_eq!(
        bazel_real("Path=/q/bazelisk/bin;C:\\Windows\r\nBAZELISK_SKIP_WRAPPER=true\r\n").unwrap(),
        Path::new("/q/bazelisk/bin").join(dx_path::host::host_filename("bazel"))
    );
    for printed in [
        "BAZELISK_SKIP_WRAPPER=true\n",
        "BAZEL_REAL=\nPATH=\n",
        "PATH=;C:\\Windows\n",
    ] {
        assert_eq!(
            bazel_real(printed).unwrap_err(),
            "bazelisk --print_env printed neither BAZEL_REAL nor PATH"
        );
    }
}

fn fake_pe(characteristics: u16) -> Vec<u8> {
    let mut head = b"MZ".to_vec();
    head.resize(0x3c, 0);
    head.extend_from_slice(&0x40u32.to_le_bytes());
    head.extend_from_slice(b"PE\0\0");
    head.resize(0x40 + 22, 0);
    head.extend_from_slice(&characteristics.to_le_bytes());
    head
}

#[test]
fn relocatable_rejects_only_a_pe_with_stripped_relocations() {
    assert!(!relocatable(&fake_pe(0x23)));
    assert!(relocatable(&fake_pe(0x22)));
    assert!(relocatable(&fake_elf()));
    assert!(relocatable(b"MZ"));
    assert!(relocatable(&fake_pe(0x23)[..0x40 + 22]));
}

#[test]
fn read_head_reads_at_most_a_page() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let file = dir.path().join("bazel.exe");
    fs::write(&file, vec![0u8; 5000]).unwrap();
    assert_eq!(read_head(&file).unwrap().len(), 4096);
    let missing = dir.path().join("missing.exe");
    assert!(
        read_head(&missing)
            .unwrap_err()
            .starts_with(&format!("cannot read {}: ", missing.display()))
    );
}

#[test]
fn git_reports_clean_dirty_and_failing_trees() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let _unused2 = git(dir.path(), &["init", "-q"]).unwrap();
    assert_eq!(git(dir.path(), &["status", "--porcelain"]).unwrap(), "");
    fs::write(dir.path().join("new"), "").unwrap();
    assert_eq!(
        git(dir.path(), &["status", "--porcelain"]).unwrap(),
        "?? new"
    );
    let err = git(dir.path(), &["rev-parse", "--verify", "HEAD"]).unwrap_err();
    assert!(
        err.starts_with("git [\"rev-parse\", \"--verify\", \"HEAD\"] failed: "),
        "{err}"
    );
}

fn fake_elf() -> Vec<u8> {
    let mut head = vec![0x7f, b'E', b'L', b'F', 2, 1, 1, 0];
    head.resize(18, 0);
    head.extend_from_slice(&[0x3e, 0x00]);
    head
}

#[test]
fn bazelisk_comes_from_the_override_then_path() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let first = dir.path().join("first");
    let second = dir.path().join("second");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(second.join("bazelisk")).unwrap();
    fs::write(
        second.join(dx_path::host::host_filename("bazel")),
        fake_elf(),
    )
    .unwrap();
    let path = env::join_paths([first.as_path(), Path::new(""), second.as_path()])
        .unwrap()
        .into_string()
        .unwrap();
    let chosen = dir.path().join("chosen");
    fs::write(&chosen, fake_elf()).unwrap();
    assert_eq!(
        find_bazelisk(Os::host(), Some(&chosen.to_string_lossy()), &path).unwrap(),
        chosen
    );
    assert_eq!(
        find_bazelisk(Os::host(), Some(""), &path).unwrap(),
        second.join(dx_path::host::host_filename("bazel"))
    );
    let bazelisk = first.join(dx_path::host::host_filename("bazelisk"));
    fs::write(&bazelisk, fake_elf()).unwrap();
    assert_eq!(find_bazelisk(Os::host(), None, &path).unwrap(), bazelisk);
    let err = find_bazelisk(Os::host(), None, "").unwrap_err();
    assert_eq!(
        err,
        "no native bazelisk: set DX_HERMETIC_BAZELISK or put bazelisk on PATH"
    );
}

#[test]
fn bazelisk_adds_the_executable_suffix_only_on_windows() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let chosen = dir.path().join("chosen");
    fs::write(&chosen, fake_elf()).unwrap();
    let exe = dir.path().join("chosen.exe");
    fs::write(&exe, fake_elf()).unwrap();
    let text = chosen.to_string_lossy().into_owned();
    assert_eq!(find_bazelisk(Os::Windows, Some(&text), "").unwrap(), exe);
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(find_bazelisk(os, Some(&text), "").unwrap(), chosen);
    }
}

#[test]
fn bazelisk_refuses_wrapper_scripts() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let wrapper = dir.path().join(dx_path::host::host_filename("bazel"));
    fs::write(&wrapper, "#!/usr/bin/env bash\nexec bazelisk \"$@\"\n").unwrap();
    let err = find_bazelisk(Os::host(), Some(&wrapper.to_string_lossy()), "").unwrap_err();
    assert_eq!(
        err,
        format!(
            "DX_HERMETIC_BAZELISK {} is not a native bazelisk binary; a wrapper script would run outside the isolation",
            wrapper.display()
        )
    );
    let path = dir.path().to_string_lossy().into_owned();
    let _error6 = find_bazelisk(Os::host(), None, &path).expect_err("expected an error");
    let mach_o = dir.path().join("mach-o");
    fs::write(
        &mach_o,
        [
            0xcf, 0xfa, 0xed, 0xfe, 12, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
    )
    .unwrap();
    assert_eq!(
        find_bazelisk(Os::host(), Some(&mach_o.to_string_lossy()), "").unwrap(),
        mach_o
    );
    let missing = dir.path().join("missing");
    let _error7 = find_bazelisk(Os::host(), Some(&missing.to_string_lossy()), "")
        .expect_err("expected an error");
    let real = dir
        .path()
        .join("real")
        .join(dx_path::host::host_filename("bazel"));
    fs::create_dir_all(real.parent().unwrap()).unwrap();
    fs::write(&real, fake_elf()).unwrap();
    let both = env::join_paths([Path::new(&path), real.parent().unwrap()])
        .unwrap()
        .into_string()
        .unwrap();
    assert_eq!(find_bazelisk(Os::host(), None, &both).unwrap(), real);
}

#[cfg(unix)]
#[test]
fn file_helpers_create_parents_and_name_the_failing_path() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let target = dir.path().join("a/b/c.txt");
    write(&target, "hi").unwrap();
    copy(&target, &dir.path().join("d/e.txt")).unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("d/e.txt")).unwrap(),
        "hi"
    );
    executable(&target).unwrap();
    assert_eq!(
        target.metadata().unwrap().permissions().mode() & 0o777,
        0o755
    );
    let under_file_err = write(&target.join("x"), "").unwrap_err();
    assert!(
        under_file_err.starts_with("cannot create "),
        "{under_file_err}"
    );
    let dir_err = write(&dir.path().join("a"), "").unwrap_err();
    assert!(dir_err.starts_with("cannot write "), "{dir_err}");
    let missing_src_err = copy(&dir.path().join("none"), &dir.path().join("f")).unwrap_err();
    assert!(
        missing_src_err.starts_with("cannot copy "),
        "{missing_src_err}"
    );
    let copy_under_file_err = copy(&target, &target.join("x")).unwrap_err();
    assert!(
        copy_under_file_err.starts_with("cannot create "),
        "{copy_under_file_err}"
    );
    let root_write_err = write(Path::new("/"), "").unwrap_err();
    assert!(
        root_write_err.starts_with("cannot write /: "),
        "{root_write_err}"
    );
    let root_copy_err = copy(&target, Path::new("/")).unwrap_err();
    assert!(root_copy_err.starts_with("cannot copy "), "{root_copy_err}");
    let mark_err = executable(&dir.path().join("none")).unwrap_err();
    assert!(mark_err.starts_with("cannot mark "), "{mark_err}");
}

#[cfg(unix)]
#[test]
fn remove_root_clears_read_only_trees_without_following_links() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let outside = dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep"), "").unwrap();
    fs::set_permissions(&outside, Permissions::from_mode(0o500)).unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(root.join("ro/inner")).unwrap();
    fs::write(root.join("ro/inner/file"), "").unwrap();
    std::os::unix::fs::symlink(&outside, root.join("ro/link")).unwrap();
    for path in [root.join("ro/inner"), root.join("ro")] {
        fs::set_permissions(&path, Permissions::from_mode(0o500)).unwrap();
    }
    assert!(remove_root(&root));
    assert!(!root.exists());
    assert_eq!(
        outside.metadata().unwrap().permissions().mode() & 0o777,
        0o500
    );
    assert!(remove_root(&dir.path().join("never made")));
    fs::set_permissions(&outside, Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn host_names_this_machine() {
    let host = host();
    assert_eq!(host["os"], json!(Os::host().as_str()));
    assert_eq!(host["arch"], json!(ARCH));
    assert_ne!(host["kernel"].as_str().unwrap(), "");
}

#[test]
fn consumer_build_keeps_targets_and_drops_repository_only_statements() {
    let original = "load(\"@rules_dx//cc:defs.bzl\", \"cc_test\")\nload(\"//core/quality:fixtures.bzl\", \"real_source_target\")\n\npackage(default_visibility = [\"//:__subpackages__\"])\n\nexports_files(\n    [\"a.cc\"],\n    visibility = [\"//x:__pkg__\"],\n)\n\ncc_test(\n    name = \"t\",\n    srcs = [\"a.cc\"],\n    visibility = [\"//:__subpackages__\"],\n)\n\nreal_source_target(\n    name = \"corpus_starlark\",\n    starlark_srcs = [\"BUILD.bazel\"],\n)\n";
    assert_eq!(
        consumer_build(original, "my_dx"),
        "load(\"@my_dx//cc:defs.bzl\", \"cc_test\")\n\ncc_test(\n    name = \"t\",\n    srcs = [\"a.cc\"],\n)\n"
    );
}

#[test]
fn consumer_build_keeps_a_public_default_visibility() {
    let original = "_PUBLIC = [\"//visibility:public\"]\n\npackage(default_visibility = _PUBLIC)\n";
    assert_eq!(consumer_build(original, "my_dx"), original);
}

fn probe_manifest_json() -> Value {
    json!({
        "label": "//x:y",
        "languages": ["java"],
        "module": "m",
        "repo_name": "r",
        "workspace_dir": "ws",
        "patterns": ["//..."],
        "failures": {
            "//app/cli:cli_indirect": "[strict] Using type billing.",
            "//app/lib:lib_without_gson": "package com.google.gson does not exist",
        },
        "coverage": ["//app/..."],
        "covered": ["app/lib/Lib.java"],
        "files": [{"src": "Lib.java", "dest": "app/lib/Lib.java"}],
        "module_fragment": "f",
        "dx": "d",
        "module_file": "MODULE.bazel",
        "bazelversion": ".bazelversion",
    })
}

fn probe_manifest() -> Manifest {
    parse_manifest(&probe_manifest_json().to_string(), Path::new("/")).unwrap()
}

#[test]
fn manifest_parses_failures_and_coverage() {
    let manifest = probe_manifest();
    assert_eq!(
        manifest.failures,
        vec![
            (
                "//app/cli:cli_indirect".to_owned(),
                "[strict] Using type billing.".to_owned()
            ),
            (
                "//app/lib:lib_without_gson".to_owned(),
                "package com.google.gson does not exist".to_owned()
            ),
        ]
    );
    assert_eq!(manifest.coverage, vec!["//app/..."]);
    assert_eq!(manifest.covered, vec!["app/lib/Lib.java"]);
}

#[test]
fn manifest_generate_defaults_off_and_leads_the_required_probes() {
    let mut json = probe_manifest_json();
    let off = parse_manifest(&json.to_string(), Path::new("/")).unwrap();
    assert!(!off.generate);
    assert_eq!(required_probes(&off, Os::Linux)[0].0, "fetch");
    json["generate"] = json!(true);
    let on = parse_manifest(&json.to_string(), Path::new("/")).unwrap();
    assert!(on.generate);
    let required = required_probes(&on, Os::Linux);
    assert_eq!(required[0].0, "dx_generate");
    assert_eq!(required[0].3, Net::Allowed);
    assert_eq!(required[1].0, "fetch");
}

#[test]
fn manifest_rejects_bad_failures_and_coverage() {
    let cases: Vec<(&str, Value, &str)> = vec![
        ("failures", json!({"app:x": "m"}), "must be a //label"),
        ("failures", json!({"//app:x": ""}), "non-empty marker"),
        ("failures", json!({"//app:x": 3u64}), "non-empty marker"),
        ("failures", json!([]), "failures must be a map"),
        (
            "failures",
            json!({"//app:x.y": "m", "//app:x_y": "m"}),
            "share the probe name fails___app_x_y",
        ),
        ("coverage", json!(["-//app/..."]), "positive //pattern"),
        ("coverage", json!(["app/..."]), "positive //pattern"),
        ("coverage", json!([]), "set together"),
        ("covered", json!([]), "set together"),
        ("covered", json!(["../Lib.java"]), "inside the workspace"),
        ("covered", json!(["app/Other.java"]), "not a consumer file"),
    ];
    for (key, bad, want) in cases {
        let mut text = probe_manifest_json();
        text[key] = bad;
        let err = parse_manifest(&text.to_string(), Path::new("/")).unwrap_err();
        assert!(err.contains(want), "{key}: {err}");
    }
    let mut missing = probe_manifest_json();
    let _unused3 = missing.as_object_mut().unwrap().remove("covered");
    let err = parse_manifest(&missing.to_string(), Path::new("/")).unwrap_err();
    assert_eq!(err, "manifest field covered must be a list");
}

#[test]
fn failure_probe_names_are_sanitized() {
    assert_eq!(
        failure_probe_name("//examples/java-app/cli:cli_indirect"),
        "fails___examples_java-app_cli_cli_indirect"
    );
    assert_eq!(failure_probe_name("//a b:c.d"), "fails___a_b_c_d");
}

#[test]
fn owned_prefixes_map_patterns_to_packages() {
    let patterns: Vec<String> = ["//a/b/...", "//a/c:t", "//d", "//...", "//:all"]
        .map(str::to_owned)
        .to_vec();
    assert_eq!(
        owned_prefixes(&patterns),
        vec!["a/b/", "a/c/", "d/", "", ""]
    );
}

#[test]
fn coverage_sources_count_found_and_hit_lines() {
    assert_eq!(
        coverage_sources(OWNED_LCOV).unwrap(),
        vec![
            CoveredSource {
                path: "app/lib/Lib.java".to_owned(),
                lines_found: 2,
                lines_hit: 1,
            },
            CoveredSource {
                path: "bazel-out/k8-fastbuild/bin/app/lib/BuildInfo.java".to_owned(),
                lines_found: 1,
                lines_hit: 0,
            },
        ]
    );
    let _error8 = coverage_sources("DA:1,1\n").expect_err("expected an error");
}

#[test]
fn coverage_accepts_owned_sources_and_generated_files() {
    let manifest = probe_manifest();
    check_coverage(&coverage_sources(OWNED_LCOV).unwrap(), &manifest).unwrap();
}

#[test]
fn coverage_rejects_foreign_missing_or_unhit_sources() {
    let manifest = probe_manifest();
    let check = |extra: &str| {
        check_coverage(
            &coverage_sources(&format!("{OWNED_LCOV}{extra}")).unwrap(),
            &manifest,
        )
        .unwrap_err()
    };
    assert!(check("SF:app/lib/gson.jar\nDA:1,1\nend_of_record\n").contains("non-source"));
    assert!(check("SF:app/lib/Lib.class\nDA:1,1\nend_of_record\n").contains("non-source"));
    assert!(check("SF:external/gson/Gson.java\nDA:1,1\nend_of_record\n").contains("non-source"));
    assert!(check("SF:/abs/Lib.java\nDA:1,1\nend_of_record\n").contains("non-source"));
    assert!(check("SF:other/Lib.java\nDA:1,1\nend_of_record\n").contains("outside"));
    let unhit = "SF:app/lib/Lib.java\nDA:1,0\nend_of_record\n";
    let unhit_err = check_coverage(&coverage_sources(unhit).unwrap(), &manifest).unwrap_err();
    assert!(
        unhit_err.contains("no hit lines in app/lib/Lib.java"),
        "{unhit_err}"
    );
    let other = "SF:app/lib/Other.java\nDA:1,1\nend_of_record\n";
    let other_err = check_coverage(&coverage_sources(other).unwrap(), &manifest).unwrap_err();
    assert!(other_err.contains("misses app/lib/Lib.java"), "{other_err}");
    let empty_err = check_coverage(&[], &manifest).unwrap_err();
    assert!(empty_err.contains("no source files"), "{empty_err}");
}

fn probe_evidence(manifest: &Manifest) -> Value {
    let mut evidence = good_evidence();
    evidence["qualification"] = json!(manifest.label);
    evidence["languages"] = json!(manifest.languages);
    let probes = evidence["probes"].as_array_mut().unwrap();
    probes.push(probe_record("fetch_coverage", "pass", "", "allowed", &[]));
    probes.push(probe_record("coverage", "pass", "", "denied", &[]));
    for name in DX_PROBES {
        probes.push(probe_record(name, "pass", "", "denied", &[]));
    }
    for entry in &manifest.failures {
        let (label, marker) = (&entry.0, &entry.1);
        probes.push(probe_record(
            &failure_probe_name(label),
            "fail",
            marker,
            "denied",
            &["build", "--", label],
        ));
    }
    evidence["coverage"] = json!({
        "report": "coverage.lcov",
        "sources": [{"path": "app/lib/Lib.java", "lines_found": 2u64, "lines_hit": 1u64}],
    });
    evidence
}

fn without_probe(evidence: &Value, name: &str) -> Value {
    let mut out = evidence.clone();
    out["probes"]
        .as_array_mut()
        .unwrap()
        .retain(|probe| probe["name"] != name);
    out
}

fn probe_mut<'a>(evidence: &'a mut Value, name: &str) -> &'a mut Value {
    evidence["probes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|probe| probe["name"] == name)
        .unwrap()
}

#[test]
fn verify_accepts_complete_failure_and_coverage_evidence() {
    let manifest = probe_manifest();
    verify_evidence(&probe_evidence(&manifest), "abc123", &manifest).unwrap();
}

#[test]
fn verify_requires_every_failure_probe() {
    let manifest = probe_manifest();
    let evidence = probe_evidence(&manifest);
    let name = "fails___app_cli_cli_indirect";
    let err = verify_evidence(&without_probe(&evidence, name), "abc123", &manifest).unwrap_err();
    assert!(
        err.contains(&format!("missing required probe {name}")),
        "{err}"
    );
    let mut wrong = evidence.clone();
    probe_mut(&mut wrong, name)["marker"] = json!("cannot find symbol");
    let wrong_err = verify_evidence(&wrong, "abc123", &manifest).unwrap_err();
    assert!(wrong_err.contains("recorded expect"), "{wrong_err}");
    let mut online = evidence.clone();
    probe_mut(&mut online, name)["network"] = json!("allowed");
    let online_err = verify_evidence(&online, "abc123", &manifest).unwrap_err();
    assert!(online_err.contains("ran with network"), "{online_err}");
    let mut elsewhere = evidence;
    probe_mut(&mut elsewhere, name)["argv"] = json!(["build", "--", "//app:other"]);
    let elsewhere_err = verify_evidence(&elsewhere, "abc123", &manifest).unwrap_err();
    assert!(
        elsewhere_err.contains("did not build //app/cli:cli_indirect"),
        "{elsewhere_err}"
    );
}

#[test]
fn verify_requires_coverage_probes_and_owned_sources() {
    let manifest = probe_manifest();
    let evidence = probe_evidence(&manifest);
    for name in [
        "coverage",
        "fetch_coverage",
        "dx_generate_check",
        "dx_coverage",
    ] {
        let err =
            verify_evidence(&without_probe(&evidence, name), "abc123", &manifest).unwrap_err();
        assert!(
            err.contains(&format!("missing required probe {name}")),
            "{err}"
        );
    }
    let mut online = evidence.clone();
    probe_mut(&mut online, "dx_coverage")["network"] = json!("allowed");
    let online_err = verify_evidence(&online, "abc123", &manifest).unwrap_err();
    assert!(online_err.contains("ran with network"), "{online_err}");
    let mut jar = evidence.clone();
    jar["coverage"]["sources"]
        .as_array_mut()
        .unwrap()
        .push(json!({"path": "app/lib/gson.jar", "lines_found": 1u64, "lines_hit": 1u64}));
    let jar_err = verify_evidence(&jar, "abc123", &manifest).unwrap_err();
    assert!(
        jar_err.contains("non-source file app/lib/gson.jar"),
        "{jar_err}"
    );
    let mut unrecorded = evidence;
    unrecorded["coverage"] = json!(null);
    let unrecorded_err = verify_evidence(&unrecorded, "abc123", &manifest).unwrap_err();
    assert!(
        unrecorded_err.contains("no coverage sources"),
        "{unrecorded_err}"
    );
}

#[test]
fn verify_keeps_the_base_probe_set_without_failures_or_coverage() {
    let manifest = cpp_rust();
    assert!(manifest.failures.is_empty() && manifest.coverage.is_empty());
    let names: Vec<String> = required_probes(&manifest, Os::Linux)
        .into_iter()
        .map(|(name, ..)| name)
        .collect();
    assert_eq!(
        names,
        REQUIRED_PROBES
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>()
    );
    verify(&good_evidence()).unwrap();
}

#[test]
fn a_manifest_fragment_is_optional() {
    let mut text = json!({
        "label": "//tools/testing/hermetic:c_fixture",
        "languages": ["c"],
        "module": "m",
        "repo_name": "rules_dx",
        "workspace_dir": "ws",
        "patterns": ["//..."],
        "failures": {},
        "coverage": [],
        "covered": [],
        "files": [],
        "module_fragment": "",
        "dx": "d",
        "module_file": "MODULE.bazel",
        "bazelversion": ".bazelversion",
    });
    let manifest = parse_manifest(&text.to_string(), Path::new("/")).unwrap();
    assert_eq!(manifest.module_fragment, None);
    text["module_fragment"] = json!("f");
    let with_fragment = parse_manifest(&text.to_string(), Path::new("/")).unwrap();
    assert_eq!(with_fragment.module_fragment, Some(PathBuf::from("/f")));
}

fn c_fixture() -> Manifest {
    manifest_for("//tools/testing/hermetic:c_fixture", &["c"])
}

fn c_fixture_evidence() -> Value {
    let manifest = c_fixture();
    let mut evidence = good_evidence();
    evidence["qualification"] = json!(manifest.label);
    evidence["languages"] = json!(["c"]);
    evidence
}

#[test]
fn c_evidence_needs_a_native_artifact_machine() {
    let manifest = c_fixture();
    verify_evidence(&c_fixture_evidence(), "abc123", &manifest).unwrap();
    let mut foreign = c_fixture_evidence();
    foreign["artifacts"][0]["machine"] = json!(null);
    foreign["target"]["machines"] = json!([]);
    assert!(
        verify_evidence(&foreign, "abc123", &manifest)
            .unwrap_err()
            .contains("no native artifact machine")
    );
}

#[test]
fn macos_profile_denies_network_except_loopback() {
    let isolation = Isolation::default();
    assert_eq!(
        isolation.macos_profile(Net::Allowed),
        "(version 1)(allow default)"
    );
    let denied = isolation.macos_profile(Net::Denied);
    assert!(denied.contains("(deny network*)"));
    assert!(denied.contains("localhost:*"));
    let command = isolation.macos_command(Net::Denied, &["/bin/true".to_owned()]);
    assert_eq!(command.get_program(), "/usr/bin/sandbox-exec");
    let args: Vec<_> = command
        .get_args()
        .map(|item| item.to_string_lossy().into_owned())
        .collect();
    assert_eq!(args[0], "-p");
    assert_eq!(args[2..], ["--", "/bin/true"]);
}

#[test]
fn macos_profile_hides_planned_paths_even_with_network_allowed() {
    let isolation = Isolation {
        tools: vec![PathBuf::from("/nonexistent/bin/cc")],
        sdk_dirs: vec![PathBuf::from("/nonexistent/sdk")],
        home_dirs: vec![PathBuf::from("/nonexistent/ho\"me")],
        home_files: vec![PathBuf::from("/nonexistent/.netrc")],
        ..Isolation::default()
    };
    let profile = isolation.macos_profile(Net::Allowed);
    assert!(!profile.contains("deny network"));
    assert!(profile.contains("(deny file-read* (subpath \"/nonexistent/sdk\"))"));
    assert!(profile.contains("(deny file-read* (subpath \"/nonexistent/ho\\\"me\"))"));
    assert!(profile.contains("(deny file-read* (literal \"/nonexistent/.netrc\"))"));
    assert!(profile.contains("(deny process-exec (literal \"/nonexistent/bin/cc\"))"));
}

#[test]
fn windows_command_runs_the_launcher_with_grants_and_network_flag() {
    let isolation = Isolation {
        launcher: PathBuf::from("appcontainer_run.exe"),
        grants: vec![PathBuf::from("C:\\q\\work"), PathBuf::from("C:\\tools")],
        denies: vec![PathBuf::from("C:\\q\\secret")],
        ..Isolation::default()
    };
    let inner = ["cmd.exe".to_owned(), "/c".to_owned()];
    let args = |net| -> Vec<String> {
        let command = isolation.windows_command(net, &inner);
        assert_eq!(command.get_program(), "appcontainer_run.exe");
        command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    };
    let pairs = |values: &[String], flag: &str| -> Vec<String> {
        values
            .windows(2)
            .filter(|pair| pair[0] == flag)
            .map(|pair| pair[1].clone())
            .collect()
    };
    let denied = args(Net::Denied);
    let name = &pairs(&denied, "--name")[0];
    assert!(name.starts_with("dx-hermetic-"), "{denied:?}");
    assert_eq!(pairs(&denied, "--grant"), ["C:\\q\\work", "C:\\tools"]);
    assert_eq!(pairs(&denied, "--deny"), ["C:\\q\\secret"]);
    assert!(!denied.iter().any(|arg| arg == "--net"), "{denied:?}");
    let split = denied.iter().position(|arg| arg == "--").unwrap();
    assert_eq!(denied[split + 1..], ["cmd.exe", "/c"]);
    let allowed = args(Net::Allowed);
    assert!(allowed.iter().any(|arg| arg == "--net"), "{allowed:?}");
    assert_ne!(pairs(&allowed, "--name")[0], *name);
}

#[test]
fn windows_runs_in_a_group_leave_the_acls_to_the_groups() {
    let isolation = Isolation {
        launcher: PathBuf::from("appcontainer_run.exe"),
        grants: vec![
            PathBuf::from(r"\\?\C:\q\work"),
            PathBuf::from(r"\\?\UNC\h\s\work"),
        ],
        denies: vec![
            PathBuf::from("C:\\q\\secret"),
            PathBuf::from(r"\\?\UNC\h\s\secret"),
        ],
        group: Some("dxh-7".to_owned()),
        ..Isolation::default()
    };
    let args = |command: Command| -> Vec<String> {
        command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    };
    let run = args(isolation.windows_command(Net::Denied, &["cmd.exe".to_owned()]));
    assert_eq!(
        run[2..],
        ["--backend", "user", "--group", "dxh-7", "--", "cmd.exe"]
    );
    let setup = args(isolation.windows_group_command("--setup-group", "dxh-7"));
    assert_eq!(
        setup,
        [
            "--backend",
            "user",
            "--setup-group",
            "dxh-7",
            "--grant",
            "C:\\q\\work",
            "--grant",
            r"\\h\s\work"
        ]
    );
    let host = args(isolation.windows_host_command("--ensure-host-denies"));
    assert_eq!(
        host,
        [
            "--backend",
            "user",
            "--ensure-host-denies",
            "--deny",
            "C:\\q\\secret",
            "--deny",
            r"\\h\s\secret"
        ]
    );
}

#[test]
fn cache_miss_marker_follows_the_host_os() {
    assert_eq!(miss_marker(Os::Linux), MISS_MARKER);
    assert_eq!(miss_marker(Os::Macos), MACOS_DENIED_MARKER);
    assert_eq!(miss_marker(Os::Windows), MISS_MARKER);
}

#[test]
fn markers_follow_the_host_os() {
    assert_eq!(
        markers(Os::Linux),
        (AMBIENT_MARKER, NETWORK_MARKER, HOME_MARKER)
    );
    assert_eq!(
        markers(Os::Macos),
        (
            "Operation not permitted",
            "Operation not permitted",
            HOME_MARKER
        )
    );
    assert_eq!(
        markers(Os::Windows),
        (AMBIENT_MARKER, WINDOWS_DENIED_MARKER, HOME_MARKER)
    );
    assert_eq!(
        probe_expectation("network", Os::Macos).1,
        "Operation not permitted"
    );
    assert_eq!(probe_expectation("network", Os::Linux).1, NETWORK_MARKER);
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
fn macos_evidence_is_checked_against_macos_markers() {
    let manifest = cpp_rust();
    let mut evidence = good_evidence();
    evidence["exec"]["os"] = json!("macos");
    evidence["host"]["os"] = json!("macos");
    for probe in evidence["probes"].as_array_mut().unwrap() {
        let name = probe["name"].as_str().unwrap().to_owned();
        probe["marker"] = json!(probe_expectation(&name, Os::Macos).1);
    }
    verify_evidence(&evidence, "abc123", &manifest).unwrap();
    let mut stale = evidence.clone();
    stale["exec"]["os"] = json!("linux");
    assert!(verify_evidence(&stale, "abc123", &manifest).is_err());
    let linux = good_evidence();
    verify_evidence(&linux, "abc123", &manifest).expect("expected success");
}

#[test]
fn windows_tool_dirs_lists_python_node_jdk_and_llvm() {
    let scratch = dx_test_scratch::tempdir("dx-hermetic-win");
    let root = scratch.path().to_path_buf();
    let pf = root.join("pf");
    let local = root.join("local");
    for dir in [
        pf.join("Python312"),
        pf.join("nodejs"),
        pf.join("Java").join("jdk-21").join("bin"),
        pf.join("LLVM").join("bin"),
        pf.join("Eclipse Adoptium").join("jdk-17").join("bin"),
        local.join("Programs").join("Python").join("Python311"),
        pf.join("Other"),
    ] {
        fs::create_dir_all(&dir).unwrap();
    }
    let dirs = windows_tool_dirs(Some(&pf), Some(&local));
    let canon = |path: PathBuf| canonical(&path).unwrap();
    let want = [
        canon(pf.join("Python312")),
        canon(pf.join("Java").join("jdk-21").join("bin")),
        canon(pf.join("Eclipse Adoptium").join("jdk-17").join("bin")),
        canon(pf.join("nodejs")),
        canon(pf.join("LLVM").join("bin")),
        canon(local.join("Programs").join("Python").join("Python311")),
    ];
    assert_eq!(dirs, want);
    assert_eq!(windows_tool_dirs(None, None), Vec::<PathBuf>::new());
}

#[test]
fn canonical_paths_have_no_verbatim_prefix() {
    let scratch = dx_test_scratch::tempdir("dx-hermetic-canonical");
    let dir = scratch.path().to_path_buf();
    let real = canonical(&dir).unwrap();
    assert_eq!(dx_path::without_verbatim(&real), real);
    assert!(canonical(&dir.join("dx-hermetic-missing-path")).is_none());
}

#[test]
fn windows_leak_package_uses_powershell_and_keeps_the_markers() {
    let build = leaks_build_windows("python");
    assert!(build.contains("cmd_ps = \"python --version | Out-File"));
    assert!(build.contains("dx-hermetic: home config absent"));
    assert!(build.contains("TcpClient('1.1.1.1', 443)"));
    assert!(build.contains("os error "));
    assert!(!build.contains("/dev/tcp"));
    assert_eq!(build.matches("\"manual\"").count(), 3);
    assert!(build.contains("\"requires-network\""));
}

#[test]
fn action_path_is_system_only() {
    assert_eq!(
        action_path(
            Os::Windows,
            Some(r"D:\Win"),
            Some(Path::new(r"C:\q\shims")),
            Path::new(""),
        ),
        r"D:\Win\System32;D:\Win;D:\Win\System32\WindowsPowerShell\v1.0;C:\q\shims"
    );
    assert_eq!(
        action_path(Os::Windows, None, None, Path::new("")),
        r"C:\Windows\System32;C:\Windows;C:\Windows\System32\WindowsPowerShell\v1.0"
    );
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(
            action_path(os, Some(r"D:\Win"), None, Path::new("/q/applets")),
            "/q/applets"
        );
    }
}

#[test]
fn shim_and_its_name_follow_the_os() {
    assert!(shim(Os::Windows).starts_with("@echo off\r\n"));
    assert!(shim(Os::Windows).ends_with("exit /b 97\r\n"));
    assert_eq!(shim_name(Os::Windows), "ambient-tool.cmd");
    for os in [Os::Linux, Os::Macos] {
        assert!(shim(os).starts_with("#!/bin/sh\n"));
        assert!(shim(os).ends_with("exit 97\n"));
        assert_eq!(shim_name(os), "ambient-tool");
    }
    for os in [Os::Linux, Os::Macos, Os::Windows] {
        assert!(shim(os).contains(AMBIENT_MARKER), "{os:?}");
    }
}

#[test]
fn preflight_argv_follows_the_os() {
    assert_eq!(preflight_argv(Os::Windows), ["cmd.exe", "/c", "exit 0"]);
    assert_eq!(preflight_argv(Os::Macos), ["/usr/bin/true"]);
    assert_eq!(preflight_argv(Os::Linux), ["/bin/true"]);
}

#[test]
fn network_evidence_follows_the_os() {
    assert_eq!(
        network_evidence(Os::Macos),
        "sandbox-exec profile, loopback only"
    );
    assert_eq!(
        network_evidence(Os::Windows),
        "AppContainer without network capabilities"
    );
    assert_eq!(
        network_evidence(Os::Linux),
        "fresh network namespace with loopback only"
    );
}

#[test]
fn shell_flag_is_only_passed_on_windows() {
    let bash = Path::new(r"C:\msys64\usr\bin\bash.exe");
    assert_eq!(
        shell_flag(Some(bash), Os::Windows).as_deref(),
        Some(r"--shell_executable=C:\msys64\usr\bin\bash.exe")
    );
    assert_eq!(shell_flag(None, Os::Windows), None);
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(shell_flag(Some(bash), os), None);
    }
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
fn windows_msvc_denies_lists_the_existing_visual_studio_and_sdk_trees() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let pf = dir.path().join("pf");
    let pf86 = dir.path().join("pf86");
    for path in [
        pf86.join("Microsoft Visual Studio"),
        pf86.join("Windows Kits"),
        pf86.join("Microsoft SDKs"),
        pf.join("Microsoft Visual Studio"),
        pf.join("Other"),
    ] {
        fs::create_dir_all(&path).unwrap();
    }
    assert_eq!(
        windows_msvc_denies(Some(&pf), Some(&pf86)),
        [
            pf86.join("Microsoft Visual Studio"),
            pf.join("Microsoft Visual Studio"),
            pf86.join("Windows Kits"),
            pf86.join("Microsoft SDKs"),
        ]
    );
    assert_eq!(
        windows_msvc_denies(Some(&pf), Some(&pf)),
        [pf.join("Microsoft Visual Studio")]
    );
    assert_eq!(windows_msvc_denies(None, None), Vec::<PathBuf>::new());
}

#[test]
fn manifest_is_msvc_only_for_the_msvc_compiler() {
    let mut manifest = manifest_for("//q:cpp", &["cpp"]);
    assert!(!manifest.is_msvc());
    manifest.compiler = Some(("gcc".to_owned(), "GCC 16".to_owned()));
    assert!(!manifest.is_msvc());
    manifest.compiler = Some(("msvc".to_owned(), "19.44".to_owned()));
    assert!(manifest.is_msvc());
}

#[test]
fn windows_passthrough_drops_bazel_vc_when_visual_studio_is_denied() {
    let open = windows_passthrough(false);
    assert!(open.contains(&"BAZEL_VC") && open.contains(&"BAZEL_VC_FULL_VERSION"));
    let denied = windows_passthrough(true);
    assert!(!denied.iter().any(|key| key.starts_with("BAZEL_VC")));
    assert!(denied.contains(&"BAZEL_LLVM") && denied.contains(&"SystemRoot"));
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
fn windows_bash_prefers_bazel_sh_then_the_first_existing_candidate() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let file = |name: &str| {
        let path = dir.path().join(name);
        fs::write(&path, "").unwrap();
        path
    };
    let own = file("own-bash.exe");
    let msys = file("msys-bash.exe");
    let git = file("git-bash.exe");
    let missing = dir.path().join("missing-bash.exe");
    let root = dir.path().join("Windows");
    fs::create_dir_all(&root).unwrap();
    let stub = root.join("bash.exe");
    fs::write(&stub, "").unwrap();
    let system_root = root.to_string_lossy().to_uppercase();
    let candidates = [missing.clone(), msys.clone(), git];
    assert_eq!(
        windows_bash(Some(&own), &system_root, &candidates),
        Some(own)
    );
    assert_eq!(
        windows_bash(Some(&stub), &system_root, &candidates),
        Some(msys.clone())
    );
    assert_eq!(windows_bash(None, &system_root, &candidates), Some(msys));
    assert_eq!(windows_bash(Some(&missing), &system_root, &[stub]), None);
}

#[test]
fn rename_preset_points_the_preset_at_the_consumer_repo_name() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let layer = dir.path().join(dx_preset::PRESET_FILE);
    fs::create_dir_all(layer.parent().unwrap()).unwrap();
    fs::write(
        &layer,
        "common:windows --extra_execution_platforms=@rules_dx//tools/platforms:windows_msvc_host,@rules_dx//tools/platforms:host\n",
    )
    .unwrap();
    rename_preset(dir.path(), "my_dx").unwrap();
    assert_eq!(
        fs::read_to_string(&layer).unwrap(),
        "common:windows --extra_execution_platforms=@my_dx//tools/platforms:windows_msvc_host,@my_dx//tools/platforms:host\n"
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
fn isolation_check_script_probes_each_deny_and_bash_in_one_file() {
    let denies = [
        (PathBuf::from(r"C:\Program Files (x86)\Windows Kits"), true),
        (PathBuf::from(r"C:\a&b\secret.txt"), false),
    ];
    let script =
        isolation_check_script(&denies, Some(Path::new(r"C:\msys64\usr\bin\bash.exe"))).unwrap();
    assert_eq!(
        script,
        "@echo off\r\n\
         dir /b \"C:\\Program Files (x86)\\Windows Kits\" >nul 2>&1 && echo READABLE C:\\Program Files (x86)\\Windows Kits\r\n\
         type \"C:\\a&b\\secret.txt\" >nul 2>&1 && echo READABLE C:\\a^&b\\secret.txt\r\n\
         \"C:\\msys64\\usr\\bin\\bash.exe\" -c \"exit 0\"\r\n\
         echo BASH %ERRORLEVEL%\r\n\
         echo DONE\r\n\
         exit /b 0\r\n"
    );
    assert_eq!(
        isolation_check_script(&[], None).unwrap(),
        "@echo off\r\necho DONE\r\nexit /b 0\r\n"
    );
    let err = isolation_check_script(&[(PathBuf::from(r"C:\100%\x"), true)], None).unwrap_err();
    assert!(err.contains("contains %"), "{err}");
}

#[test]
fn isolation_check_result_reports_the_first_failure() {
    let outcome = |exit: i32, stdout: &str| Outcome {
        exit,
        stdout: stdout.to_owned(),
        stderr: " why \n".to_owned(),
    };
    let bash = Path::new(r"C:\msys64\usr\bin\bash.exe");
    let launch = isolation_check_result(&outcome(5i32, ""), Some(bash)).unwrap_err();
    assert!(
        launch.starts_with("namespace isolation is unavailable on this host (exit 5): why;"),
        "{launch}"
    );
    let unfinished = isolation_check_result(&outcome(0i32, "BASH 0\r\n"), Some(bash)).unwrap_err();
    assert!(
        unfinished.starts_with("namespace isolation is unavailable"),
        "{unfinished}"
    );
    let readable = isolation_check_result(
        &outcome(0i32, "READABLE C:\\VS\r\nBASH 127\r\nDONE\r\n"),
        Some(bash),
    );
    assert_eq!(
        readable.unwrap_err(),
        r"C:\VS is still readable inside the isolation"
    );
    let no_bash = isolation_check_result(&outcome(0i32, "BASH 127\r\nDONE\r\n"), Some(bash));
    assert_eq!(
        no_bash.unwrap_err(),
        r"the isolated account cannot run C:\msys64\usr\bin\bash.exe (exit 127): why"
    );
    assert_eq!(
        isolation_check_result(&outcome(0i32, "BASH 0\r\nDONE\r\n"), Some(bash)),
        Ok(())
    );
    assert_eq!(
        isolation_check_result(&outcome(0i32, "DONE\r\n"), None),
        Ok(())
    );
}

#[test]
fn lock_differs_accepts_the_same_lock() {
    assert!(!lock_differs("{\"a\": 1}\n", "{\"a\": 1}\n"));
}

#[test]
fn lock_differs_reports_a_different_lock() {
    assert!(lock_differs("{\"a\": 1}\n", "{\"a\": 2}\n"));
}

#[test]
fn lock_differs_ignores_crlf() {
    assert!(!lock_differs("a\r\nb\r\n", "a\nb\n"));
}

fn fetch_fails_fixture() -> (Manifest, Value) {
    let mut json = probe_manifest_json();
    json["fetch_fails"] = json!(true);
    json["coverage"] = json!([]);
    json["covered"] = json!([]);
    let manifest = parse_manifest(&json.to_string(), Path::new("/")).unwrap();
    let probes: Vec<Value> = manifest
        .failures
        .iter()
        .map(|entry| {
            let (label, marker) = (&entry.0, &entry.1);
            probe_record(
                &failure_probe_name(label),
                "fail",
                marker,
                "denied",
                &["build", "--", label],
            )
        })
        .collect();
    let mut evidence = good_evidence();
    evidence["qualification"] = json!(manifest.label);
    evidence["languages"] = json!(manifest.languages);
    evidence["probes"] = json!(probes);
    evidence["downloads"] = json!([]);
    (manifest, evidence)
}

#[test]
fn fetch_fails_needs_only_the_failure_probes() {
    let (manifest, evidence) = fetch_fails_fixture();
    assert!(manifest.fetch_fails);
    verify_evidence(&evidence, "abc123", &manifest).unwrap();
}

#[test]
fn fetch_fails_rejects_a_download() {
    let (manifest, mut evidence) = fetch_fails_fixture();
    evidence["downloads"] = json!([["https://example.com/a.tar.xz", "00"]]);
    let err = verify_evidence(&evidence, "abc123", &manifest).unwrap_err();
    assert!(err.contains("downloaded"), "{err}");
}

#[test]
fn accepted_licenses_reads_the_fragment_tags() {
    let fragment = "dx_licenses = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\ndx_licenses.accept(ids = [\"a\", \"b-c\"])\n";
    assert_eq!(accepted_licenses(fragment), ["a", "b-c"]);
    assert_eq!(
        accepted_licenses("msvc = use_extension(\"x\", \"msvc\")\n"),
        Vec::<String>::new()
    );
}

#[test]
fn without_license_tags_drops_the_license_declarations() {
    let fragment = "dx_licenses = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\ndx_licenses.accept(ids = [\"a\"])\nnpm = 1\n";
    assert_eq!(without_license_tags(fragment), "npm = 1\n");
}

#[test]
fn mod_probes_carry_no_build_flags() {
    let session = fixture_session();
    let probe = Probe {
        command: "mod",
        targets: vec!["show_repo".to_owned(), "@@a+".to_owned()],
        extra: vec!["--output=streamed_jsonproto".to_owned()],
        ..fixture_probe()
    };
    let argv = session.bazel_tail(&probe);
    for flag in ACTION_FLAGS {
        assert!(!argv.iter().any(|arg| arg == flag), "{flag} in {argv:?}");
    }
    assert!(
        !argv.iter().any(|arg| arg.starts_with("--platforms=")),
        "{argv:?}"
    );
    assert!(
        !argv
            .iter()
            .any(|arg| arg.starts_with("--shell_executable=")),
        "{argv:?}"
    );
    assert!(
        argv.iter().any(|arg| arg == "--noshow_progress"),
        "{argv:?}"
    );
    assert!(argv.ends_with(&["--".to_owned(), "show_repo".to_owned(), "@@a+".to_owned()]));
}

#[test]
fn refetch_candidates_drop_local_path_overrides() {
    let module = "local_path_override(\n    module_name = \"rules_dx\",\n    path = \"/src\",\n)\n";
    let contexts = vec![
        "repository @@rules_dx+".to_owned(),
        "repository @@platforms+host_platform+host_platform".to_owned(),
    ];
    assert_eq!(
        refetch_candidates(contexts, module),
        ["repository @@platforms+host_platform+host_platform"]
    );
}

#[test]
fn show_repo_rules_reads_the_rule_of_each_repo() {
    let stdout = "{\"canonicalName\":\"platforms+host_platform+host_platform\",\"repoRuleName\":\"host_platform_repo\",\"repoRuleBzlLabel\":\"@@platforms//host:extension.bzl\",\"originalName\":\"host_platform\"}\nINFO: noise\n";
    let rules = show_repo_rules(stdout);
    assert_eq!(
        rules.get("platforms+host_platform+host_platform"),
        Some(&(
            "@@platforms//host:extension.bzl".to_owned(),
            "host_platform_repo".to_owned()
        ))
    );
    assert_eq!(rules.len(), 1);
}

#[test]
fn external_bzl_maps_a_label_into_external() {
    let external = Path::new("/o/external");
    assert_eq!(
        external_bzl(
            external,
            "@@rules_java+//toolchains:local_java_repository.bzl"
        ),
        Some(
            external
                .join("rules_java+")
                .join("toolchains")
                .join("local_java_repository.bzl")
        )
    );
    assert_eq!(external_bzl(external, "@@//a:b.bzl"), None);
    assert_eq!(external_bzl(external, "//a:b.bzl"), None);
}

#[test]
fn declares_local_rule_reads_the_local_attribute() {
    assert!(declares_local_rule(LOCAL_RULES, "host_platform_repo"));
    assert!(declares_local_rule(LOCAL_RULES, "alias"));
    assert!(!declares_local_rule(LOCAL_RULES, "configured"));
    assert!(!declares_local_rule(LOCAL_RULES, "pinned"));
    assert!(!declares_local_rule(LOCAL_RULES, "missing"));
    assert!(!declares_local_rule(LOCAL_RULES, "host_platform"));
}

#[test]
fn command_line_batches_stay_within_the_limit() {
    let args: Vec<String> = ["aaaa", "bbbb", "cccc", "dd"].map(str::to_owned).to_vec();
    assert_eq!(
        command_line_batches(10, &args, 20),
        [
            vec!["aaaa".to_owned(), "bbbb".to_owned()],
            vec!["cccc".to_owned(), "dd".to_owned()]
        ]
    );
    assert_eq!(command_line_batches(10, &args, 100).len(), 1);
    assert_eq!(command_line_batches(10, &[], 20), Vec::<Vec<String>>::new());
    assert_eq!(quoted_len("a b"), 8);
}

#[test]
fn run_accounts_fit_the_account_limit_and_differ() {
    let one = windows_run_account("dx-hermetic-1-0");
    assert_eq!(one.len(), 20);
    assert!(one.starts_with("dxh-"));
    assert_ne!(one, windows_run_account("dx-hermetic-1-1"));
    assert_eq!(one, windows_run_account("dx-hermetic-1-0"));
}

#[test]
fn tool_dirs_follow_the_os() {
    let unix: Vec<PathBuf> = TOOL_DIRS.iter().map(PathBuf::from).collect();
    assert_eq!(tool_dirs(Os::Linux), unix);
    assert_eq!(tool_dirs(Os::Macos), unix);
    assert_eq!(tool_dirs(Os::Windows), windows_host_dirs());
}

#[test]
fn sdk_candidates_follow_the_os() {
    assert_eq!(sdk_candidates(Os::Windows), windows_host_dirs());
    for os in [Os::Linux, Os::Macos] {
        let dirs = sdk_candidates(os);
        for fixed in SDK_DIRS {
            assert!(dirs.contains(&PathBuf::from(fixed)), "{os:?} {fixed}");
        }
    }
}

#[test]
fn host_paths_detect_uses_the_given_os() {
    for os in [Os::Linux, Os::Macos, Os::Windows] {
        let host = HostPaths::detect(os);
        assert_eq!(host.tool_dirs, tool_dirs(os), "{os:?}");
        assert_eq!(host.sdk_candidates, sdk_candidates(os), "{os:?}");
    }
}

#[test]
fn real_ids_are_zero_on_windows() {
    assert_eq!(real_ids(Os::Windows), Ok((0, 0)));
}

#[test]
fn plan_with_needs_ip_only_on_linux() {
    let mut fake = fake_host();
    fake.host.ip_candidates = vec![fake.dir.path().join("none/ip")];
    let shim = fake.dir.path().join("shim");
    assert_eq!(
        Isolation::plan_with(Os::Linux, &fake.host, &shim, &[], None).unwrap_err(),
        "namespace isolation needs ip from iproute2 to raise loopback"
    );
    for os in [Os::Macos, Os::Windows] {
        let isolation = Isolation::plan_with(os, &fake.host, &shim, &[], None).unwrap();
        assert_eq!(isolation.ip, PathBuf::new(), "{os:?}");
    }
}

#[test]
fn plan_with_computes_denies_only_on_windows() {
    let fake = fake_host();
    let shim = fake.dir.path().join("shim");
    let linux = Isolation::plan_with(Os::Linux, &fake.host, &shim, &[], None).unwrap();
    let macos = Isolation::plan_with(Os::Macos, &fake.host, &shim, &[], None).unwrap();
    let windows = Isolation::plan_with(Os::Windows, &fake.host, &shim, &[], None).unwrap();
    assert_eq!(linux.denies, Vec::<PathBuf>::new());
    assert_eq!(macos.denies, Vec::<PathBuf>::new());
    assert_eq!(windows.denies, windows.windows_denies());
}

#[test]
fn bazel_bin_links_an_exe_on_windows_and_writes_a_script_elsewhere() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-bazel-bin-");
    let mut session = fixture_session();
    session.root = dir.path().to_path_buf();
    session.bazel = dir.path().join("real-bazel");
    fs::write(&session.bazel, "bazel").unwrap();
    let output_root = dir.path().join("out");
    let windows_bin = session.bazel_bin(Os::Windows, &output_root).unwrap();
    assert_eq!(
        fs::read_to_string(windows_bin.join("bazel.exe")).unwrap(),
        "bazel"
    );
    assert!(!windows_bin.join("bazel").exists());
    for os in [Os::Linux, Os::Macos] {
        let bin = session.bazel_bin(os, &output_root).unwrap();
        let script = fs::read_to_string(bin.join("bazel")).unwrap();
        assert!(script.starts_with("#!/bin/sh\nexec "), "{os:?}: {script}");
    }
}

#[test]
fn windows_env_is_empty_off_windows() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-windows-env-");
    let mut session = fixture_session();
    session.root = dir.path().to_path_buf();
    let home = dir.path().join("home");
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(session.windows_env(os, &home, "p"), Vec::new(), "{os:?}");
    }
    let env = session.windows_env(Os::Windows, &home, "p");
    let keys: Vec<&str> = env.iter().take(6).map(|(key, _)| key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "HOME",
            "USERPROFILE",
            "PATH",
            "BAZELISK_HOME",
            "TEMP",
            "TMP"
        ]
    );
    assert!(dir.path().join("tmp").is_dir());
}

#[test]
fn external_dirs_follow_the_os() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-external-");
    let root = dir.path().join("out");
    fs::create_dir_all(root.join("base/external")).unwrap();
    fs::create_dir_all(root.join("empty")).unwrap();
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(
            external_dirs(os, &root),
            [root.join("base/external")],
            "{os:?}"
        );
    }
    assert_eq!(
        external_dirs(Os::Windows, &root),
        [PathBuf::from(windows_output_base(&root)).join("external")]
    );
}

#[test]
fn real_home_follows_the_os() {
    let profile = Some(PathBuf::from("profile"));
    let passwd = Some(PathBuf::from("passwd"));
    let home = Some(PathBuf::from("home"));
    assert_eq!(
        real_home(Os::Windows, profile.clone(), passwd.clone(), home.clone()),
        profile
    );
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(
            real_home(os, profile.clone(), passwd.clone(), home.clone()),
            passwd
        );
        assert_eq!(real_home(os, profile.clone(), None, home.clone()), home);
    }
}

#[test]
fn ambient_is_masked_covers_sdk_dirs_only_on_windows() {
    let tools = vec![PathBuf::from("/t/cc")];
    let sdks = vec![PathBuf::from("/sdk")];
    for os in [Os::Linux, Os::Macos, Os::Windows] {
        assert!(ambient_is_masked(os, &tools, &sdks, Path::new("/t/cc")));
        assert!(!ambient_is_masked(os, &tools, &sdks, Path::new("/o/cc")));
    }
    let inside = Path::new("/sdk/bin/node");
    assert!(ambient_is_masked(Os::Windows, &tools, &sdks, inside));
    assert!(!ambient_is_masked(Os::Linux, &tools, &sdks, inside));
    assert!(!ambient_is_masked(Os::Macos, &tools, &sdks, inside));
}

#[test]
fn ambient_shim_is_written_only_on_windows() {
    let dir = Path::new("/s");
    assert_eq!(
        ambient_shim_path(Os::Windows, dir, "gcc"),
        Some(dir.join("gcc.cmd"))
    );
    assert_eq!(ambient_shim_path(Os::Linux, dir, "gcc"), None);
    assert_eq!(ambient_shim_path(Os::Macos, dir, "gcc"), None);
}

#[test]
fn applets_dir_is_empty_on_windows_and_the_coreutils_parent_elsewhere() {
    let files = || vec![PathBuf::from("/a/b/coreutils")];
    assert_eq!(applets_dir(Os::Windows, Vec::new), Ok(PathBuf::new()));
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(applets_dir(os, files), Ok(PathBuf::from("/a/b")), "{os:?}");
        assert_eq!(
            applets_dir(os, Vec::new),
            Err("DX_COREUTILS is empty".to_owned()),
            "{os:?}"
        );
    }
}

#[test]
fn host_bash_is_resolved_only_on_windows() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-host-bash-");
    let bash = dir.path().join("bash.exe");
    fs::write(&bash, "").unwrap();
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(
            host_bash(os, Some(&bash), "C:", None, r"C:\Windows"),
            Ok(None),
            "{os:?}"
        );
    }
    assert_eq!(
        host_bash(Os::Windows, Some(&bash), "C:", None, r"C:\Windows"),
        Ok(Some(bash))
    );
    assert_eq!(
        host_bash(Os::Windows, None, "C:", None, r"C:\Windows"),
        Err("no MSYS bash: set BAZEL_SH".to_owned())
    );
}

#[test]
fn msvc_denies_apply_only_to_msvc_windows() {
    assert!(msvc_denies_apply(Os::Windows, true));
    assert!(!msvc_denies_apply(Os::Windows, false));
    assert!(!msvc_denies_apply(Os::Linux, true));
    assert!(!msvc_denies_apply(Os::Macos, true));
}

#[test]
fn host_msvc_denies_is_empty_off_windows() {
    assert_eq!(host_msvc_denies(Os::Linux, true), Vec::<PathBuf>::new());
    assert_eq!(host_msvc_denies(Os::Macos, true), Vec::<PathBuf>::new());
    assert_eq!(host_msvc_denies(Os::Windows, false), Vec::<PathBuf>::new());
}
