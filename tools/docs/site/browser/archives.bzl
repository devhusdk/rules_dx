"""The repository rule that downloads one pinned Firefox archive."""

load("//core:fetch.bzl", "fetch_pinned")

visibility("private")

def _firefox_repo_impl(ctx):
    fetch_pinned(
        ctx,
        urls = ctx.attr.urls,
        output = "extracted",
        sha256 = ctx.attr.sha256,
        type = ctx.attr.archive_format,
        canonical_id = "dx-firefox-archive:" + ctx.attr.urls[0],
    )
    if not ctx.path("extracted/" + ctx.attr.binary).exists:
        fail("firefox: '" + ctx.attr.urls[0] + "' holds no '" + ctx.attr.binary + "'")
    ctx.file("BUILD.bazel", tool_build(ctx.attr.binary))
    return ctx.repo_metadata(reproducible = True)

def tool_build(binary):
    """Returns the BUILD file exposing one acquired Firefox tree and its `binary`."""
    return "\n".join([
        "filegroup(",
        '    name = "binary",',
        '    srcs = ["extracted/%s"],' % binary,
        '    visibility = ["//visibility:public"],',
        ")",
        "",
        "filegroup(",
        '    name = "tool",',
        "    srcs = glob([",
        '        "extracted/**",',
        "    ]),",
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])

firefox_repo = repository_rule(
    implementation = _firefox_repo_impl,
    attrs = {
        "archive_format": attr.string(
            doc = "Archive type used to extract the downloaded tool.",
            mandatory = True,
        ),
        "binary": attr.string(
            doc = "Path of the browser executable inside the archive.",
            mandatory = True,
        ),
        "sha256": attr.string(
            doc = "Expected SHA-256 of the downloaded archive.",
            mandatory = True,
        ),
        "urls": attr.string_list(doc = "Download URLs of the tool archive.", mandatory = True),
    },
)
