"""The repository rule that fetches one pinned PHP, Composer or PHPUnit archive."""

load("//core:fetch.bzl", "fetch_pin")
load("//core:package_metadata.bzl", "write_package_metadata")

visibility(["//php/private/coverage"])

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
    if rctx.attr.license:
        write_package_metadata(
            rctx,
            license = rctx.attr.license,
            texts = rctx.attr.license_texts,
            purl = "pkg:generic/{}?checksum=sha256:{}".format(rctx.original_name, rctx.attr.sha256),
        )
    return rctx.repo_metadata(reproducible = True)

php_archive = repository_rule(
    implementation = _archive_impl,
    doc = "Fetches one pinned archive, checks the required paths, writes rendered files and applies patches.",
    attrs = {
        "download_as": attr.string(doc = "File name to download to without extracting."),
        "files": attr.string_dict(doc = "Repository path to file content."),
        "inner": attr.string_list(doc = "Archives inside the downloaded one, extracted into the repository and then deleted."),
        "license": attr.string(doc = "SPDX id of the archive's licence. Set, every target carries package metadata whose licence texts are license_texts, so a prebuilt built from it ships them."),
        "license_texts": attr.string_list(doc = "Repository paths of the licence texts; empty means the licence-named files at the root."),
        "patches": attr.label_list(doc = "Patches applied last with strip 1."),
        "required": attr.string_list(doc = "Paths the archive must ship."),
        "sha256": attr.string(mandatory = True, doc = "Archive digest."),
        "strip_prefix": attr.string(doc = "Archive directory prefix to strip."),
        "type": attr.string(doc = "Archive type when the URL does not show it."),
        "urls": attr.string_list(mandatory = True, doc = "Archive URLs, tried in order."),
    },
)
