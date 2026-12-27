"""OpenAPI and AsyncAPI source ownership for dx quality."""

load("//core:wrapper.bzl", "dx_declare_library")
load("//tools/docs/schema:aspect.bzl", "api_spec_library_docs")
load(":checks.bzl", "API_SPEC_CHECKS")
load(":library.bzl", _api_spec_library = "api_spec_library")

visibility(["//api_spec"])

def api_spec_library(name, **kwargs):
    """Owns the OpenAPI and AsyncAPI documents of one package for dx quality."""
    dx_declare_library(_api_spec_library, name = name, checks = API_SPEC_CHECKS, outputs = {"docs": api_spec_library_docs}, **kwargs)
