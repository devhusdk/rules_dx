"""The module extension that makes @dx_tools_registry from the quality tool rows of every family."""

load("//core:repo.bzl", "hub_repo")
load(":family_tools.bzl", "tools_registry_bzl")

visibility("private")

def _dx_tools_registry_impl(mctx):
    hub_repo(name = "dx_tools_registry", files = {
        "BUILD.bazel": "exports_files([\"tools_registry.bzl\"])\n",
        "tools_registry.bzl": tools_registry_bzl(),
    })
    return mctx.extension_metadata(reproducible = True)

dx_tools_registry = module_extension(
    implementation = _dx_tools_registry_impl,
    doc = "Creates @dx_tools_registry, which holds one packed row per quality tool.",
)
