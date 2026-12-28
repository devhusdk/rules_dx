"""The cached repository rule that fetches one Hackage package."""

load("//core:fetch.bzl", "fetch_pinned")
load("//core:package_metadata.bzl", "write_repo_metadata")
load(":packages.bzl", "cabal_libraries", "is_sha256", "package_build")

visibility(["//haskell/..."])

def _hackage_package_impl(rctx):
    pins = {"sha256": rctx.attr.sha256}
    if rctx.attr.cabal_url:
        pins["cabal_sha256"] = rctx.attr.cabal_sha256
    for field, value in pins.items():
        if not is_sha256(value):
            fail("package {} has {} {}, expected 64 lowercase hex characters".format(rctx.attr.package, field, repr(value)))
    fetch_pinned(
        rctx,
        urls = rctx.attr.urls,
        sha256 = rctx.attr.sha256,
        strip_prefix = rctx.attr.strip_prefix,
    )
    if rctx.attr.cabal_url:
        fetch_pinned(
            rctx,
            urls = [rctx.attr.cabal_url],
            download_as = "{}.cabal".format(rctx.attr.package),
            sha256 = rctx.attr.cabal_sha256,
            canonical_id = rctx.attr.cabal_url,
        )
    write_repo_metadata(rctx, "cabal", {"archives": [{"sha256": rctx.attr.sha256, "urls": rctx.attr.urls}], "name": rctx.attr.package, "version": rctx.attr.version})
    libraries = cabal_libraries(rctx.read("{}.cabal".format(rctx.attr.package)))
    rctx.file("BUILD.bazel", package_build(rctx.attr.package, rctx.attr.version, rctx.attr.components, rctx.attr.deps, rctx.attr.tools, libraries, flags = rctx.attr.flags, setup_deps = rctx.attr.setup_deps, unoptimized = rctx.attr.unoptimized))
    return rctx.repo_metadata(reproducible = True)

hackage_package = repository_rule(
    implementation = _hackage_package_impl,
    doc = "Fetches one Hackage sdist, replaces its .cabal file with the pinned revision and writes its BUILD file.",
    attrs = {
        "cabal_sha256": attr.string(doc = "Digest of the pinned .cabal revision."),
        "cabal_url": attr.string(doc = "URL of the pinned .cabal revision. Empty for revision 0."),
        "components": attr.string_list(mandatory = True, doc = "Components of the package in the lock."),
        "deps": attr.string_list_dict(mandatory = True, doc = "Dependency labels of the package on each cell it is planned for."),
        "flags": attr.string_list_dict(doc = "Cabal flags of the package that differ from its defaults on each cell it is planned for."),
        "package": attr.string(mandatory = True, doc = "Package name."),
        "setup_deps": attr.string_list_dict(doc = "Dependency labels of the Setup script of the package on each cell it is planned for."),
        "sha256": attr.string(mandatory = True, doc = "Digest of the sdist."),
        "strip_prefix": attr.string(doc = "Directory prefix stripped from the sdist."),
        "tools": attr.string_list_dict(mandatory = True, doc = "Build tool labels of the package on each cell it is planned for."),
        "unoptimized": attr.bool(doc = "Whether the package compiles with -O0 in fastbuild."),
        "urls": attr.string_list(mandatory = True, doc = "Sdist URLs."),
        "version": attr.string(mandatory = True, doc = "Package version."),
    },
)
