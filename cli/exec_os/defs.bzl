"""Reports whether the execution platform is Windows."""

load("//core:platform_key.bzl", "target_is_windows", "windows_os_attr")

ExecOsInfo = provider(
    doc = "Operating system of the platform a target is built for.",
    fields = {"windows": "True when that platform is Windows."},
)

def _exec_os_impl(ctx):
    return [ExecOsInfo(windows = target_is_windows(ctx))]

exec_os = rule(
    implementation = _exec_os_impl,
    attrs = {"_windows_os": windows_os_attr()},
    doc = "Provides ExecOsInfo; depend on it with cfg = \"exec\" to learn the executor's OS.",
)
