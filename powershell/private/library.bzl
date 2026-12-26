"""The powershell_source_library rule."""

load("//core:wrapper.bzl", "dx_source_library")

visibility("private")

powershell_source_library = dx_source_library("powershell", ["ps1", "psd1", "psm1"], "PowerShell")
