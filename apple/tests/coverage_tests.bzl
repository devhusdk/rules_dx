"""Analysis checks that Apple bundle links pull in the clang profile runtime only under coverage."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@platforms//host:constraints.bzl", "HOST_CONSTRAINTS")
load("//apple/private/bundle:defs.bzl", "EXTRA_TOOLCHAINS_SETTING", "apple_extra_toolchains")
load("//apple/private/bundle:pins.bzl", "XCODE_VERSION")
load("//apple/private/ios:cell.bzl", "MULTI_CPUS")
load("//core/private/testing:defs.bzl", "actions_test")

_PROFILE_FLAG = "-fprofile-instr-generate"

_XCODES = str(Label("//apple/private/provisioning:managed_xcodes"))

_HOST_CPU = "x86_64" if "@platforms//cpu:x86_64" in HOST_CONSTRAINTS else "arm64"

_APPLE_CELL = {
    EXTRA_TOOLCHAINS_SETTING: apple_extra_toolchains([]),
    "//command_line_option:ios_multi_cpus": [MULTI_CPUS["simulator/" + _HOST_CPU]],
    "//command_line_option:macos_cpus": [_HOST_CPU],
    "//command_line_option:xcode_version": XCODE_VERSION,
    "//command_line_option:xcode_version_config": _XCODES,
}

def _profiled_links(env, actions):
    links = [a for a in actions if a.mnemonic == "ObjcLink"]
    asserts.true(env, len(links) > 0, "want at least one ObjcLink action")
    return [link for link in links if _PROFILE_FLAG in link.argv]

def _on_check(env, actions):
    asserts.true(env, len(_profiled_links(env, actions)) > 0, "want {} on the ObjcLink under coverage".format(_PROFILE_FLAG))

def _off_check(env, actions):
    asserts.equals(env, 0, len(_profiled_links(env, actions)), "ObjcLink actions with {} outside coverage".format(_PROFILE_FLAG))

_on_test = actions_test(
    _on_check,
    config_settings = _APPLE_CELL | {"//command_line_option:collect_code_coverage": True},
)

_off_test = actions_test(
    _off_check,
    config_settings = _APPLE_CELL | {"//command_line_option:collect_code_coverage": False},
)

def apple_coverage_link_test(name, target_under_test, **kwargs):
    """Asserts one rules_apple bundle links the profile runtime under coverage and not otherwise."""
    kwargs.setdefault("size", "small")
    macos = ["@platforms//os:macos"]
    _on_test(name = name + "_on", target_under_test = target_under_test, target_compatible_with = macos, **kwargs)
    _off_test(name = name + "_off", target_under_test = target_under_test, target_compatible_with = macos, **kwargs)
    native.test_suite(
        name = name,
        tests = [":" + name + "_on", ":" + name + "_off"],
        tags = kwargs.get("tags", []),
    )
