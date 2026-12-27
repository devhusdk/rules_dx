"""Bicep source ownership for dx quality."""

load("//bicep/private/quality:checks.bzl", "BICEP_CHECKS")
load("//core:wrapper.bzl", "dx_declare_checked")
load(":library.bzl", _bicep_library = "bicep_library")
load(":providers.bzl", "BicepRegistryInfo")

visibility(["//bicep"])

def bicep_library(name, **kwargs):
    """Owns the Bicep files of one package for dx quality."""
    dx_declare_checked(_bicep_library, name = name, checks = BICEP_CHECKS, **kwargs)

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
