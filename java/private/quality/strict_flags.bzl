"""Compiler flags the check aspects add, one list per compiler."""

visibility(["//java/...", "//kotlin/...", "//scala/..."])

JAVAC_STRICT_FLAGS = ["-Xlint:all,-processing", "-Werror"]

KOTLINC_STRICT_FLAGS = ["-Wextra", "-Xreport-all-warnings", "-Werror"]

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

SCALA3_STRICT_FLAGS = ["-deprecation", "-feature", "-explain", "-Ysafe-init", "-Wall", "-Werror"]
