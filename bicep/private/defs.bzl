"""Bicep source ownership for dx quality."""

load(":library.bzl", _bicep_library = "bicep_library")
load(":providers.bzl", "BicepRegistryInfo")

visibility(["//bicep"])

def bicep_library(name, **kwargs):
    """Owns the Bicep files of one package for dx quality."""
    _bicep_library(name = name, **kwargs)

def _bicep_registry_module_impl(ctx):
    files = depset(ctx.files.srcs)
    return [
        DefaultInfo(files = files),
        BicepRegistryInfo(files = files),
    ]

bicep_registry_module = rule(
    implementation = _bicep_registry_module_impl,
    doc = "A restored Bicep registry module and its cache files.",
    attrs = {
        "srcs": attr.label_list(allow_files = True, doc = "Cached module files."),
    },
)
