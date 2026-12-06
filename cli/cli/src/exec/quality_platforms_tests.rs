use super::test_support::*;
use dx_digest::blake3 as digest;
use quality_result::proto;
use quality_result::proto::FileSnapshot;

const HOSTS: [&str; 2] = ["windows_x86_64", "linux_arm64"];

fn platform_options(argv: &[String]) -> Vec<&str> {
    argv.iter()
        .filter_map(|arg| arg.strip_prefix("--platforms="))
        .collect()
}

fn lint_for_hosts(name: &str, tool: &str, path: &str, message: &str) -> (Harness, i32, String) {
    let mut harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    harness.write_source(path, "x\n");
    let result = harness.result_full(
        vec![Harness::diagnostic_with(
            i32::from(proto::Severity::Warning),
            tool,
            path,
            message,
            false,
        )],
        vec![],
        vec![],
        vec![FileSnapshot {
            path: path.to_owned(),
            digest: digest(b"x\n").to_vec(),
        }],
    );
    drop(harness.results.insert("//test:corpus".to_owned(), result));
    let (code, out, err) = harness.run(&[
        "lint",
        "--platforms=windows_x86_64,linux_arm64",
        "--output=json",
    ]);
    (harness, code, format!("{out}{err}"))
}

#[test]
fn lint_platforms_builds_once_per_host_and_reports_each_language_once() {
    for (lang, tool, path, message) in [
        ("rust", "clippy", "src/lib.rs", "needless borrow"),
        ("go", "govet", "cmd/main.go", "printf format mismatch"),
        ("cc", "clang-tidy", "src/main.cc", "use nullptr"),
    ] {
        let (harness, code, text) =
            lint_for_hosts(&format!("platforms-{lang}"), tool, path, message);
        assert_eq!(code, 1i32, "{lang}: {text}");
        let builds = harness.build_argv.borrow();
        assert_eq!(builds.len(), HOSTS.len(), "{lang}: {builds:?}");
        for (argv, host) in builds.iter().zip(HOSTS) {
            let options = platform_options(argv);
            assert_eq!(options.len(), 1, "{lang}: {argv:?}");
            assert!(
                options[0].ends_with(&format!("//tools/platforms:{host}")),
                "{lang}: {options:?}"
            );
        }
        let reported: Vec<&str> = text
            .lines()
            .filter(|line| line.contains("\"event\":\"diagnostic\"") && line.contains(message))
            .collect();
        assert_eq!(reported.len(), 1, "{lang}: {text}");
        assert!(reported[0].contains(tool), "{lang}: {text}");
    }
}

#[test]
fn lint_without_platforms_passes_no_platform_option() {
    let mut harness = Harness::new("platforms-absent");
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    assert_eq!(harness.run(&["lint", "--output=json"]).0, 0i32);
    let builds = harness.build_argv.borrow();
    assert_eq!(builds.len(), 1, "{builds:?}");
    assert!(platform_options(&builds[0]).is_empty(), "{builds:?}");
}

#[test]
fn lint_platforms_fails_when_one_host_build_fails() {
    let mut harness = Harness::new("platforms-build-fails");
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    harness.launch_codes = vec![0i32, 1i32];
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let (code, out, err) = harness.run(&[
        "lint",
        "--platforms=windows_x86_64,linux_arm64",
        "--output=json",
    ]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert_eq!(harness.build_argv.borrow().len(), HOSTS.len());
}
