"""OpenAPI and AsyncAPI source ownership for dx quality."""

load(":library.bzl", _api_spec_library = "api_spec_library")

visibility(["//api_spec"])

def api_spec_library(name, **kwargs):
    """Owns the OpenAPI and AsyncAPI documents of one package for dx quality."""
    _api_spec_library(name = name, **kwargs)
