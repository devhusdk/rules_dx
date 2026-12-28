"""Fetches the pinned Blue Oak Council list of permissive licenses."""

load("//core:fetch.bzl", "fetch_pin")

visibility("private")

def _blueoak_repo_impl(rctx):
    fetch_pin(rctx, json.decode(rctx.attr.pin), strip_prefix = "package", type = "tar.gz")
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", "exports_files([\"index.json\"], visibility = [\"//visibility:public\"])\n")
    return rctx.repo_metadata(reproducible = True)

_blueoak_repo = repository_rule(
    implementation = _blueoak_repo_impl,
    attrs = {"pin": attr.string(mandatory = True)},
)

def _permissive_licenses_impl(mctx):
    pins = json.decode(mctx.read(Label("//cli/audit/permissive:pins.json")))
    _blueoak_repo(name = "dx_blueoak_licenses", pin = json.encode(pins["archives"]["blueoak-list.tgz"]))
    return mctx.extension_metadata(reproducible = True)

permissive_licenses = module_extension(
    implementation = _permissive_licenses_impl,
    doc = "Declares @dx_blueoak_licenses with the pinned Blue Oak license list.",
)
