"""Make projects and the Makefiles of a package."""

load("@rules_foreign_cc//foreign_cc:make.bzl", "make")
load("//core:platform_key.bzl", "except_on", "on_os")
load("//core:wrapper.bzl", "dx_declare_checked", "dx_language_kwargs")
load("//core/foreign_cc:library.bzl", "MACOS_AR", "foreign_library", "foreign_library_error", "foreign_library_rule")
load("//make/private/quality:checks.bzl", "MAKE_CHECKS")
load(":library.bzl", "MAKE", _make_library = "make_library")

visibility(["//make"])

_make_project = foreign_library_rule(MAKE)

_MACOS_AR_FLAGS = ["ARFLAGS=rcsD", "AR_FLAGS=rcsD"]

def make_library(name, lib_source = None, **kwargs):
    """Builds the Make project in lib_source as a C or C++ library on Linux and macOS, and owns the Makefiles in srcs for dx lint (checkmake) and dx format (mbake). Without lib_source it builds nothing."""
    if lib_source == None:
        error = foreign_library_error("make_library", name, kwargs)
        if error:
            fail(error)
        dx_declare_checked(_make_library, name = name, checks = MAKE_CHECKS, **kwargs)
        return
    foreign_library(
        name = name,
        build_rule = make,
        forward_rule = _make_project,
        checks = MAKE_CHECKS,
        lib_source = lib_source,
        **dx_language_kwargs(kwargs | {
            "args": on_os([], macos = _MACOS_AR_FLAGS) + (kwargs.get("args") or []),
            "env": on_os({}, macos = {"AR": MACOS_AR}) | (kwargs.get("env") or {}),
        }, except_on([Label("@platforms//os:windows")])),
    )
