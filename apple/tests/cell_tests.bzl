"""Analysis checks for library cells and ad hoc signing under explicit Apple configurations."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//apple/private/bundle:defs.bzl", "adhoc_signing_transition")
load("//core:failure_test.bzl", "failure_test_rule")
load("//core/quality:sources.bzl", "single_target")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

_XCODES = str(Label("//apple/private/provisioning:managed_xcodes"))

_OLDER_XCODES = str(Label("//apple/tests:older_xcodes"))

_IOS_SIM = str(Label("@apple_support//platforms:ios_sim_arm64"))

_IOS_DEVICE = str(Label("@apple_support//platforms:ios_arm64"))

_MACOS = str(Label("@apple_support//platforms:macos_arm64"))

_SIGNING_CERTIFICATE = str(Label("@rules_apple//apple/build_settings:signing_certificate_name"))

def _stub_library_impl(_ctx):
    return [CcInfo()]

stub_library = rule(
    implementation = _stub_library_impl,
    doc = "Provides an empty CcInfo with no static archive.",
)

_host_test = failure_test_rule()

_simulator_test = failure_test_rule({
    "//command_line_option:ios_minimum_os": "17.0",
    "//command_line_option:platforms": [_IOS_SIM],
    "//command_line_option:xcode_version_config": _XCODES,
})

_simulator_no_xcode_test = failure_test_rule({
    "//command_line_option:ios_minimum_os": "17.0",
    "//command_line_option:platforms": [_IOS_SIM],
})

_simulator_older_xcode_test = failure_test_rule({
    "//command_line_option:ios_minimum_os": "17.0",
    "//command_line_option:platforms": [_IOS_SIM],
    "//command_line_option:xcode_version_config": _OLDER_XCODES,
})

_simulator_future_os_test = failure_test_rule({
    "//command_line_option:ios_minimum_os": "99.0",
    "//command_line_option:platforms": [_IOS_SIM],
    "//command_line_option:xcode_version_config": _XCODES,
})

_device_test = failure_test_rule({
    "//command_line_option:ios_minimum_os": "17.0",
    "//command_line_option:platforms": [_IOS_DEVICE],
    "//command_line_option:xcode_version_config": _XCODES,
})

_macos_test = failure_test_rule({
    "//command_line_option:macos_minimum_os": "14.0",
    "//command_line_option:platforms": [_MACOS],
    "//command_line_option:xcode_version_config": _XCODES,
})

_macos_no_xcode_test = failure_test_rule({
    "//command_line_option:macos_minimum_os": "14.0",
    "//command_line_option:platforms": [_MACOS],
})

_macos_older_xcode_test = failure_test_rule({
    "//command_line_option:macos_minimum_os": "14.0",
    "//command_line_option:platforms": [_MACOS],
    "//command_line_option:xcode_version_config": _OLDER_XCODES,
})

_macos_future_os_test = failure_test_rule({
    "//command_line_option:macos_minimum_os": "99.0",
    "//command_line_option:platforms": [_MACOS],
    "//command_line_option:xcode_version_config": _XCODES,
})

_RULES = {
    "device": _device_test,
    "host": _host_test,
    "macos": _macos_test,
    "macos_future_os": _macos_future_os_test,
    "macos_no_xcode": _macos_no_xcode_test,
    "macos_older_xcode": _macos_older_xcode_test,
    "simulator": _simulator_test,
    "simulator_future_os": _simulator_future_os_test,
    "simulator_no_xcode": _simulator_no_xcode_test,
    "simulator_older_xcode": _simulator_older_xcode_test,
}

def cell_failure_test(name, target, config, expected_failure_substring, **kwargs):
    """Asserts one library cell fails analysis under a named configuration."""
    kwargs.setdefault("size", "small")
    _RULES[config](
        name = name,
        target_under_test = target,
        expected_failure_substring = expected_failure_substring,
        **kwargs
    )

_SigningProbeInfo = provider(
    doc = "The signing identity one configuration resolves.",
    fields = {"identity": "The signing_certificate_name value."},
)

def _signing_probe_impl(ctx):
    return [_SigningProbeInfo(identity = ctx.attr._identity[BuildSettingInfo].value)]

signing_probe = rule(
    implementation = _signing_probe_impl,
    doc = "Reports the rules_apple signing identity of its configuration.",
    attrs = {"_identity": attr.label(default = _SIGNING_CERTIFICATE)},
)

def _signing_probe_device_impl(ctx):
    probe = single_target(ctx.attr.probe)
    return [probe[_SigningProbeInfo]]

signing_probe_device = rule(
    implementation = _signing_probe_device_impl,
    doc = "Reads one signing probe under the ad hoc signing transition.",
    attrs = {"probe": attr.label(doc = "The signing probe.", cfg = adhoc_signing_transition, mandatory = True)},
)

def _adhoc_signing_impl(env, target):
    identity = target[_SigningProbeInfo].identity
    asserts.equals(env, "-", identity)

_adhoc_signing_test = target_test(
    _adhoc_signing_impl,
    config_settings = {_SIGNING_CERTIFICATE: "Apple Development"},
)

def adhoc_signing_test(name, target_under_test, **kwargs):
    """Asserts apps sign ad hoc even when a signing identity is set."""
    kwargs.setdefault("size", "small")
    _adhoc_signing_test(name = name, target_under_test = target_under_test, **kwargs)
