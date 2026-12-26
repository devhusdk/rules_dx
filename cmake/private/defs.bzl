"""CMake source ownership for dx quality."""

load("//cmake/private/quality:checks.bzl", "CMAKE_CHECKS")
load("//core:wrapper.bzl", "dx_declare_checked")
load(":library.bzl", _cmake_library = "cmake_library")

visibility(["//cmake"])

def cmake_library(name, **kwargs):
    """Owns the CMake files of one package for dx format (gersemi) and dx lint (cmakelint). It does not build CMake projects."""
    dx_declare_checked(_cmake_library, name = name, checks = CMAKE_CHECKS, **kwargs)
