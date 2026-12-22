"""Analysis tests that an iOS program is checked for its platform and oldest OS version, and that no other program is."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//apple/private/ios:cell.bzl", "APPLE_BUILD_HOST")
load("//core/modules:platforms.bzl", "MIN_OS_FLOOR")
load("//core/testing:binary_check.bzl", "program_subject", "validation_actions")

visibility("private")

_ANY_HOST = "ios_binary_check_any_host_toolchain"

_ANY_HOST_TOOLCHAINS = {"//command_line_option:extra_toolchains": [str(Label("//apple/tests:" + _ANY_HOST))]}

_XCODES = {"//command_line_option:xcode_version_config": str(Label("//apple/private/provisioning:managed_xcodes"))}

_OLDER_XCODE = "16.2.0.16C5032a"

_OLDER_XCODES = {"//command_line_option:xcode_version_config": str(Label("//apple/tests:older_xcodes"))}

_CASES = {
    "device": struct(
        checked = ["device/arm64", "iphoneos", "2", "arm64", "18.0"],
        min_os = {"ios": "18.0"},
        platform = "ios_arm64",
    ),
    "linux": struct(checked = [], min_os = None, platform = "linux_x86_64"),
    "macos": struct(checked = [], min_os = None, platform = "macos_arm64"),
    "simulator": struct(
        checked = ["simulator/arm64", "iphonesimulator", "7", "arm64", MIN_OS_FLOOR["ios"]],
        min_os = None,
        platform = "ios_sim_arm64",
    ),
}

def _checked_impl(ctx):
    env = analysistest.begin(ctx)
    checked = []
    for action in validation_actions(env):
        cell = action.argv.index("ios_binary") + 2
        checked.extend(action.argv[cell:cell + 5])
        if ctx.attr.xcode:
            asserts.equals(env, ctx.attr.xcode, action.argv[cell + 5])
    asserts.equals(env, ctx.attr.checked, checked)
    return analysistest.end(env)

def _checked_test(config_settings):
    return analysistest.make(
        _checked_impl,
        attrs = {
            "checked": attr.string_list(doc = "The cell, SDK, Mach-O platform, arch and oldest OS version the program is checked for."),
            "xcode": attr.string(doc = "The Xcode the program is checked with, or empty for any."),
        },
        config_settings = config_settings,
    )

_any_host_test = _checked_test(_XCODES | _ANY_HOST_TOOLCHAINS)

_unselected_xcode_test = _checked_test(_OLDER_XCODES | _ANY_HOST_TOOLCHAINS)

_registered_test = _checked_test(_XCODES)

def ios_binary_check_tests(name):
    """Checks the registered toolchains, which run on macOS only, and the same check without that limit so every host covers it, with the selected Xcode and another one."""
    native.toolchain(
        name = _ANY_HOST,
        target_compatible_with = ["@platforms//os:ios"],
        toolchain = "//apple/private/ios:binary_check",
        toolchain_type = "//core/exec:binary_check_toolchain_type",
    )
    tests = []
    for case, want in _CASES.items():
        subject = "{}_{}".format(name, case)
        program_subject(name = subject, min_os = want.min_os, platforms = [want.platform])
        rules = {"registered": _registered_test}
        if want.checked:
            rules |= {"any_host": _any_host_test, "unselected_xcode": _unselected_xcode_test}
        for variant, rule in rules.items():
            test = "{}_{}_test".format(subject, variant)
            rule(
                name = test,
                size = "small",
                checked = want.checked,
                target_compatible_with = APPLE_BUILD_HOST if want.checked and variant == "registered" else [],
                target_under_test = ":" + subject,
                xcode = _OLDER_XCODE if variant == "unselected_xcode" else "",
            )
            tests.append(":" + test)
    native.test_suite(name = name, tests = tests)
