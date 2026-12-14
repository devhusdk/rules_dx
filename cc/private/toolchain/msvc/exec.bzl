"""Marks MSVC targets incompatible when no registered execution platform can run cl.exe."""

load("//core:toolchain_flag.bzl", "toolchain_flag_rule")

visibility(["//cc/..."])

EXEC_TOOLCHAIN_TYPE = Label(":exec_toolchain_type")

def _exec_probe_impl(_ctx):
    return [platform_common.ToolchainInfo()]

msvc_exec_probe = rule(
    implementation = _exec_probe_impl,
    doc = "An empty toolchain whose registrations name the execution platforms that run MSVC.",
)

msvc_exec_flag = toolchain_flag_rule(EXEC_TOOLCHAIN_TYPE)

MSVC_EXEC_ONLY = select({
    Label(":exec"): [],
    "//conditions:default": [Label("@platforms//:incompatible")],
})
