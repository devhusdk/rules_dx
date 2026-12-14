"""Windows launcher toolchains that build Bazel's launcher against the MSVC STL."""

load("//core:platform_key.bzl", "platform_constraints", "platform_cpu")

visibility(["//cc/tests"])

_PLATFORMS = "//command_line_option:platforms"

_LAUNCHER = "@bazel_tools//tools/launcher:launcher"

_CPUS = {platform_cpu(key): key for key in ["windows_arm64", "windows_x86_64"]}

def _msvcstl_transition_impl(_settings, attr):
    return {_PLATFORMS: [str(attr.platform)]}

_msvcstl_transition = transition(
    implementation = _msvcstl_transition_impl,
    inputs = [],
    outputs = [_PLATFORMS],
)

def _msvcstl_launcher_impl(ctx):
    return platform_common.ToolchainInfo(binary = ctx.file.binary)

msvcstl_launcher = rule(
    implementation = _msvcstl_launcher_impl,
    doc = "Provides the launcher toolchain binary, built for `platform`.",
    attrs = {
        "binary": attr.label(allow_single_file = True, cfg = _msvcstl_transition, mandatory = True),
        "platform": attr.label(mandatory = True),
    },
)

def launcher_toolchains(name):
    """Declares an msvcstl launcher toolchain per Windows CPU that no registered Windows execution platform's prebuilt launcher covers."""
    for cpu in sorted(_CPUS):
        prefix = name + "_" + _CPUS[cpu]
        native.platform(
            name = prefix + "_msvcstl",
            constraint_values = ["@llvm//constraints/cxxstdlib:msvcstl"],
            parents = ["//tools/platforms:" + _CPUS[cpu]],
        )
        msvcstl_launcher(
            name = prefix + "_binary",
            binary = _LAUNCHER,
            platform = ":" + prefix + "_msvcstl",
            tags = ["manual"],
        )
        native.toolchain(
            name = prefix,
            target_compatible_with = platform_constraints(_CPUS[cpu]) + ["@llvm//constraints/cxxstdlib:libcxx"],
            target_settings = [Label("//core/exec:no_" + _CPUS[cpu])],
            toolchain = ":" + prefix + "_binary",
            toolchain_type = "@bazel_tools//tools/launcher:launcher_toolchain_type",
        )
