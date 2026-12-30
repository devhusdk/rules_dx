"""Validation of the scala attributes."""

load("//core:wrapper.bzl", "dx_prepend_flags", "dx_warnings_flags")
load("//java/private:kwargs.bzl", "JAVA_LINT")

visibility(["//scala/tests"])

_LINT = ["-deprecation", "-feature"]

def scala_scalacopts_with_warnings_as_errors(kwargs):
    """Returns kwargs with -deprecation, -feature on scalacopts, the lint of java_library on javacopts and, unless turned off, -Werror on both."""
    scala = dx_warnings_flags(dx_prepend_flags(kwargs, "scalacopts", _LINT), "scalacopts", ["-Werror"])
    linted = dx_prepend_flags(kwargs, "javacopts", ["-Xlint:" + JAVA_LINT])
    return dict(scala, javacopts = dx_warnings_flags(linted, "javacopts", ["-Werror"])["javacopts"])
