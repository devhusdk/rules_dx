"""The files of a package that a nested rules_dx consumer reads."""

MODULE_SRCS_EXCLUDE = [
    "**/*_test.*",
    "**/*_tests.*",
    "**/fixtures/**",
    "**/testdata/**",
    "**/tests/**",
]

_TEST_DIRS = [
    "fixtures",
    "testdata",
    "tests",
]

def module_srcs_glob():
    """Returns the package's files minus MODULE_SRCS_EXCLUDE, keeping the BUILD file and every .bzl file it can load."""
    starlark = native.glob(["BUILD.bazel", "**/*.bzl"], allow_empty = True)
    if [part for part in native.package_name().split("/") if part in _TEST_DIRS]:
        return starlark
    return starlark + native.glob(
        ["**"],
        exclude = MODULE_SRCS_EXCLUDE + ["BUILD.bazel", "**/*.bzl"],
        allow_empty = True,
    )
