"""The cmake_library rule."""

load("//core/quality:sources.bzl", "named_source_library")

visibility(["//cmake/private/quality"])

CMAKE = "cmake"

cmake_library = named_source_library(
    CMAKE,
    doc = "Owns the CMake files of one package for dx format (gersemi) and dx lint (cmakelint). It does not build CMake projects.",
    srcs_doc = "CMake files of this package: CMakeLists.txt or *.cmake.",
)
