"""Repository rule that fetches one pinned Android emulator archive."""

load(":archive.bzl", "ARCHIVE_ATTRS", "acquire_archive")

visibility("private")

def _emulator_build(anchor, suffix):
    """Returns the BUILD file exposing one host's acquired emulator archive."""
    return "\n".join([
        "filegroup(",
        '    name = "emulator",',
        '    srcs = ["extracted/emulator%s"],' % suffix,
        '    data = glob(["extracted/**"]),',
        '    visibility = ["//visibility:public"],',
        ")",
        "",
        "filegroup(",
        '    name = "emulator_anchor",',
        '    srcs = ["extracted/%s"],' % anchor,
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])

def _android_emulator_repo_impl(ctx):
    acquire_archive(ctx, lambda anchor: _emulator_build(anchor, ctx.attr.exe_suffix))
    return ctx.repo_metadata(reproducible = True)

android_emulator_repo = repository_rule(
    implementation = _android_emulator_repo_impl,
    attrs = ARCHIVE_ATTRS | {
        "host": attr.string(
            doc = "Host the emulator archive is built for.",
            mandatory = True,
        ),
    },
)
