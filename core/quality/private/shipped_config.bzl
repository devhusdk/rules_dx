"""Declares the targets of a package that ships one tool's native config."""

load("//core/quality:native_config.bzl", "dx_tool_config")

visibility(["//core/quality/configs/..."])

def shipped_config(name, src, tool):
    """Exports the package's files, groups them as files and declares the dx_tool_config name of tool from src, all public."""
    public = ["//visibility:public"]
    files = native.glob(["**"], exclude = ["BUILD.bazel"])
    native.exports_files(files, visibility = public)
    native.filegroup(name = "files", srcs = files, visibility = public)
    dx_tool_config(name = name, src = src, tool = tool, visibility = public)
