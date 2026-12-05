"""Analysis tests that the Swift toolchain resolved for a Linux exec and target cpu does not change."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/modules:platforms.bzl", "PLATFORMS")

_TYPE = "@rules_swift//toolchains:toolchain_type"

ResolvedInfo = provider(doc = "The Swift archive roots a platform pair resolves to.", fields = {"exec_root": "Root of the tools.", "target_flags": "Link flags of the runtime."})

def _resolved_impl(ctx):
    info = ctx.toolchains[_TYPE].swift_toolchain
    flags = [
        flag
        for linker_input in info.dynamic_runtime_cc_info.linking_context.linker_inputs.to_list()
        for flag in linker_input.user_link_flags
    ]
    return [ResolvedInfo(exec_root = info.root_dir, target_flags = flags)]

_resolved = rule(
    implementation = _resolved_impl,
    doc = "Reports the Swift toolchain resolved for its exec and target platform.",
    toolchains = [_TYPE],
)

def _at_pair_impl(_settings, attr):
    return {
        "//command_line_option:extra_execution_platforms": [attr.exec_platform],
        "//command_line_option:platforms": [attr.platform],
        str(Label("//config:toolchains")): True,
    }

_at_pair_transition = transition(
    implementation = _at_pair_impl,
    inputs = [],
    outputs = [
        "//command_line_option:extra_execution_platforms",
        "//command_line_option:platforms",
        str(Label("//config:toolchains")),
    ],
)

def _forward_impl(ctx):
    return [ctx.attr.resolved[0][ResolvedInfo]]

_forward = rule(
    implementation = _forward_impl,
    doc = "Forwards the Swift toolchain of resolved built for an exec and target platform.",
    attrs = {
        "exec_platform": attr.string(mandatory = True, doc = "Label of the execution platform."),
        "platform": attr.string(mandatory = True, doc = "Label of the target platform."),
        "resolved": attr.label(cfg = _at_pair_transition, providers = [ResolvedInfo], mandatory = True, doc = "The resolved rule."),
        "_allowlist_function_transition": attr.label(default = Label("@bazel_tools//tools/allowlists/function_transition_allowlist")),
    },
)

def _test_impl(ctx):
    env = analysistest.begin(ctx)
    resolved = analysistest.target_under_test(env)[ResolvedInfo]
    asserts.equals(env, ctx.attr.exec_root + "/usr", resolved.exec_root)
    asserts.true(env, [flag for flag in resolved.target_flags if ctx.attr.target_root in flag], "no target runtime flag: " + str(resolved.target_flags))
    if ctx.attr.exec_root != ctx.attr.target_root:
        asserts.equals(env, [], [flag for flag in resolved.target_flags if ctx.attr.exec_root in flag], "the runtime links the exec cpu")
    return analysistest.end(env)

_test = analysistest.make(
    _test_impl,
    attrs = {
        "exec_root": attr.string(mandatory = True, doc = "Root of the Swift archive of the exec cpu."),
        "target_root": attr.string(mandatory = True, doc = "Root of the Swift archive of the target cpu."),
    },
)

_CPUS = {"linux_arm64": "aarch64", "linux_x86_64": "x86_64"}

def swift_resolution_tests(name, size):
    """Declares one test per Linux exec and target pair that checks the Swift toolchain it resolves to."""
    _resolved(name = name + "_resolved", tags = ["manual"])
    tests = []
    for exec_platform, exec_cpu in _CPUS.items():
        for platform, target_cpu in _CPUS.items():
            case = "{}_{}_to_{}".format(name, exec_platform, platform)
            native.platform(name = case + "_exec", constraint_values = PLATFORMS[exec_platform]["constraints"])
            native.platform(name = case + "_target", constraint_values = PLATFORMS[platform]["constraints"])
            _forward(
                name = case + "_subject",
                exec_platform = str(native.package_relative_label(":" + case + "_exec")),
                platform = str(native.package_relative_label(":" + case + "_target")),
                resolved = ":" + name + "_resolved",
                tags = ["manual"],
                testonly = True,
            )
            _test(
                name = case + "_test",
                size = size,
                exec_root = Label("@dx_swift_linux_" + exec_cpu + "//:files").workspace_root,
                target_root = Label("@dx_swift_linux_" + target_cpu + "//:files").workspace_root,
                target_compatible_with = ["@platforms//os:linux"],
                target_under_test = ":" + case + "_subject",
            )
            tests.append(":" + case + "_test")
    native.test_suite(name = name, tests = tests)
