"""Repository rule that fetches one pinned Android build-tools archive."""

load(":archive.bzl", "ARCHIVE_ATTRS", "acquire_archive")
load(":replace.bzl", "REPLACEMENT_ATTRS", "replace_files")
load(":tool_filegroup.bzl", "tool_filegroup")

visibility("private")

_BUILD_TOOLS_LIBS = {
    "linux_arm64": [],
    "linux_x86_64": ["lib64/libc++.so", "lib64/libc++.so.1"],
    "macos_arm64": ["lib64/libc++.dylib"],
    "windows_x86_64": [],
}

def _build_tools_build(anchor, host, suffix, replaced, incompatible):
    """Returns the BUILD file exposing one host's acquired build-tools archive."""
    lines = []
    for name in ["zipalign", "aapt", "dexdump"]:
        if incompatible and name not in replaced:
            lines.extend(["filegroup(", '    name = "%s",' % name, "    target_compatible_with = %s," % incompatible, '    visibility = ["//visibility:public"],', ")", ""])
        else:
            lines.extend(tool_filegroup(name, name + suffix, _BUILD_TOOLS_LIBS[host]))
    lines.extend(tool_filegroup("apksigner_jar", "lib/apksigner.jar", []))
    lines.extend(tool_filegroup("build_tools_anchor", anchor, []))
    return "\n".join(lines)

def _android_build_tools_repo_impl(ctx):
    acquire_archive(ctx, lambda anchor: _build_tools_build(anchor, ctx.attr.host, ctx.attr.exe_suffix, ctx.attr.replaced_tools, ctx.attr.incompatible))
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
        "incompatible": attr.string_list(doc = "The target_compatible_with labels of the tools that do not run on the host, empty when all run."),
        "replaced_tools": attr.string_list(doc = "Tools that run on the host because their files are replaced."),
    },
)
