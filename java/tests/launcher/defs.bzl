"""Builds a java_binary with the launcher every cross-built Windows CPU gets."""

visibility("private")

_EXTRA_TOOLCHAINS = "//command_line_option:extra_toolchains"

def _source_launcher_transition_impl(settings, _attr):
    return {_EXTRA_TOOLCHAINS: settings[_EXTRA_TOOLCHAINS] + ["@bazel_tools//tools/launcher:2_source_launcher_toolchain"]}

_source_launcher_transition = transition(
    implementation = _source_launcher_transition_impl,
    inputs = [_EXTRA_TOOLCHAINS],
    outputs = [_EXTRA_TOOLCHAINS],
)

def _source_launcher_binary_impl(ctx):
    binary = ctx.attr.binary[0][DefaultInfo]
    return [DefaultInfo(
        files = depset([binary.files_to_run.executable]),
        runfiles = binary.default_runfiles,
    )]

source_launcher_binary = rule(
    implementation = _source_launcher_binary_impl,
    doc = "Builds one java_binary whose Windows launcher is compiled from source instead of Bazel's prebuilt one.",
    attrs = {
        "binary": attr.label(doc = "The java_binary to build.", mandatory = True, cfg = _source_launcher_transition),
    },
)
