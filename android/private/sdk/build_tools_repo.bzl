"""Repository rule that fetches one pinned Android build-tools archive."""

load("//core:cells.bzl", "unsupported")
load(":archive.bzl", "ARCHIVE_ATTRS", "acquire_archive")
load(":replace.bzl", "REPLACEMENT_ATTRS", "replace_files")
load(":repos.bzl", "BORROWED_HOSTS", "BORROWED_TOOLS")
load(":tool_filegroup.bzl", "tool_filegroup")

visibility("private")

_BUILD_TOOLS_LIBS = {
    "linux_arm64": [],
    "linux_x86_64": ["lib64/libc++.so", "lib64/libc++.so.1"],
    "macos_arm64": ["lib64/libc++.dylib"],
    "windows_x86_64": [],
}

def _build_tools_build(anchor, host, suffix):
    """Returns the BUILD file exposing one host's acquired build-tools archive."""
    lines = []
    for name in ["zipalign", "aapt", "dexdump"]:
        if host in BORROWED_HOSTS and name not in BORROWED_TOOLS:
            lines.extend(["filegroup(", '    name = "%s",' % name, "    target_compatible_with = %s," % unsupported("android"), '    visibility = ["//visibility:public"],', ")", ""])
        else:
            lines.extend(tool_filegroup(name, name + suffix, _BUILD_TOOLS_LIBS[host]))
    lines.extend(tool_filegroup("apksigner_jar", "lib/apksigner.jar", []))
    lines.extend(tool_filegroup("build_tools_anchor", anchor, []))
    return "\n".join(lines)

def _android_build_tools_repo_impl(ctx):
    acquire_archive(ctx, lambda anchor: _build_tools_build(anchor, ctx.attr.host, ctx.attr.exe_suffix))
    replace_files(ctx, ctx.attr.replacements, "extracted/")
    return ctx.repo_metadata(reproducible = True)

android_build_tools_repo = repository_rule(
    implementation = _android_build_tools_repo_impl,
    attrs = ARCHIVE_ATTRS | REPLACEMENT_ATTRS | {
        "host": attr.string(
            doc = "Host the build-tools archive is built for.",
            mandatory = True,
            values = sorted(_BUILD_TOOLS_LIBS.keys()),
        ),
    },
)
