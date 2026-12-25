"""Compiler flags the check aspects add, one list per compiler."""

visibility(["//java/...", "//kotlin/..."])

JAVAC_STRICT_FLAGS = ["-Xlint:all,-processing", "-Werror"]

KOTLINC_STRICT_FLAGS = ["-Wextra", "-Xreport-all-warnings", "-Werror"]
