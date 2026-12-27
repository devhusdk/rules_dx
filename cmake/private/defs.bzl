"""CMake projects and the CMake files of a package."""

load("@rules_foreign_cc//foreign_cc:cmake.bzl", "cmake")
load("//cmake/private/quality:checks.bzl", "CMAKE_CHECKS")
load("//core:cells.bzl", "unsupported")
load("//core:platform_key.bzl", "on_os")
load("//core:platform_support.bzl", "lang_cells")
load("//core:wrapper.bzl", "dx_declare_checked", "dx_language_kwargs")
load("//core/foreign_cc:library.bzl", "MACOS_AR", "WINDOWS_RC", "foreign_library", "foreign_library_error", "foreign_library_rule")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load(":library.bzl", "CMAKE", _cmake_library = "cmake_library")

visibility(["//cmake", "//cmake/tests"])

PROJECT_COMPATIBLE_WITH = select({
    Label("//core/env:" + platform): unsupported(CMAKE)
    for platform in HOST_PLATFORMS
    if platform not in lang_cells(CMAKE)
} | {"//conditions:default": []})

_cmake_project = foreign_library_rule(CMAKE)

_WINDOWS_ENTRIES = {
    "CMAKE_EXE_LINKER_FLAGS": "/WX:NO",
    "CMAKE_RC_COMPILER": WINDOWS_RC,
    "CMAKE_SHARED_LINKER_FLAGS": "/WX:NO",
    "CMAKE_STATIC_LINKER_FLAGS": "/WX:NO",
}

def _cache_entries(user, shared):
    return {
        "BUILD_SHARED_LIBS": "ON" if shared else "OFF",
        "BUILD_TESTING": "OFF",
        "CMAKE_TRY_COMPILE_CONFIGURATION": "Release",
    } | on_os({}, macos = {"CMAKE_AR": MACOS_AR}, windows = _WINDOWS_ENTRIES) | (user or {})

def cmake_library(name, lib_source = None, **kwargs):
    """Builds the CMake project in lib_source as a C or C++ library, and owns the CMake files in srcs for dx format (gersemi) and dx lint (cmakelint). Without lib_source it builds nothing."""
    if lib_source == None:
        error = foreign_library_error("cmake_library", name, kwargs)
        if error:
            fail(error)
        dx_declare_checked(_cmake_library, name = name, checks = CMAKE_CHECKS, **kwargs)
        return
    foreign_library(
        name = name,
        build_rule = cmake,
        forward_rule = _cmake_project,
        checks = CMAKE_CHECKS,
        lib_source = lib_source,
        **dx_language_kwargs(kwargs | {
            "cache_entries": _cache_entries(kwargs.get("cache_entries"), kwargs.get("out_shared_libs") and not kwargs.get("out_static_libs")),
            "generate_args": (kwargs.get("generate_args") or []) + ["-GNinja"],
        }, PROJECT_COMPATIBLE_WITH),
    )
