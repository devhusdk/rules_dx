"""Reports the operating system of the execution platform to quality tests."""

load("//core:platform_key.bzl", "target_is_windows", "windows_os_attr")

visibility(["//core/..."])

ExecOsInfo = provider(
    doc = "The operating system of the execution platform.",
    fields = {
        "windows": "Whether the execution platform runs Windows.",
    },
)

def _exec_os_impl(ctx):
    return [ExecOsInfo(windows = target_is_windows(ctx))]

exec_os = rule(
    implementation = _exec_os_impl,
    doc = "Reports the operating system of the platform it is built for.",
    attrs = {
        "_windows_os": windows_os_attr(),
    },
)
