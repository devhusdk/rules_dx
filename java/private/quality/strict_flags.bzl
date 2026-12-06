"""Compiler flags the check aspects add, one list per compiler."""

visibility(["//java/...", "//kotlin/...", "//scala/..."])

# -processing is left out: javac warns about annotation processors that claim no annotation.
JAVAC_STRICT_FLAGS = ["-Xlint:all,-processing", "-Werror"]

KOTLINC_STRICT_FLAGS = ["-Wextra", "-Xreport-all-warnings", "-Werror"]

# -Xlint:_ covers -Wself-implicit, which is deprecated as a separate option.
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

SCALA3_STRICT_FLAGS = ["-deprecation", "-feature", "-explain", "-language:strictEquality", "-Ysafe-init", "-Wall", "-Werror"]
