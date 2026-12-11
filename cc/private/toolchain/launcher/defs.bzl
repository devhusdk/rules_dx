"""Windows launcher toolchains that build Bazel's launcher against the MSVC STL."""

load("@platforms//host:constraints.bzl", "HOST_CONSTRAINTS")
load("//core:platform_key.bzl", "platform_constraints")

visibility(["//cc/tests"])

_PLATFORMS = "//command_line_option:platforms"

_LAUNCHER = "@bazel_tools//tools/launcher:launcher"

_CPUS = {platform_constraints(key)[1].removeprefix("@platforms//cpu:"): key for key in ["windows_arm64", "windows_x86_64"]}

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

def launcher_cpus(host_constraints):
    """Returns the Windows CPUs that Bazel's prebuilt launcher does not cover."""
    if "@platforms//os:windows" not in host_constraints:
        return sorted(_CPUS)
    return sorted([cpu for cpu in _CPUS if "@platforms//cpu:" + cpu not in host_constraints])

def launcher_toolchains(name):
    """Declares an msvcstl launcher toolchain per uncovered Windows CPU."""
    for cpu in launcher_cpus(HOST_CONSTRAINTS):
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
            toolchain = ":" + prefix + "_binary",
            toolchain_type = "@bazel_tools//tools/launcher:launcher_toolchain_type",
        )
