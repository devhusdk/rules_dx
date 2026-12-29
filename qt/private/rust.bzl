"""Rust crates with CXX-Qt bridges for Qt Quick applications."""

load("//core:entry.bzl", "dx_require_plain_list", "dx_srcs_with")
load("//core:outputs.bzl", "dx_pick_kwargs")
load("//rust/private:defs.bzl", "rust_static_library_with_checks")
load(":cells.bzl", "QT_COMPATIBLE_WITH")
load(":checks.bzl", "QT_RUST_CHECKS")
load(":defs.bzl", "qt_rust_cc_library")

visibility(["//qt"])

_CXX_CRATE = Label("//qt/private/crates:cxx")

_CXX_QT_CRATE = Label("//qt/private/crates:cxx_qt")

def qt_rust_library(
        name,
        bridges,
        srcs = None,
        crate_root = None,
        crate_name = None,
        crate_features = None,
        rustc_flags = [],
        deps = None,
        cc_deps = [],
        cxx = _CXX_CRATE,
        cxx_qt = _CXX_QT_CRATE,
        generator = None,
        uri = None,
        version = "1.0",
        qml_srcs = [],
        qml_depends = [],
        modules = None,
        qt = None,
        copts = [],
        visibility = None,
        **kwargs):
    """Declares a Rust crate with CXX-Qt bridges and the Qt C++ library they generate. `qt` is the Qt SDK repository, such as `"@my_qt"`. `None` uses the Qt SDK rules_dx pins."""
    dx_require_plain_list("qt_rust_library", name, "bridges", bridges)
    srcs = srcs or []
    for bridge in bridges:
        srcs = dx_srcs_with(srcs, bridge)
    crate_features = crate_features or []
    deps = deps or []
    crate = dx_pick_kwargs(kwargs, ("aspect_hints", "deprecation", "tags", "testonly"))
    crate["target_compatible_with"] = kwargs.get("target_compatible_with", []) + QT_COMPATIBLE_WITH
    crate_forward = dx_pick_kwargs(crate, ("deprecation", "tags", "target_compatible_with", "testonly"))
    if crate_root != None:
        crate["crate_root"] = crate_root
    rust_static_library_with_checks(
        QT_RUST_CHECKS,
        name = name + "_rust",
        srcs = srcs,
        crate_name = crate_name or name,
        crate_features = crate_features,
        rustc_flags = rustc_flags,
        deps = deps + [cxx, cxx_qt],
        allow_unsafe_code = True,
        visibility = visibility,
        **crate,
    )
    native.alias(
        name = name + ".docs",
        actual = name + "_rust.docs",
        visibility = visibility,
        **crate_forward,
    )
    qt_rust_cc_library(
        name = name,
        bridges = bridges,
        rust = ":" + name + "_rust",
        cc_deps = cc_deps,
        generator = generator,
        uri = uri,
        version = version,
        qml_srcs = qml_srcs,
        qml_depends = qml_depends,
        modules = modules,
        qt = qt,
        copts = copts,
        visibility = visibility,
        **kwargs,
    )
