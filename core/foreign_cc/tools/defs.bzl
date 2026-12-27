"""The tools that rules_foreign_cc runs a build script with."""

load("@rules_foreign_cc//foreign_cc/private/framework/toolchains:linux_commands.bzl", linux_commands = "commands")
load("@rules_foreign_cc//foreign_cc/private/framework/toolchains:macos_commands.bzl", macos_commands = "commands")
load("@rules_foreign_cc//foreign_cc/private/framework/toolchains:windows_commands.bzl", windows_commands = "commands")
load("@rules_foreign_cc//toolchains/native_tools:native_tools_toolchain.bzl", "native_tool_toolchain")

visibility("private")

_COMMANDS = {
    "linux": linux_commands,
    "macos": macos_commands,
    "windows": windows_commands,
}

def _shell_commands_impl(ctx):
    return [platform_common.ToolchainInfo(commands = _COMMANDS[ctx.attr.os])]

shell_commands = rule(
    implementation = _shell_commands_impl,
    doc = "The shell commands that a build script uses on one operating system.",
    attrs = {
        "os": attr.string(mandatory = True, values = _COMMANDS.keys()),
    },
)

def absent_tool(name, variable):
    """Declares a tool that fails when a build runs it, named by its environment variable."""
    native_tool_toolchain(
        name = name,
        env = {variable: "false"},
        path = "false",
    )

def built_tool(name, variable, target):
    """Declares a tool that Bazel builds from source, named by its environment variable."""
    native_tool_toolchain(
        name = name,
        env = {variable: "$(execpath {})".format(target)},
        path = "$(execpath {})".format(target),
        target = target,
    )
