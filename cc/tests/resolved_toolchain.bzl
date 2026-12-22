"""Reads the C and C++ toolchain a target resolves, and fails analysis unless the target platform resolves to the expected one."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest")
load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cpp_toolchain", "use_cc_toolchain")
load("//core:platform_analysistest.bzl", "platform_analysistest")

visibility(["//apple/tests"])

APPLE_SUPPORT_TOOLCHAIN_ID = str(Label("@apple_support//toolchain:toolchain"))

_CC_TOOLCHAIN_TYPE = "@bazel_tools//tools/cpp:toolchain_type"

BuiltCcInfo = provider(
    doc = "Each target below a target, with the output directory of its configuration and the C++ toolchain it resolved; on a C++ toolchain, that toolchain.",
    fields = ["builds", "toolchain"],
)

def _resolved(ctx):
    if _CC_TOOLCHAIN_TYPE not in ctx.rule.toolchains:
        return None
    toolchain = ctx.rule.toolchains[_CC_TOOLCHAIN_TYPE]
    return toolchain[BuiltCcInfo].toolchain if toolchain and BuiltCcInfo in toolchain else None

def _built_cc_impl(target, ctx):
    if platform_common.ToolchainInfo in target and hasattr(target[platform_common.ToolchainInfo], "cc"):
        cc = target[platform_common.ToolchainInfo].cc
        return [BuiltCcInfo(builds = depset(), toolchain = struct(id = cc.toolchain_id, compiler = cc.compiler))]
    transitive = []
    for name in dir(ctx.rule.attr):
        value = getattr(ctx.rule.attr, name)
        for dep in value if type(value) == "list" else [value]:
            if type(dep) == "Target" and BuiltCcInfo in dep:
                transitive.append(dep[BuiltCcInfo].builds)
    toolchain = _resolved(ctx)
    own = struct(
        label = str(target.label),
        bin_dir = ctx.bin_dir.path,
        toolchain_id = toolchain.id if toolchain else None,
        compiler = toolchain.compiler if toolchain else None,
    )
    return [BuiltCcInfo(builds = depset([own], transitive = transitive), toolchain = None)]

built_cc = aspect(
    implementation = _built_cc_impl,
    doc = "Collects the configuration and C++ toolchain of every target below the target under test.",
    attr_aspects = ["*"],
    toolchains_aspects = [_CC_TOOLCHAIN_TYPE],
)

def built_compilers(target):
    """Returns the compilers of the C++ toolchains that target and the targets below it in its own configuration resolved."""
    builds = target[BuiltCcInfo].builds.to_list()
    bin_dirs = [b.bin_dir for b in builds if b.label == str(target.label)]
    return sorted({b.compiler: True for b in builds if b.bin_dir in bin_dirs and b.compiler}.keys())

def _impl(ctx):
    toolchain_id = find_cpp_toolchain(ctx).toolchain_id
    if toolchain_id != ctx.attr.expected:
        fail("{} resolved the C++ toolchain {}, want {}".format(ctx.label, toolchain_id, ctx.attr.expected))
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, toolchain_id + "\n")
    return DefaultInfo(files = depset([out]))

resolved_cc_toolchain = rule(
    implementation = _impl,
    attrs = {
        "expected": attr.string(mandatory = True),
    },
    fragments = ["cpp"],
    toolchains = use_cc_toolchain(),
)

def _analyzes_impl(ctx):
    return analysistest.end(analysistest.begin(ctx))

_macos_arm64_analyzes_test = platform_analysistest(
    _analyzes_impl,
    config_settings = {"//command_line_option:platforms": [str(Label("//tools/platforms:macos_arm64"))]},
)

def resolved_cc_toolchain_analyzes_test(name, target):
    """Analyzes `target` for macos_arm64, skipping hosts without the Apple toolchain."""
    _macos_arm64_analyzes_test(name = name, target_under_test = target)
