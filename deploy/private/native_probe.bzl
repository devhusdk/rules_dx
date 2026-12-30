"""Platform constraints and wheel tags for the native probe wheel."""

load("//core:platform_key.bzl", "on_windows", "only_on")
load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE", "coreutils_copy")
load(":native_runtime.bzl", "NativeRuntimeInfo")

visibility(["//deploy/private/native_probe/dx_native_probe"])

# Why: NATIVE_PROBE_PLATFORM has win_amd64 and linux_x86_64 wheel tags only.
NATIVE_PROBE_COMPATIBLE = only_on([Label("//core/env:linux_x86_64"), Label("//core/env:windows_x86_64")])

NATIVE_PROBE_PLATFORM = on_windows("win_amd64", "linux_x86_64")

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

_TARGET_COMPILER = str(Label("//cc:target_compiler"))

def _msvc_transition_impl(_settings, _attr):
    return {_TARGET_COMPILER: "msvc"}

_msvc_transition = transition(
    implementation = _msvc_transition_impl,
    inputs = [],
    outputs = [_TARGET_COMPILER],
)

def _msvc_files_impl(ctx):
    return [DefaultInfo(files = depset(transitive = [src[DefaultInfo].files for src in ctx.attr.srcs]))]

dx_native_probe_msvc_files = rule(
    implementation = _msvc_files_impl,
    doc = "The files of srcs built with MSVC.",
    attrs = {
        "srcs": attr.label_list(cfg = _msvc_transition, doc = "The targets built with MSVC."),
    },
)
