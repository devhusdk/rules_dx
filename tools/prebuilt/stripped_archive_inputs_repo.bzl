"""The repo of the upstream binary archives that rules_dx ships stripped, with their sources and licence texts."""

load("//core:fetch.bzl", "fetch_pinned")

visibility("private")

_BUILD = """exports_files(glob(["upstream/*"]))

filegroup(
    name = "sources",
    srcs = glob(["sources/*", "LICENSE_*"]),
    visibility = ["//visibility:public"],
)
"""

def _impl(rctx):
    for name, sha256 in rctx.attr.upstream.items():
        fetch_pinned(rctx, [rctx.attr.url.format(name = name, version = rctx.attr.version)], sha256 = sha256, download_as = "upstream/" + name)
    for name, source in json.decode(rctx.attr.sources).items():
        archive = "sources/" + source["url"].rpartition("/")[2]
        fetch_pinned(rctx, [source["url"]], sha256 = source["sha256"], download_as = archive)
        if "licenses" in source:
            rctx.extract(archive, output = "unpacked", strip_prefix = source["strip_prefix"])
            for text in source["licenses"]:
                rctx.file("LICENSE_{}_{}".format(name, text), rctx.read("unpacked/" + text))
            rctx.delete("unpacked")
    rctx.file("BUILD.bazel", _BUILD)
    return rctx.repo_metadata(reproducible = True)

stripped_archive_inputs_repo = repository_rule(
    implementation = _impl,
    doc = "Downloads upstream binary archives and the source archives they are built from, and takes the licence texts out of the latter.",
    attrs = {
        "sources": attr.string(mandatory = True, doc = "JSON of the source archives by name: url, sha256, and the licenses under strip_prefix."),
        "upstream": attr.string_dict(mandatory = True, doc = "The sha256 of each binary archive by file name."),
        "url": attr.string(mandatory = True, doc = "URL of a binary archive, with {name} and {version}."),
        "version": attr.string(mandatory = True, doc = "The upstream version."),
    },
)
