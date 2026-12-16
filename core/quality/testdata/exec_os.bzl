"""Reports the operating system of the execution platform to quality tests."""

load("//core:platform_key.bzl", "target_has", "target_is_os", "target_is_windows", "windows_os_attr")

visibility(["//core/..."])

ExecOsInfo = provider(
    doc = "The operating system of the execution platform.",
    fields = {
        "windows": "Whether the execution platform runs Windows.",
        "windows_arm64": "Whether the execution platform runs Windows on arm64.",
        "macos_x86_64": "Whether the execution platform runs macOS on x86_64.",
    },
)

def _exec_os_impl(ctx):
    windows = target_is_windows(ctx)
    arm64 = target_has(ctx, ctx.attr._arm64_cpu)
    macos = target_is_os(ctx, "_macos_os")
    x86_64 = target_has(ctx, ctx.attr._x86_64_cpu)
    return [ExecOsInfo(windows = windows, windows_arm64 = windows and arm64, macos_x86_64 = macos and x86_64)]

exec_os = rule(
    implementation = _exec_os_impl,
    doc = "Reports the operating system of the platform it is built for.",
    attrs = {
        "_windows_os": windows_os_attr(),
        "_arm64_cpu": attr.label(default = "@platforms//cpu:aarch64"),
        "_macos_os": attr.label(default = "@platforms//os:macos"),
        "_x86_64_cpu": attr.label(default = "@platforms//cpu:x86_64"),
    },
)
