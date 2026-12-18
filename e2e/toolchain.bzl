"""Fails analysis unless a target platform resolves to the expected C and C++ toolchain."""

load("@bazel_tools//tools/cpp:toolchain_utils.bzl", "find_cpp_toolchain", "use_cpp_toolchain")

APPLE_SUPPORT_TOOLCHAIN_ID = str(Label("@apple_support//toolchain:toolchain"))

_TOOLCHAINS = "@rules_dx//config:toolchains"

def _platform_impl(settings, attr):
    if not attr.preset:
        toolchains = False
    elif attr.platform:
        toolchains = True
    else:
        toolchains = settings[_TOOLCHAINS]
    return {
        "//command_line_option:platforms": [attr.platform] if attr.platform else settings["//command_line_option:platforms"],
        _TOOLCHAINS: toolchains,
    }

_to_platform = transition(
    implementation = _platform_impl,
    inputs = ["//command_line_option:platforms", _TOOLCHAINS],
    outputs = ["//command_line_option:platforms", _TOOLCHAINS],
)

def _impl(ctx):
    toolchain = find_cpp_toolchain(ctx, mandatory = False)
    if not toolchain:
        fail("{} resolved no C++ toolchain, want {}".format(ctx.label, ctx.attr.expected))
    toolchain_id = toolchain.toolchain_id
    if toolchain_id != ctx.attr.expected:
        fail("{} resolved the C++ toolchain {}, want {}".format(ctx.label, toolchain_id, ctx.attr.expected))
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, toolchain_id + "\n")
    return DefaultInfo(files = depset([out]))

resolved_cc_toolchain = rule(
    implementation = _impl,
    attrs = {
        "exec_host": attr.label(
            doc = "Exec-configured target that is incompatible on hosts the toolchain does not run on.",
            cfg = "exec",
        ),
        "expected": attr.string(mandatory = True),
        "platform": attr.string(),
        "preset": attr.bool(
            doc = "Whether the build sets @rules_dx//config:toolchains as the dx preset does; False builds as a consumer without the preset.",
            default = True,
        ),
    },
    cfg = _to_platform,
    fragments = ["cpp"],
    toolchains = use_cpp_toolchain(mandatory = False),
)
