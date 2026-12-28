"""The repository rule that unpacks the package configurations of one GHC bindist."""

visibility(["//haskell"])

_BUILD = """filegroup(
    name = "package_configs",
    srcs = glob(["package.conf.d/*.conf"]),
    visibility = ["//visibility:public"],
)
"""

def _ghc_package_configs_repo_impl(rctx):
    rctx.download_and_extract(
        url = rctx.attr.urls,
        output = "package.conf.d",
        sha256 = rctx.attr.sha256,
        strip_prefix = rctx.attr.strip_prefix + "/lib/package.conf.d",
    )
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", _BUILD)
    return rctx.repo_metadata(reproducible = True)

ghc_package_configs_repo = repository_rule(
    implementation = _ghc_package_configs_repo_impl,
    doc = "Unpacks the boot package configurations of one GHC bindist without installing it.",
    attrs = {
        "sha256": attr.string(mandatory = True, doc = "The sha256 of the bindist."),
        "strip_prefix": attr.string(mandatory = True, doc = "The top directory of the bindist."),
        "urls": attr.string_list(mandatory = True, doc = "The mirrors of the bindist."),
    },
)
