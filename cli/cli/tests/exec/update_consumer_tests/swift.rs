use super::harness::consumer_harness;
use super::harness::read_bytes;
use super::harness::run_with;
use super::harness::strings_of;
use crate::test_support::Harness;
use crate::update_live::ScriptRunner;

const SWIFT_MODULE: &str = "swiftpm = use_extension(\"@rules_dx//swift:extensions.bzl\", \"swiftpm\")\nswiftpm.lock(name = \"swiftpm\", lock = \"//apps/swift:swiftpm.lock.json\")\n";
const SWIFT_MANIFEST: &str = "apps/swift/Package.swift";
const SWIFT_PACKAGE: &str = "import PackageDescription\nlet package = Package(name: \"app\", dependencies: [\n    .package(url: \"https://github.com/apple/swift-argument-parser\", exact: \"1.8.2\"),\n    .package(url: \"https://github.com/apple/swift-log.git\", branch: \"main\"),\n], targets: [])\n";

fn swift_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, SWIFT_MODULE, true);
    harness.write_source(SWIFT_MANIFEST, SWIFT_PACKAGE);
    harness.write_source("apps/swift/swiftpm.lock.json", "{}");
    harness.write_source(
        "apps/swift/Package.resolved",
        "{\"pins\":[],\"version\":3}\n",
    );
    harness
}

#[test]
fn consumer_swiftpm_apply_edits_the_manifest_then_updates_the_pin() {
    let harness = swift_harness("swift-apply");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &[
            "update",
            "--apply",
            "swiftpm:swift-argument-parser",
            "1.9.0",
        ],
        &runner,
        &harness,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        String::from_utf8(read_bytes(&harness, SWIFT_MANIFEST)).expect("utf8"),
        SWIFT_PACKAGE.replace("exact: \"1.8.2\"", "exact: \"1.9.0\"")
    );
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 2, "{launches:?}");
    let argv = &launches[0].argv;
    assert_eq!(
        argv[argv.len() - 4..],
        strings_of(&["--", "package", "update", "swift-argument-parser"])[..],
        "{argv:?}"
    );
    let lock = &launches[1].argv;
    assert_eq!(
        lock[lock.len() - 4..lock.len() - 1],
        strings_of(&["@rules_dx//swift/private/tools/lock", "--", "--dir"])[..],
        "{lock:?}"
    );
}

#[test]
fn consumer_swiftpm_refusals_launch_nothing_and_keep_the_manifest() {
    let harness = swift_harness("swift-refuse");
    let before = read_bytes(&harness, SWIFT_MANIFEST);
    let runner = ScriptRunner::new(&[]);
    for package in ["swift-log", "missing"] {
        let (code, _, err) = run_with(
            &["update", "--apply", &format!("swiftpm:{package}"), "1.0.0"],
            &runner,
            &harness,
        );
        assert_ne!(code, 0i32, "{package}: {err}");
    }
    let (code, _, err) = run_with(
        &[
            "update",
            "--apply",
            "--frozen",
            "swiftpm:swift-argument-parser",
            "1.9.0",
        ],
        &runner,
        &harness,
    );
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("frozen_locked"), "{err}");
    assert_eq!(read_bytes(&harness, SWIFT_MANIFEST), before);
    assert!(runner.launches.borrow().is_empty());
}
