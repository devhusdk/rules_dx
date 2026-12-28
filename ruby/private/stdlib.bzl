"""The repository rule that unpacks the standard library of the pinned portable Ruby."""

visibility(["//ruby"])

_BUILD = """filegroup(
    name = "stdlib",
    srcs = glob(["stdlib/**/*.rb", "stdlib/**/*.so"]),
    visibility = ["//visibility:public"],
)
"""

def _ruby_stdlib_repo_impl(rctx):
    version = rctx.attr.version
    major, minor = version.split(".")[:2]
    rctx.download_and_extract(
        url = rctx.attr.urls,
        output = "stdlib",
        sha256 = rctx.attr.sha256,
        strip_prefix = "ruby-{}/lib/ruby/{}.{}.0".format(version, major, minor),
    )
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", _BUILD)
    return rctx.repo_metadata(reproducible = True)

ruby_stdlib_repo = repository_rule(
    implementation = _ruby_stdlib_repo_impl,
    doc = "Unpacks the standard library of one portable Ruby archive without installing it.",
    attrs = {
        "sha256": attr.string(mandatory = True, doc = "The sha256 of the archive."),
        "urls": attr.string_list(mandatory = True, doc = "The URLs of the archive."),
        "version": attr.string(mandatory = True, doc = "The Ruby version."),
    },
)
