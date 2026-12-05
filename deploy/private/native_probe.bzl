"""Platform constraints and wheel tags for the native probe wheel."""

load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE", "coreutils_copy")
load(":native_runtime.bzl", "NativeRuntimeInfo")

NATIVE_PROBE_COMPATIBLE = select({
    "@platforms//os:linux": ["@platforms//cpu:x86_64"],
    "@platforms//os:windows": ["@platforms//cpu:x86_64"],
    "//conditions:default": ["@platforms//:incompatible"],
})

NATIVE_PROBE_PLATFORM = select({
    "@platforms//os:windows": "win_amd64",
    "//conditions:default": "linux_x86_64",
})

def _runtime_files_impl(ctx):
    out = []
    for file in ctx.attr.runtime[NativeRuntimeInfo].files:
        copy = ctx.actions.declare_file(file.basename)
        coreutils_copy(ctx, file, copy, "CopyRuntimeFile")
        out.append(copy)
    return [DefaultInfo(files = depset(out))]

dx_native_probe_runtime_files = rule(
    implementation = _runtime_files_impl,
    doc = "Copies the files of a native_runtime next to the probe package so a wheel ships them.",
    toolchains = [COREUTILS_TOOLCHAIN_TYPE],
    attrs = {
        "runtime": attr.label(mandatory = True, providers = [NativeRuntimeInfo], doc = "The native_runtime whose files are copied."),
    },
)

_COMPILER = str(Label("//cc:compiler"))

def _msvc_transition_impl(_settings, _attr):
    return {_COMPILER: "msvc"}

_msvc_transition = transition(
    implementation = _msvc_transition_impl,
    inputs = [],
    outputs = [_COMPILER],
)

def _msvc_files_impl(ctx):
    return [DefaultInfo(files = depset(transitive = [src[DefaultInfo].files for src in ctx.attr.srcs]))]

dx_native_probe_msvc_files = rule(
    implementation = _msvc_files_impl,
    doc = "The files of srcs built with //cc:compiler=msvc, so the msvc probe wheel is compiled by MSVC whatever the command line compiler.",
    attrs = {
        "srcs": attr.label_list(cfg = _msvc_transition, doc = "The targets built with MSVC."),
    },
)
