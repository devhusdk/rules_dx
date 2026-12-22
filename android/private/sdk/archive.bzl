"""Download and unpack one pinned Android SDK archive."""

load("//core:fetch.bzl", "fetch_pinned")

visibility("private")

ARCHIVE_ATTRS = {
    "anchor": attr.string(
        doc = "Path inside the extracted archive that must exist.",
        mandatory = True,
    ),
    "archive": attr.string(
        doc = "Archive file name, reported when the anchor is missing.",
        mandatory = True,
    ),
    "canonical_id": attr.string(
        doc = "Stable cache identity for the downloaded archive.",
        mandatory = True,
    ),
    "directory": attr.string(
        doc = "Top-level directory stripped when extracting the archive.",
        mandatory = True,
    ),
    "exe_suffix": attr.string(doc = "Suffix of the executables in the archive.", values = ["", ".exe"]),
    "license_error": attr.string(doc = "Failure raised when the archive is fetched without its license accepted."),
    "sha256": attr.string(doc = "Expected SHA-256 of the downloaded archive.", mandatory = True),
    "url": attr.string(doc = "Download URL of the archive.", mandatory = True),
}

def acquire_archive(ctx, build):
    """Downloads, verifies, and extracts one pinned archive, and writes its BUILD file."""
    if ctx.attr.license_error != "":
        fail(ctx.attr.license_error)
    fetch_pinned(
        ctx,
        urls = ctx.attr.url,
        sha256 = ctx.attr.sha256,
        canonical_id = ctx.attr.canonical_id,
        output = "extracted",
        strip_prefix = ctx.attr.directory,
    )
    if not ctx.path("extracted/" + ctx.attr.anchor).exists:
        fail("android: '" + ctx.attr.archive + "' holds no '" + ctx.attr.anchor + "'")
    ctx.file("BUILD.bazel", build(ctx.attr.anchor))
