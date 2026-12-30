"""The data and env a test needs to run a shell script."""

load("//core:platform_key.bzl", "on_windows")

visibility(["//tools/ci/...", "//tools/prebuilt"])

_BASH = "//core/msys2:bash"

SCRIPT_SHELL_DATA = on_windows([Label(_BASH)], [])

SCRIPT_SHELL_ENV = on_windows({"DX_MSYS2_BASH": "$(rlocationpath {})".format(Label(_BASH))}, {})
