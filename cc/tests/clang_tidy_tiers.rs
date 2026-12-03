use std::path::{Path, PathBuf};

const STRICT_CHECKS: &[&str] = &[
    "bugprone-*",
    "cert-*",
    "clang-analyzer-*",
    "concurrency-*",
    "cppcoreguidelines-*",
    "hicpp-exception-baseclass",
    "hicpp-multiway-paths-covered",
    "hicpp-signed-bitwise",
    "misc-*",
    "modernize-*",
    "performance-*",
    "portability-*",
    "readability-*",
    "-bugprone-throwing-static-initialization",
    "-cert-err58-cpp",
    "-clang-analyzer-security.insecureAPI.DeprecatedOrUnsafeBufferHandling",
    "-concurrency-mt-unsafe",
    "-cppcoreguidelines-owning-memory",
    "-cppcoreguidelines-pro-bounds-pointer-arithmetic",
    "-modernize-use-trailing-return-type",
];

const POLICY_FAMILIES: &[&str] = &[
    "abseil",
    "altera",
    "android",
    "boost",
    "darwin",
    "fuchsia",
    "google",
    "linuxkernel",
    "llvm",
    "llvmlibc",
    "mpi",
    "objc",
    "openmp",
    "zircon",
];

fn tier_file(name: &str) -> PathBuf {
    let srcdir = std::env::var("TEST_SRCDIR").expect("TEST_SRCDIR");
    let workspace = std::env::var("TEST_WORKSPACE").expect("TEST_WORKSPACE");
    Path::new(&srcdir)
        .join(workspace)
        .join("core/quality/tiers/clang_tidy")
        .join(name)
}

fn checks(name: &str) -> Vec<String> {
    let text = std::fs::read_to_string(tier_file(name)).expect("the tier file is readable");
    let body = text
        .split_once("Checks: >\n")
        .expect("the tier file has a Checks block")
        .1;
    body.split(',')
        .map(|entry| entry.trim().to_owned())
        .filter(|entry| !entry.is_empty())
        .collect()
}

fn warnings_as_errors(name: &str) -> String {
    std::fs::read_to_string(tier_file(name))
        .expect("the tier file is readable")
        .lines()
        .find_map(|line| line.strip_prefix("WarningsAsErrors:"))
        .expect("the tier file sets WarningsAsErrors")
        .trim()
        .to_owned()
}

#[test]
fn strict_is_the_useful_families_minus_the_documented_exclusions() {
    let expected: Vec<String> = STRICT_CHECKS
        .iter()
        .map(|entry| (*entry).to_owned())
        .collect();
    assert_eq!(checks("strict.clang-tidy"), expected);
}

#[test]
fn strict_enables_no_policy_family() {
    for entry in checks("strict.clang-tidy") {
        let family = entry
            .trim_start_matches('-')
            .split('-')
            .next()
            .unwrap_or("");
        assert!(
            !POLICY_FAMILIES.contains(&family) && entry != "*",
            "strict is limited to checks that find bugs or improve clarity: {entry}"
        );
    }
}

#[test]
fn both_tiers_fail_on_any_diagnostic() {
    for tier in ["standard.clang-tidy", "strict.clang-tidy"] {
        assert_eq!(warnings_as_errors(tier), "'*'", "{tier}");
    }
}

#[test]
fn standard_names_each_check_and_enables_no_family() {
    let standard = checks("standard.clang-tidy");
    assert!(!standard.is_empty());
    for entry in &standard {
        assert!(
            !entry.contains('*') && !entry.starts_with('-'),
            "standard lists only explicit checks: {entry}"
        );
    }
}
