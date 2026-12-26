"""The Qt archives of the windows_arm64 cell."""

load(":windows.bzl", "windows_cell")

visibility("private")

CELL, IDENTITY = windows_cell("windows_arm64", arch = "aarch64")
