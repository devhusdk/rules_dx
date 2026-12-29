"""Python extension modules in C, C++ and Rust."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_cc//cc:cc_library.bzl", _cc_library = "cc_library")
load("@rules_python//python:py_info.bzl", _PyInfo = "PyInfo")
load("@rules_python//python/cc:py_extension.bzl", _py_extension = "py_extension")
load("//cc/private:defs.bzl", "declare_cc_library")
load("//cc/private/quality:checks.bzl", "CC_CHECKS", "CC_SOURCE_SPECS")
load("//core:wrapper.bzl", "dx_declare_library", "dx_forward_spec", "dx_language_spec", "dx_library_forward_rule", "dx_upstream_tags", "dx_wrap_forward_kwargs", "dx_wrap_upstream_kwargs")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load(":defs.bzl", "python_library")

visibility("//python")

_python_extension_forward = dx_library_forward_rule(
    dx_language_spec(what = "python_extension", quality_specs = CC_SOURCE_SPECS, allow_files = True),
    dx_forward_spec(
        provides = [_PyInfo, DefaultInfo, QualitySourcesInfo],
        required_providers = [(_PyInfo, "PyInfo")],
        upstream_providers = [[_PyInfo]],
        runtime = "besteffort",
    ),
)

def _native_module_impl(ctx):
    libraries = [file for file in ctx.attr.library[DefaultInfo].files.to_list() if file.extension in ["dll", "dylib", "so"]]
    if len(libraries) != 1:
        fail("python_extension: library {} must build one shared library, such as a rust_shared_library; it builds {}".format(ctx.attr.library.label, libraries))
    windows = ctx.target_platform_has_constraint(ctx.attr._windows[platform_common.ConstraintValueInfo])
    module = ctx.actions.declare_file(ctx.attr.module_name + (".pyd" if windows else ".so"))
    ctx.actions.symlink(output = module, target_file = libraries[0])
    runfiles = ctx.runfiles([module]).merge(ctx.attr.library[DefaultInfo].default_runfiles)
    return [DefaultInfo(files = depset([module]), runfiles = runfiles)]

_native_module = rule(
    implementation = _native_module_impl,
    doc = "Gives a shared library the file name Python imports it by.",
    attrs = {
        "library": attr.label(mandatory = True, doc = "Target that builds the shared library."),
        "module_name": attr.string(mandatory = True, doc = "Last part of the dotted name of the module."),
        "_windows": attr.label(default = "@platforms//os:windows"),
    },
)

def _python_prebuilt_extension(name, library, module_name, visibility, kwargs):
    _native_module(
        name = name + "_module",
        library = library,
        module_name = module_name,
        tags = dx_upstream_tags(kwargs.get("tags")),
        visibility = ["//visibility:private"],
        **{key: kwargs[key] for key in ["target_compatible_with", "testonly"] if key in kwargs},
    )
    python_library(
        name = name,
        data = [":" + name + "_module"],
        visibility = visibility,
        **kwargs,
    )

_COMPILE_ATTRS = ["conlyopts", "copts", "cxxopts", "defines", "features", "hdrs", "includes", "linkopts", "local_defines", "treat_warnings_as_errors", "warnings_as_errors"]

_INIT_HEADER = """#pragma once

#ifdef _WIN32
#define DX_PYTHON_INIT __declspec(dllexport)
#else
#define DX_PYTHON_INIT __attribute__((visibility("default")))
#endif

#ifdef __cplusplus
extern "C" {{
#endif
struct _object;
DX_PYTHON_INIT struct _object *PyInit_{module}(void);
#ifdef __cplusplus
}}
#endif
"""

def _declare_init_header(name, module, common):
    """Declares a library whose header declares the init function of a module, and returns the flags that include it, so the function is not reported as undeclared."""
    header = name + ".h"
    write_file(
        name = name + "_header",
        out = header,
        content = [_INIT_HEADER.format(module = module)],
        tags = ["manual"],
        visibility = ["//visibility:private"],
        **common,
    )
    _cc_library(
        name = name,
        hdrs = [":" + header],
        tags = ["manual"],
        visibility = ["//visibility:private"],
        **common,
    )
    path = "/".join([part for part in [native.package_name(), header] if part])
    return select({
        Label("@rules_cc//cc/compiler:clang-cl"): ["/FI" + path],
        "//conditions:default": ["-include", path],
    })

def python_extension(name, srcs = None, deps = None, visibility = None, module_name = None, library = None, **kwargs):
    """Builds a Python extension module from C or C++ sources, or from the shared library of another target, such as a PyO3 rust_shared_library."""
    if (srcs == None) == (library == None):
        fail("python_extension " + name + ": set srcs for C or C++ sources, or library for a shared library another target builds, and not both")
    if library != None:
        _python_prebuilt_extension(name, library, (module_name or name).split(".")[-1], visibility, kwargs | {"deps": deps})
        return
    sources = name + "_cc"
    common = {key: kwargs[key] for key in ["target_compatible_with", "testonly"] if key in kwargs}
    compile_kwargs = {key: kwargs.pop(key) for key in _COMPILE_ATTRS if key in kwargs}
    module_name = module_name or name
    init = name + "_init"
    init_copts = _declare_init_header(init, module_name.split(".")[-1], common)
    compile_kwargs["copts"] = init_copts + (compile_kwargs.get("copts") or [])
    declare_cc_library(
        name = sources,
        srcs = srcs,
        deps = (deps or []) + [":" + init, Label("@rules_python//python/cc:current_py_cc_headers")],
        tags = dx_upstream_tags(kwargs.get("tags")),
        visibility = ["//visibility:private"],
        **(common | compile_kwargs),
    )
    _py_extension(
        name = name + "_upstream",
        module_name = module_name,
        deps = [":" + sources + "_upstream"],
        **dx_wrap_upstream_kwargs(kwargs),
    )
    dx_declare_library(
        _python_extension_forward,
        name = name,
        checks = CC_CHECKS,
        checked_target = sources,
        srcs = srcs,
        upstream = name + "_upstream",
        visibility = visibility,
        **dx_wrap_forward_kwargs(kwargs),
    )
