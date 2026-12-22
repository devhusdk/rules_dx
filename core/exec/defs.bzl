"""Gates that follow the registered execution platforms, so targets never read the host's constraints."""

load("//core:cells.bzl", "unsupported")
load("//core:toolchain_flag.bzl", "toolchain_flag_rule")

visibility(["//apple/...", "//cc/...", "//core/...", "//flutter/..."])

EXEC_CONSTRAINTS = {
    "linux_arm64": ["@platforms//cpu:aarch64", "@platforms//os:linux"],
    "linux_x86_64": ["@platforms//cpu:x86_64", "@platforms//os:linux"],
    "macos": ["@platforms//os:osx"],
    "macos_arm64": ["@platforms//cpu:aarch64", "@platforms//os:osx"],
    "macos_x86_64": ["@platforms//cpu:x86_64", "@platforms//os:osx"],
    "windows_arm64": ["@platforms//cpu:aarch64", "@platforms//os:windows"],
    "windows_x86_64": ["@platforms//cpu:x86_64", "@platforms//os:windows"],
}

def _probe_impl(_ctx):
    return [platform_common.ToolchainInfo()]

exec_probe = rule(
    implementation = _probe_impl,
    doc = "An empty toolchain whose registrations name the execution platforms a gate looks for.",
)

def exec_toolchain_type(key):
    """Returns the probe toolchain type of an EXEC_CONSTRAINTS key."""
    return Label("//core/exec:" + key + "_toolchain_type")

exec_linux_arm64_flag = toolchain_flag_rule(exec_toolchain_type("linux_arm64"))

exec_linux_x86_64_flag = toolchain_flag_rule(exec_toolchain_type("linux_x86_64"))

exec_macos_flag = toolchain_flag_rule(exec_toolchain_type("macos"))

exec_macos_arm64_flag = toolchain_flag_rule(exec_toolchain_type("macos_arm64"))

exec_macos_x86_64_flag = toolchain_flag_rule(exec_toolchain_type("macos_x86_64"))

exec_windows_arm64_flag = toolchain_flag_rule(exec_toolchain_type("windows_arm64"))

exec_windows_x86_64_flag = toolchain_flag_rule(exec_toolchain_type("windows_x86_64"))

def exec_only(key, lang, compatible = []):
    """Returns a select of compatible when an execution platform of key is registered, else the language's unsupported labels."""
    return select({
        Label("//core/exec:" + key): compatible,
        "//conditions:default": unsupported(lang),
    })

def exec_probe_toolchains(name, keys):
    """Registers the probe for each key on its execution platforms; name only labels the call."""
    for key in keys:
        native.toolchain(
            name = "exec_probe_" + key,
            exec_compatible_with = EXEC_CONSTRAINTS[key],
            toolchain = Label("//core/exec:probe"),
            toolchain_type = exec_toolchain_type(key),
        )
