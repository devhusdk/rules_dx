"""The Scala releases rules_dx supports, with the options of each."""

visibility(["//core/quality/testdata", "//core/quality/tests/testdata/scalafix_aux", "//java/tests", "//scala/..."])

SCALA2_STRICT_FLAGS = [
    "-deprecation",
    "-feature",
    "-Wdead-code",
    "-Wextra-implicit",
    "-Wnumeric-widen",
    "-Woctal-literal",
    "-Wperformance",
    "-Wunnamed-boolean-literal-strict",
    "-Wtostring-interpolated",
    "-Wmultiarg-infix",
    "-Xlint:_",
    "-Werror",
]

_SCALA2_12_STRICT_FLAGS = [
    "-deprecation",
    "-feature",
    "-Ywarn-dead-code",
    "-Ywarn-extra-implicit",
    "-Ywarn-numeric-widen",
    "-Xlint:_",
    "-Werror",
]

SCALA3_STRICT_FLAGS = ["-deprecation", "-feature", "-explain", "-Ysafe-init", "-Wall", "-Werror"]

_SCALA3_4_STRICT_FLAGS = [
    "-deprecation",
    "-feature",
    "-explain",
    "-Ysafe-init",
    "-Wenum-comment-discard",
    "-Wimplausible-patterns",
    "-Wshadow:all",
    "-Wunused:all",
    "-Werror",
]

_SCALA3_5_STRICT_FLAGS = ["-deprecation", "-feature", "-explain", "-Wsafe-init", "-Wall", "-Werror"]

_SCALA2 = ["-Xlint:_", "-P:semanticdb:text:on"]

_SCALA2_WARTS = ["warts", "warts_plugin_3_6", "warts_scala2"]

_SCALA3 = ["-Wunused:all"]

_SCALA3_GUARDS = ["-Wvalue-discard", "-Wnonunit-statement"]

_SCALA3_WARTS = ["warts", "warts_plugin_3_6", "warts_scala3"]

_SCALA3_OLD_PLUGIN_WARTS = ["warts", "warts_scala3"]

def _release(scalacopts, check_options, warts):
    """The options of the semanticdb toolchain, the options the scalac check adds, and the wart lists of the pinned plugin."""
    return struct(scalacopts = scalacopts, check_options = check_options, warts = warts)

_SCALA3_5 = _release(_SCALA3, _SCALA3_GUARDS + _SCALA3_5_STRICT_FLAGS, _SCALA3_OLD_PLUGIN_WARTS)

_SCALA3_7 = _release(_SCALA3, _SCALA3_GUARDS + _SCALA3_5_STRICT_FLAGS, _SCALA3_WARTS)

SCALA_RELEASES = {
    "2.12.21": _release(
        ["-Ywarn-unused:imports,privates,locals,implicits"] + _SCALA2,
        ["-Ywarn-unused:_", "-Ywarn-value-discard"] + _SCALA2_12_STRICT_FLAGS,
        _SCALA2_WARTS,
    ),
    "2.13.18": _release(
        ["-Wunused:imports,privates,locals,implicits"] + _SCALA2,
        ["-Wunused:_", "-Wvalue-discard", "-Wnonunit-statement"] + SCALA2_STRICT_FLAGS,
        _SCALA2_WARTS,
    ),
    "3.3.9": _release(_SCALA3, _SCALA3_GUARDS + SCALA3_STRICT_FLAGS, _SCALA3_WARTS),
    "3.4.3": _release(_SCALA3, _SCALA3_GUARDS + _SCALA3_4_STRICT_FLAGS, _SCALA3_OLD_PLUGIN_WARTS),
    "3.5.2": _SCALA3_5,
    "3.6.4": _SCALA3_5,
    "3.7.4": _SCALA3_7,
    "3.8.4": _SCALA3_7,
    "3.9.0": _SCALA3_7,
    "3.10.0": _SCALA3_7,
}

def version_suffix(version):
    """Returns the suffix of the repositories and targets of a Scala version."""
    return "_" + version.replace(".", "_")

def semanticdb_impl(version):
    """Returns the name of the semanticdb toolchain of a Scala version."""
    return "semanticdb{}_impl".format(version_suffix(version))

_SCALAFIX_BUILDS = {"3.4.3": "3.5.2"}

SCALAFIX_VERSIONS = [version for version in SCALA_RELEASES if version not in _SCALAFIX_BUILDS]

def scalafix_version(version):
    """Returns the Scala version of the scalafix build that reads a Scala version."""
    return _SCALAFIX_BUILDS.get(version, version)
