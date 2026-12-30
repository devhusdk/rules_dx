"""Validation of the scala attributes."""

load("//core:wrapper.bzl", "dx_prepend_flags", "dx_warnings_as_errors", "dx_warnings_flags")
load("//java/private:kwargs.bzl", "JAVA_LINT")

visibility(["//scala/private/quality", "//scala/tests"])

_LINT = ["-deprecation", "-feature"]

_ALIASES = {
    "--deprecation": "-deprecation",
    "--feature": "-feature",
    "--no-warnings": "-nowarn",
    "-Xfatal-warnings": "-Werror",
}

def _canonical(option):
    name, colon, value = option.partition(":")
    return _ALIASES.get(name, name) + colon + value

def scalac_options(defaults, own):
    """Returns own after those defaults it doesn't set. Scala 3 rejects a switch that is set twice, while an option with a value, such as -Wconf:, adds to the earlier ones."""

    # Why: the scalac worker of rules_scala takes an option that starts with -- for one of its own and loses those after it.
    own = [_canonical(option) for option in own]
    switches = [option.partition(":")[0] for option in own]
    return [option for option in defaults if option not in own and option not in switches] + own

def scala_prepend_options(kwargs, defaults):
    """Returns kwargs with those defaults that scalacopts doesn't set before it. A select() keeps all of them, because a macro can't read it."""
    value = kwargs.get("scalacopts")
    if type(value) == "select":
        return dx_prepend_flags(kwargs, "scalacopts", defaults)
    return dict(kwargs, scalacopts = scalac_options(defaults, value or []))

def scala_scalacopts_with_warnings_as_errors(kwargs):
    """Returns kwargs with -deprecation, -feature on scalacopts, the lint of java_library on javacopts and, unless turned off, -Werror on both."""
    rest, werror = dx_warnings_as_errors(kwargs, ["-Werror"])
    scala = scala_prepend_options(rest, werror + _LINT)
    linted = dx_prepend_flags(kwargs, "javacopts", ["-Xlint:" + JAVA_LINT])
    return dict(scala, javacopts = dx_warnings_flags(linted, "javacopts", ["-Werror"])["javacopts"])
