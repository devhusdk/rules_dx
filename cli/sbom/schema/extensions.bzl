"""Fetches the upstream CycloneDX and SPDX JSON schemas by url and sha256."""

load("//core:fetch.bzl", "fetch_pinned")

visibility("private")

_CYCLONEDX = "https://raw.githubusercontent.com/CycloneDX/specification/1.6/schema/"

_SCHEMAS = {
    "bom-1.6.schema.json": struct(
        url = _CYCLONEDX + "bom-1.6.schema.json",
        sha256 = "3e92dddbc30cf7f6a02b80f0942b1a4cfd4fb1c26f1dfc4310afa9d613cafb93",
    ),
    "jsf-0.82.schema.json": struct(
        url = _CYCLONEDX + "jsf-0.82.schema.json",
        sha256 = "8bae002c25e723db7ee1f26afde680ae1a2b1a8f6b4b4b0fd65dc3becb090aae",
    ),
    "spdx-schema.json": struct(
        url = "https://raw.githubusercontent.com/spdx/spdx-spec/v2.3/schemas/spdx-schema.json",
        sha256 = "239208b7ac287b3cf5d9a9af23f9d69863971102a5e1587a27a398b43490b89b",
    ),
    "spdx.schema.json": struct(
        url = _CYCLONEDX + "spdx.schema.json",
        sha256 = "baa9d3bd1ed57b6751b0887edead6b5063ff53ff7429cf85d476c6c94af0166e",
    ),
}

def _sbom_schemas_repo_impl(rctx):
    for name, pin in _SCHEMAS.items():
        fetch_pinned(rctx, [pin.url], sha256 = pin.sha256, download_as = name)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", "exports_files(glob([\"*.json\"]), visibility = [\"//visibility:public\"])\n")
    return rctx.repo_metadata(reproducible = True)

_sbom_schemas_repo = repository_rule(implementation = _sbom_schemas_repo_impl)

def _sbom_schemas_impl(mctx):
    _sbom_schemas_repo(name = "dx_sbom_schemas")
    return mctx.extension_metadata(reproducible = True)

sbom_schemas = module_extension(
    implementation = _sbom_schemas_impl,
    doc = "Declares @dx_sbom_schemas with the pinned upstream SBOM schemas.",
)
