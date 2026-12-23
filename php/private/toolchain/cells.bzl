"""The PHP cells and the interpreter of each runtime."""

load("//core/modules:platforms.bzl", "EMULATED_BY")
load("//core/private:platform_constraints.bzl", "cell_constraints")

visibility(["//core/tests", "//php/private", "//php/tests"])

def _cell(key, interpreter = "php"):
    return struct(
        exec_compatible_with = cell_constraints(key),
        interpreter = interpreter,
        pin = EMULATED_BY.get(key, key),
    )

PHP_CELLS = {
    "linux_x86_64": _cell("linux_x86_64"),
    "linux_arm64": _cell("linux_arm64"),
    "macos_arm64": _cell("macos_arm64"),
    "windows_arm64": _cell("windows_arm64", interpreter = "php.exe"),
    "windows_x86_64": _cell("windows_x86_64", interpreter = "php.exe"),
}
