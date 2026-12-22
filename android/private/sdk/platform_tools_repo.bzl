"""Repository rule that fetches one pinned Android platform-tools archive."""

load(":archive.bzl", "ARCHIVE_ATTRS", "acquire_archive")
load(":tool_filegroup.bzl", "tool_filegroup")

visibility("private")

_PLATFORM_TOOLS_LIBS = {
    "linux_x86_64": [],
    "macos_arm64": [],
    "windows_x86_64": ["AdbWinApi.dll", "AdbWinUsbApi.dll"],
}

def _platform_tools_build(anchor, host, suffix):
    """Returns the BUILD file exposing one host's acquired platform-tools archive."""
    lines = tool_filegroup("adb", "adb" + suffix, _PLATFORM_TOOLS_LIBS[host])
    lines.extend(tool_filegroup("platform_tools_anchor", anchor, []))
    return "\n".join(lines)

def _android_platform_tools_repo_impl(ctx):
    acquire_archive(ctx, lambda anchor: _platform_tools_build(anchor, ctx.attr.host, ctx.attr.exe_suffix))
    return ctx.repo_metadata(reproducible = True)

android_platform_tools_repo = repository_rule(
    implementation = _android_platform_tools_repo_impl,
    attrs = ARCHIVE_ATTRS | {
        "host": attr.string(
            doc = "Host the platform-tools archive is built for.",
            mandatory = True,
            values = sorted(_PLATFORM_TOOLS_LIBS.keys()),
        ),
    },
)
