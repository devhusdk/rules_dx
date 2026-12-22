"""Shared scaffolding for analysis tests that pin the toolchains a platform resolves to."""

load("//core:platform.bzl", "HOST_BUILD_SETTINGS", "host_build")

visibility(["//d/tests", "//perl/tests", "//swift/tests", "//zig/tests"])

_EXEC_OPTION = "//command_line_option:extra_execution_platforms"
_PLATFORMS_OPTION = "//command_line_option:platforms"
_TOOLCHAINS_FLAG = str(Label("//config:toolchains"))

def resolution_forward_args(info, flags = {}, constants = {}):
    """Returns the rule arguments of a forward rule that reports info for its exec and target platform; flags maps an attr name to a (setting label, attr) pair and constants maps a setting label to a fixed value."""
    flag_labels = {attr_name: str(Label(setting)) for attr_name, (setting, _) in flags.items()}
    constant_labels = {str(Label(setting)): value for setting, value in constants.items()}

    def _at_pair_impl(settings, attr):
        inherited = not attr.exec_platform or host_build(settings | {_PLATFORMS_OPTION: [attr.exec_platform]})
        out = {
            _EXEC_OPTION: settings[_EXEC_OPTION] if inherited else [attr.exec_platform],
            _PLATFORMS_OPTION: [attr.platform],
            _TOOLCHAINS_FLAG: True,
        }
        out.update(constant_labels)
        for attr_name, setting in flag_labels.items():
            out[setting] = getattr(attr, attr_name)
        return out

    def _forward_impl(ctx):
        return [ctx.attr.resolved[0][info]]

    at_pair = transition(
        implementation = _at_pair_impl,
        inputs = [_EXEC_OPTION] + HOST_BUILD_SETTINGS,
        outputs = [_EXEC_OPTION, _PLATFORMS_OPTION, _TOOLCHAINS_FLAG] + constant_labels.keys() + flag_labels.values(),
    )
    return {
        "attrs": {
            "exec_platform": attr.label(providers = [platform_common.PlatformInfo], doc = "Label of the execution platform; the inherited one when unset or the host platform."),
            "platform": attr.label(providers = [platform_common.PlatformInfo], mandatory = True, doc = "Label of the target platform."),
            "resolved": attr.label(cfg = at_pair, providers = [info], mandatory = True, doc = "The resolved rule."),
            "_allowlist_function_transition": attr.label(default = Label("@bazel_tools//tools/allowlists/function_transition_allowlist")),
        } | {attr_name: attr_ for attr_name, (_, attr_) in flags.items()},
        "implementation": _forward_impl,
    }

def resolution_suite(name, resolved, forward, test, cases, size):
    """Declares a test_suite with one subject and test per case, each case a dict of name, subject attrs, test attrs and optional compatible_with."""
    resolved(name = name + "_resolved", tags = ["manual"])
    tests = []
    for case in cases:
        label = name + "_" + case["name"]
        forward(
            name = label + "_subject",
            resolved = ":" + name + "_resolved",
            tags = ["manual"],
            testonly = True,
            **case["subject"],
        )
        test(
            name = label + "_test",
            size = size,
            target_compatible_with = case.get("compatible_with", []),
            target_under_test = ":" + label + "_subject",
            **case["test"],
        )
        tests.append(":" + label + "_test")
    native.test_suite(name = name, tests = tests)
