"""The repository rule that fetches one pinned PHP, Composer or PHPUnit archive."""

load("//core:fetch.bzl", "fetch_pin")

def _archive_impl(rctx):
    fetch_pin(
        rctx,
        rctx.attr,
        download_as = rctx.attr.download_as,
        strip_prefix = rctx.attr.strip_prefix,
        type = rctx.attr.type,
    )
    for inner in rctx.attr.inner:
        rctx.extract(inner)
        rctx.delete(inner)
    missing = [path for path in rctx.attr.required if not rctx.path(path).exists]
    if missing:
        fail("{} archive does not ship {}".format(rctx.name, ", ".join(missing)))
    rctx.file("REPO.bazel", "")
    for path, content in rctx.attr.files.items():
        rctx.file(path, content)
    for patch in rctx.attr.patches:
        rctx.patch(patch, strip = 1)
    return rctx.repo_metadata(reproducible = True)

php_archive = repository_rule(
    implementation = _archive_impl,
    doc = "Fetches one pinned archive, checks the required paths, writes rendered files and applies patches.",
    attrs = {
        "download_as": attr.string(doc = "File name to download to without extracting."),
        "files": attr.string_dict(doc = "Repository path to file content."),
        "inner": attr.string_list(doc = "Archives inside the downloaded one, extracted into the repository and then deleted."),
        "patches": attr.label_list(doc = "Patches applied last with strip 1."),
        "required": attr.string_list(doc = "Paths the archive must ship."),
        "sha256": attr.string(mandatory = True, doc = "Archive digest."),
        "strip_prefix": attr.string(doc = "Archive directory prefix to strip."),
        "type": attr.string(doc = "Archive type when the URL does not show it."),
        "urls": attr.string_list(mandatory = True, doc = "Archive URLs, tried in order."),
    },
)
