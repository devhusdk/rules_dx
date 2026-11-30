//! rules_swift declares its `toolchain()` targets in `//toolchains`, which loads no rules_swift
//! `.bzl` file, so resolving them in a build without Swift targets loads none of them.

fn labels(query_output: &str) -> Vec<&str> {
    query_output
        .lines()
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .collect()
}

fn rules_swift_bzl_files(buildfiles: &str) -> Vec<&str> {
    labels(buildfiles)
        .into_iter()
        .filter(|label| label.contains("rules_swift") && label.ends_with(".bzl"))
        .collect()
}

fn query_output(var: &str) -> String {
    dx_testing::read_text(&dx_testing::env_file(var))
}

#[test]
fn the_toolchains_package_declares_the_toolchains() {
    let toolchains = query_output("DX_RULES_SWIFT_TOOLCHAINS_TOOLCHAINS");
    assert!(!labels(&toolchains).is_empty(), "{toolchains}");
}

#[test]
fn the_implementation_package_declares_no_toolchain() {
    let toolchains = query_output("DX_RULES_SWIFT_IMPLEMENTATIONS_TOOLCHAINS");
    assert_eq!(labels(&toolchains), Vec::<&str>::new());
}

#[test]
fn the_toolchains_package_loads_no_rules_swift_bzl_file() {
    let buildfiles = query_output("DX_RULES_SWIFT_TOOLCHAINS_BUILDFILES");
    assert!(
        labels(&buildfiles)
            .iter()
            .any(|label| label.ends_with("//toolchains:BUILD")),
        "{buildfiles}"
    );
    assert_eq!(rules_swift_bzl_files(&buildfiles), Vec::<&str>::new());
}

#[test]
fn labels_skip_blank_lines() {
    assert_eq!(
        labels("\n@@a//:b\n  \n@@c//:d\n"),
        vec!["@@a//:b", "@@c//:d"]
    );
}

#[test]
fn rules_swift_bzl_files_ignore_build_files_and_other_modules() {
    let buildfiles = "@@rules_swift+//toolchains:BUILD\n\
        @@apple_support+//configs:platforms.bzl\n\
        @@rules_swift+//swift/toolchains:xcode_swift_toolchain.bzl\n";
    assert_eq!(
        rules_swift_bzl_files(buildfiles),
        vec!["@@rules_swift+//swift/toolchains:xcode_swift_toolchain.bzl"]
    );
}
