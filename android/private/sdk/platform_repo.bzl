"""Repository rule that fetches one pinned Android platform."""

load(":archive.bzl", "ARCHIVE_ATTRS", "acquire_archive")

visibility("private")

def _platform_build(anchor):
    """Returns the BUILD file exposing one acquired platform."""
    return "\n".join([
        "filegroup(",
        '    name = "android_jar",',
        '    srcs = ["extracted/android.jar"],',
        '    visibility = ["//visibility:public"],',
        ")",
        "",
        "filegroup(",
        '    name = "platform_anchor",',
        '    srcs = ["extracted/%s"],' % anchor,
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])

def _android_platform_repo_impl(ctx):
    acquire_archive(ctx, _platform_build)
    return ctx.repo_metadata(reproducible = True)

android_platform_repo = repository_rule(
    implementation = _android_platform_repo_impl,
    attrs = ARCHIVE_ATTRS,
)
