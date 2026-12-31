"""Macros that wrap powershell_source_library."""

load("@rules_dx//powershell:defs.bzl", "powershell_source_library")

def script_library(**kwargs):
    powershell_source_library(**kwargs)
