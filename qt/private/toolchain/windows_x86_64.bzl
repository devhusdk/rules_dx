"""The Qt archives of the windows_x86_64 cell."""

load(":windows.bzl", "windows_cell")

visibility("private")

CELL, IDENTITY = windows_cell("windows_x86_64", arch = "x86_64")
