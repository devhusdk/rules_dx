"""Doxygen acquisition for C, C++ and CUDA API reference shards, pinned in tools/docs/cc/pins.json."""

load("//core:exec_alias_hub.bzl", "exec_alias_hub")

visibility(["//tools/docs/support_matrix"])

UNSUPPORTED_REASON = "Doxygen publishes no official build for this host"

UNSUPPORTED_MARKER = "doxygen_unsupported.txt"

_NONE = """filegroup(
    name = "none",
    visibility = ["//visibility:public"],
)
"""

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
    """Returns the @dx_doxygen files: aliases selecting the exec platform's cell, and elsewhere the unsupported marker and an empty tool."""
    hub = exec_alias_hub(
        REPOSITORY_NAME,
        cells,
        {"binary": "//:binary", "binary_or_marker": "//:binary", "tool": "//:tool"},
        "cc",
        alias_defaults = {"binary_or_marker": ":" + UNSUPPORTED_MARKER, "tool": ":none"},
    )
    return {
        "BUILD.bazel": 'exports_files(["{}"])\n\n'.format(UNSUPPORTED_MARKER) + _NONE + "\n" + hub,
        UNSUPPORTED_MARKER: UNSUPPORTED_REASON + "\n",
    }
