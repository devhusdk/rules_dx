"""Node.js addons built against Node-API."""

load("@aspect_rules_js//js:defs.bzl", _js_library = "js_library")
load("@aspect_rules_js//js:providers.bzl", _JsInfo = "JsInfo")
load("@rules_cc//cc:cc_binary.bzl", _cc_binary = "cc_binary")
load("//cc/private:defs.bzl", "declare_cc_library")
load("//cc/private/quality:checks.bzl", "CC_CHECKS", "CC_SOURCE_SPECS")
load("//core:native_module.bzl", "native_module")
load("//core:wrapper.bzl", "dx_declare_library", "dx_forward_spec", "dx_language_spec", "dx_library_forward_rule", "dx_upstream_tags", "dx_wrap_forward_kwargs", "dx_wrap_upstream_kwargs")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load(":defs.bzl", "TYPES_ATTR")

visibility("//javascript")

_javascript_extension_forward = dx_library_forward_rule(
    dx_language_spec(what = "javascript_extension", quality_specs = CC_SOURCE_SPECS, allow_files = True),
    dx_forward_spec(
        provides = [_JsInfo, DefaultInfo, QualitySourcesInfo],
        required_providers = [(_JsInfo, "JsInfo")],
        upstream_providers = [[_JsInfo]],
        extra_attrs = TYPES_ATTR,
        extra_quality_attrs = TYPES_ATTR.keys(),
        runtime = "besteffort",
    ),
)

_COMPILE_ATTRS = ["conlyopts", "copts", "cxxopts", "defines", "features", "hdrs", "includes", "linkopts", "local_defines", "treat_warnings_as_errors", "warnings_as_errors"]

def javascript_extension(name, srcs = None, deps = None, visibility = None, module_name = None, library = None, types = None, **kwargs):
    """Builds a Node.js addon, <module_name>.node, from C or C++ sources, or from a shared library another target builds."""
    if (srcs == None) == (library == None):
        fail("javascript_extension " + name + ": set srcs for C or C++ sources, or library for a shared library another target builds, not both")
    common = {key: kwargs[key] for key in ["target_compatible_with", "testonly"] if key in kwargs}
    hidden = {"tags": dx_upstream_tags(kwargs.get("tags")), "visibility": ["//visibility:private"]}
    sources = None
    linked = library == None
    if linked:
        sources = name + "_cc"
        compile_kwargs = {key: kwargs.pop(key) for key in _COMPILE_ATTRS if key in kwargs}
        declare_cc_library(
            name = sources,
            srcs = srcs,
            deps = (deps or []) + [Label("//javascript:node_api")],
            alwayslink = True,
            **(hidden | common | compile_kwargs),
        )
        library = name + "_binary"
        _cc_binary(
            name = library,
            linkshared = True,
            deps = [":" + sources + "_upstream"],
            **(hidden | common),
        )
    elif deps:
        fail("javascript_extension " + name + ": deps applies to srcs; give them to the target that builds library")
    native_module(
        name = name + "_module",
        library = library,
        linked = linked,
        module_name = module_name or name,
        extension = ".node",
        windows_extension = ".node",
        **(hidden | common),
    )
    _js_library(
        name = name + "_upstream",
        srcs = [":" + name + "_module"],
        types = types,
        **dx_wrap_upstream_kwargs(kwargs),
    )
    dx_declare_library(
        _javascript_extension_forward,
        name = name,
        checks = CC_CHECKS if linked else None,
        checked_target = sources,
        srcs = srcs or [],
        types = types,
        upstream = name + "_upstream",
        visibility = visibility,
        **dx_wrap_forward_kwargs(kwargs),
    )
