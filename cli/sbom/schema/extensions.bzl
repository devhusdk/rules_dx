"""Fetches the upstream CycloneDX and SPDX JSON schemas and their licence texts."""

load("//core:fetch_files.bzl", "fetch_files")

visibility("private")

def _sbom_schemas_repo_impl(rctx):
    fetch_files(rctx, [
        struct(canonical_id = " ".join(pin["urls"]), path = name, sha256 = pin["sha256"], urls = pin["urls"])
        for name, pin in json.decode(rctx.attr.files).items()
    ])
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", "exports_files(glob([\"*.json\"]), visibility = [\"//visibility:public\"])\n")
    return rctx.repo_metadata(reproducible = True)

_sbom_schemas_repo = repository_rule(
    implementation = _sbom_schemas_repo_impl,
    attrs = {"files": attr.string(mandatory = True)},
)

def _sbom_schemas_impl(mctx):
    pins = json.decode(mctx.read(Label("//cli/sbom/schema:pins.json")))
    _sbom_schemas_repo(name = "dx_sbom_schemas", files = json.encode(pins["archives"]))
    return mctx.extension_metadata(reproducible = True)

sbom_schemas = module_extension(
    implementation = _sbom_schemas_impl,
    doc = "Declares @dx_sbom_schemas with the pinned upstream SBOM schemas.",
)
