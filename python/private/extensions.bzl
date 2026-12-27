"""Module extensions for the hubs of the Python packages rules_dx uses itself."""

load("@rules_py//uv:extensions.bzl", _uv = "uv")

visibility("private")

grpc_uv = _uv
quality_uv = _uv
