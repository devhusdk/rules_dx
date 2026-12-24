"""Analysis checks for library cells and app wrappers under explicit Apple configurations."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//apple/private/ios:defs.bzl", "ios_app_transition")
load("//apple/private/macos:app.bzl", "macos_app_transition")
load("//core:failure_test.bzl", "failure_test_rule")
load("//core:platform.bzl", "PLATFORMS_ATTRS")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

_XCODES = str(Label("//apple/private/provisioning:managed_xcodes"))

_OLDER_XCODES = str(Label("//apple/tests:older_xcodes"))

_IOS_SIM = str(Label("@apple_support//platforms:ios_sim_arm64"))

_IOS_DEVICE = str(Label("@apple_support//platforms:ios_arm64"))

_MACOS = str(Label("@apple_support//platforms:macos_arm64"))

_COMPILATION_MODE = "//command_line_option:compilation_mode"

_COMPILER = str(Label("//cc:compiler"))

_COVERAGE = "//command_line_option:collect_code_coverage"

_LINKOPT = "//command_line_option:linkopt"

_TARGET_COMPILER = str(Label("//cc:target_compiler"))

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
        **kwargs,
    )

_AppConfigInfo = provider(
    doc = "The settings one app configuration resolves.",
    fields = {
        "compiler": "The //cc:compiler value.",
        "coverage": "Whether the configuration collects coverage.",
        "identity": "The signing_certificate_name value.",
        "linkopts": "The --linkopt values.",
        "target_compiler": "The //cc:target_compiler value.",
    },
)

def _app_config_probe_impl(ctx):
    return [_AppConfigInfo(
        compiler = ctx.attr._compiler[BuildSettingInfo].value,
        coverage = ctx.configuration.coverage_enabled,
        identity = ctx.attr._identity[BuildSettingInfo].value,
        linkopts = ctx.fragments.cpp.linkopts,
        target_compiler = ctx.attr._target_compiler[BuildSettingInfo].value,
    )]

app_config_probe = rule(
    implementation = _app_config_probe_impl,
    doc = "Reports the compilers and the rules_apple signing identity of its configuration.",
    fragments = ["cpp"],
    attrs = {
        "_compiler": attr.label(default = _COMPILER),
        "_identity": attr.label(default = _SIGNING_CERTIFICATE),
        "_target_compiler": attr.label(default = _TARGET_COMPILER),
    },
)

def _app_config_subject_impl(ctx):
    return [ctx.attr.probe[_AppConfigInfo]]

def _app_config_subject(cfg):
    return rule(
        implementation = _app_config_subject_impl,
        doc = "Reads one probe below the transition of an app wrapper.",
        cfg = cfg,
        attrs = {"probe": attr.label(doc = "The probe.", mandatory = True, providers = [_AppConfigInfo])} | PLATFORMS_ATTRS,
    )

ios_app_config_subject = _app_config_subject(ios_app_transition())

unless_debug_config_subject = _app_config_subject(ios_app_transition(
    {_COMPILATION_MODE: "dbg"},
    unless_debug = {_COVERAGE: True, _LINKOPT: ["-Wl,-S"]},
))

macos_app_config_subject = _app_config_subject(macos_app_transition)

def _app_config_impl(env, target):
    asserts.equals(env, "llvm", target[_AppConfigInfo].compiler)
    asserts.equals(env, "-", target[_AppConfigInfo].identity)
    asserts.equals(env, "", target[_AppConfigInfo].target_compiler)

_app_config_test = target_test(
    _app_config_impl,
    config_settings = {
        _COMPILER: "gcc",
        _SIGNING_CERTIFICATE: "Apple Development",
        _TARGET_COMPILER: "gcc",
    },
)

def app_config_test(name, target_under_test, **kwargs):
    """Asserts apps build with Xcode and sign ad hoc even when another compiler and a signing identity are set."""
    kwargs.setdefault("size", "small")
    _app_config_test(name = name, target_under_test = target_under_test, **kwargs)

def _unless_debug_config_impl(env, target):
    asserts.true(env, target[_AppConfigInfo].coverage)
    asserts.equals(env, ["-Wl,-given", "-Wl,-S"], target[_AppConfigInfo].linkopts)

unless_debug_config_test = target_test(
    _unless_debug_config_impl,
    config_settings = {_COVERAGE: False, _LINKOPT: ["-Wl,-given"]},
)

def _debug_config_impl(env, target):
    asserts.false(env, target[_AppConfigInfo].coverage)
    asserts.equals(env, ["-Wl,-given"], target[_AppConfigInfo].linkopts)

debug_config_test = target_test(
    _debug_config_impl,
    config_settings = {
        _COMPILATION_MODE: "dbg",
        _COVERAGE: False,
        _LINKOPT: ["-Wl,-given"],
    },
)
