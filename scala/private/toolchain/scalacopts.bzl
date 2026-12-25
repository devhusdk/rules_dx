"""The scalac options of the semanticdb toolchain for every Scala release line rules_dx supports."""

visibility(["//scala/..."])

_SCALA2 = ["-Xlint:_", "-P:semanticdb:text:on"]
_SCALA3 = ["-Wunused:all"]

SCALACOPTS = {
    "2.12": ["-Ywarn-unused:imports,privates,locals,implicits"] + _SCALA2,
    "2.13": ["-Wunused:imports,privates,locals,implicits"] + _SCALA2,
    "3.3": _SCALA3,
    "3.4": _SCALA3,
    "3.5": _SCALA3,
    "3.6": _SCALA3,
    "3.7": _SCALA3,
    "3.8": _SCALA3,
    "3.9": _SCALA3,
    "3.10": _SCALA3,
}

def scala_line(version):
    """Returns the release line of a <major>.<minor>.<patch> version, a key of SCALACOPTS if rules_dx supports it."""
    return ".".join(version.split(".")[:2])

def semanticdb_impl(line):
    """Returns the name of the semanticdb toolchain of a release line."""
    return "semanticdb_{}_impl".format(line.replace(".", "_"))
