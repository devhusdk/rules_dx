"""Public module extension for the MSVC runtime and Windows SDK repositories."""

load("//cc/private/toolchain:windows_extensions.bzl", _cc_windows = "cc_windows")

visibility("private")

cc_windows = _cc_windows
