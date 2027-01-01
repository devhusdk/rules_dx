"""Validation of the scala attributes."""

load("//core:wrapper.bzl", "dx_prepend_flags")
load("//java/private:kwargs.bzl", "JAVA_LINT")

visibility(["//scala/tests"])

_LINT = ["-deprecation", "-feature"]

def scala_scalacopts_with_warnings_as_errors(kwargs):
    """Returns kwargs with -deprecation, -feature on scalacopts, the lint of java_library on javacopts and -Werror on both, before the user's own flags."""
    scala = dx_prepend_flags(kwargs, "scalacopts", ["-Werror"] + _LINT)
    return dx_prepend_flags(scala, "javacopts", ["-Werror", "-Xlint:" + JAVA_LINT])
