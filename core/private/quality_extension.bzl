"""The module extension that makes the quality tool bundles."""

load("//core/modules:quality_members.bzl", "QUALITY_MEMBERS")
load("//core/quality:bundle_repo.bzl", "dx_quality_repo")

visibility("private")

def _dx_quality_impl(mctx):
    dx_quality_repo(name = "dx_quality", members = json.encode(QUALITY_MEMBERS))
    return mctx.extension_metadata(reproducible = True)

dx_quality = module_extension(
    implementation = _dx_quality_impl,
    doc = "Creates @dx_quality, whose bundles.bzl is made lazily from --repo_env=DX_QUALITY_SET; load it only through //core/quality:bundles.bzl.",
)
