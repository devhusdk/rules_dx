"""Validation of the scala attributes."""

load("//core:wrapper.bzl", "dx_append_flags", "dx_warnings_flags")

visibility(["//scala/tests"])

_LINT = ["-deprecation", "-feature"]

def scala_scalacopts_with_warnings_as_errors(kwargs):
    """Returns kwargs with -deprecation, -feature and, unless turned off, -Xfatal-warnings on scalacopts."""
    return dx_warnings_flags(dx_append_flags(kwargs, "scalacopts", _LINT), "scalacopts", ["-Xfatal-warnings"])
