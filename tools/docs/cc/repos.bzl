"""Doxygen acquisition for C, C++ and CUDA API reference shards, pinned in tools/docs/cc/pins.json."""

load("//core:toolchain.bzl", "exec_alias_hub")

UNSUPPORTED_REASON = "Doxygen publishes no official Linux arm64 or Windows arm64 build, so C, C++ and CUDA API docs are not generated on those hosts"

UNSUPPORTED_MARKER = "doxygen_unsupported.txt"

REPOSITORY_NAME = "dx_doxygen"

CELL_BUILD = """\
filegroup(
    name = "tool",
    srcs = glob([
        "bin/doxygen",
        "doxygen",
        "doxygen.exe",
        "libclang.dll",
    ], allow_empty = True),
    visibility = ["//visibility:public"],
)

alias(
    name = "binary",
    actual = "{binary}",
    visibility = ["//visibility:public"],
)
"""

def hub_files(cells):
    """Returns the @dx_doxygen files: aliases selecting the exec platform's cell, and the unsupported marker elsewhere."""
    hub = exec_alias_hub(
        REPOSITORY_NAME,
        cells,
        {"binary": "//:binary", "binary_or_marker": "//:binary", "tool": "//:tool"},
        alias_defaults = {"binary_or_marker": ":" + UNSUPPORTED_MARKER, "tool": ":" + UNSUPPORTED_MARKER},
    )
    return {
        "BUILD.bazel": 'exports_files(["{}"])\n\n'.format(UNSUPPORTED_MARKER) + hub,
        UNSUPPORTED_MARKER: UNSUPPORTED_REASON + "\n",
    }
