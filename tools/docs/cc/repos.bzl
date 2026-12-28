"""Doxygen acquisition for C, C++ and CUDA API reference shards, pinned in tools/docs/cc/pins.json."""

load("//core:exec_alias_hub.bzl", "exec_alias_hub")
load("//core/modules:platforms.bzl", "emulated_cells")
load("//core/platforms:limits.bzl", "LIMITS")

visibility("private")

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

alias(
    name = "extract",
    actual = "@dx_prebuilt//dx:cc_extract",
    visibility = ["//visibility:public"],
)
"""

def hub_files(cells):
    """Returns the @dx_doxygen files: aliases selecting the exec platform's cell, and elsewhere the unsupported marker, an empty tool and no extractor."""
    hub = exec_alias_hub(
        REPOSITORY_NAME,
        cells,
        {"binary": "//:binary", "binary_or_marker": "//:binary", "extract_or_none": "//:extract", "tool": "//:tool"},
        "cc_doxygen",
        alias_defaults = {"binary_or_marker": ":" + UNSUPPORTED_MARKER, "extract_or_none": ":none", "tool": ":none"},
        served_by = emulated_cells(cells),
    )
    return {
        "BUILD.bazel": 'exports_files(["{}"])\n\n'.format(UNSUPPORTED_MARKER) + _NONE + "\n" + hub,
        UNSUPPORTED_MARKER: LIMITS["cc_doxygen"]["reason"] + "\n",
    }
