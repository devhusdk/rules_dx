"""The repository rule that downloads the content of the source_files archive."""

load("//core:fetch.bzl", "source_file_line")
load("//core:fetch_files.bzl", "fetch_files")

visibility("private")

_BUILD = """filegroup(
    name = "files",
    srcs = ["SOURCES"] + glob(["*/*"]),
    visibility = ["//visibility:public"],
)
"""

def _source_file_set_repo_impl(rctx):
    fetch_files(rctx, [
        struct(canonical_id = url, path = "by_url/{}/{}".format(i, path) if i else path, sha256 = path.partition("/")[0], urls = [url])
        for path, urls in rctx.attr.files.items()
        for i, url in enumerate(urls)
    ])
    rctx.file("SOURCES", "".join([source_file_line(path, urls) + "\n" for path, urls in sorted(rctx.attr.files.items())]))
    rctx.file("BUILD.bazel", _BUILD)
    return rctx.repo_metadata(reproducible = True)

source_file_set_repo = repository_rule(
    implementation = _source_file_set_repo_impl,
    doc = "Downloads each file from every one of its urls, so that each url in SOURCES is known to serve it.",
    attrs = {"files": attr.string_list_dict(mandatory = True, doc = "The urls of each file, by <sha256>/<file name>.")},
)
