"""The Python version that the root module's python.toolchain tag selects."""

load("@dx_python_toolchains//:version.bzl", _PYTHON_VERSION = "PYTHON_VERSION")

visibility("public")

PYTHON_VERSION = _PYTHON_VERSION
